//! Cooperative green-thread driver for the tree-walking interpreter (M6 W4 / S4.3 cutover).
//!
//! Native-only (`green` feature, non-wasm): each green task runs *that task's own* [`Interp`] inside a
//! stackful `corosensei` coroutine, all driven by the shared, backend-agnostic
//! [`run_loop`](crate::green::exec::run_loop) over the single-sourced
//! [`Scheduler`](crate::green::sched::Scheduler) — so `run`'s task interleaving is identical to the
//! VM's, the byte-identity spine. `spawn` **defers** every form of call: the
//! receiver and the arguments run eagerly in the spawning task, the call itself as the coroutine's root
//! (`ast::split_spawn`); `recv`-on-empty / `join`-on-incomplete suspend via the coroutine yielder until the
//! scheduler wakes the task. wasm keeps the eager model (corosensei has no native stack to switch).
//!
//! Wired into `cmd_treewalk`/`cmd_treewalk_exit` (S4.3 flip): a `uses_concurrency` program routes here, every
//! other program stays on the unchanged synchronous interpreter. `cmd_run` routes to the VM twin
//! [`vm::coop`](crate::vm) in the same step, so the byte-identity spine (`interp ≡ VM`) holds.

use super::*;
use crate::green::coro::{
    task_coroutine, task_or_fault, CoroutineTask, TaskCoroutine, TaskYielder, YielderSuspend,
};
use crate::green::exec::{run_end_phase, run_loop, Coop, Suspend, Task};
use crate::green::sched::TaskId;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

impl<'c> Interp<'c> {
    /// Build a fresh task interpreter over `program`, sharing `coop` with every sibling task and
    /// suspending on `suspend` (this task's coroutine yielder). Mirrors the synchronous constructors
    /// but threads the cooperative handles + the owning program (so this task can itself `spawn`).
    pub(super) fn for_task(
        program: Rc<Program>,
        coop: Rc<RefCell<Coop>>,
        suspend: &'c dyn Suspend,
    ) -> Self {
        let mut interp = Interp {
            funcs: HashMap::new(),
            classes: HashMap::new(),
            class_implements: std::collections::BTreeMap::new(),
            class_tables: crate::native::ClassTables::default(),
            method_origins: std::collections::BTreeMap::new(),
            answers: HashMap::new(),
            hook_origins: HashMap::new(),
            variants: HashMap::new(),
            enum_variants: HashMap::new(),
            enum_backing: HashMap::new(),
            statics: Statics::default(),
            consts: HashMap::new(),
            field_inits: HashMap::new(),
            field_constants: HashMap::new(),
            static_owners: HashMap::new(),
            layouts: HashMap::new(),
            frame: CallScopes::new(),
            this: None,
            own_hook: None,
            cur_class: None,
            cur_unchecked: false,
            parent_parents: std::collections::BTreeMap::new(),
            parent_mro: std::collections::BTreeMap::new(),
            imports: HashMap::new(),
            out: String::new(),
            capturing: Vec::new(),
            trace_stack: Vec::new(),
            depth: 0,
            stack_floor: crate::limits::stack_floor(),
            pending_throw: None,
            coop,
            coop_suspend: Some(suspend),
            program: Some(program.clone()),
            // A spawned green task's child interpreter is never debugged in v1 (single-task stepping).
            debug: None,
        };
        interp.collect(&program);
        interp
    }

    /// `spawn` on the cooperative path: evaluate the operands **now**, in the spawning task (the new
    /// task's interpreter has a fresh scope), and queue the call over their values as a new scheduler
    /// task. `ast::split_spawn` is what the VM's compiler defers by too, so both engines run the same
    /// part of every form of call in the task (SPAWN-METHOD-RUNS-INLINE).
    pub(super) fn spawn_cooperative(&mut self, call: &Expr) -> R<Value> {
        let split = crate::ast::split_spawn(
            call,
            &|n| self.frame.lookup(n).is_none() && self.funcs.contains_key(n),
            &|n| self.frame.lookup(n).is_some(),
        );
        let Some(split) = split else {
            // The front end turned the call into a plain value: the task is finished as it starts.
            let result = self.eval(call)?;
            return Ok(self.finished_task(result));
        };
        let mut operands = Vec::with_capacity(split.operands.len());
        for (i, e) in split.operands.iter().enumerate() {
            let v = self.eval(e)?;
            if i == 0 && split.null_skips && matches!(v, Value::Null) {
                return Ok(self.finished_task(Value::Null));
            }
            operands.push(v);
        }
        self.defer_call(split.call, operands)
    }

    /// The handle of a task that has nothing left to run, with `result` as its result.
    pub(super) fn finished_task(&mut self, result: Value) -> Value {
        let mut coop = self.coop.borrow_mut();
        let id = coop.sched.spawn_finished();
        coop.results.insert(id, result);
        Value::Task(id)
    }

    /// Queue `call`, which names its already evaluated `operands` (`ast::spawn_operand`), as a new
    /// scheduler task, and return its `Task` handle.
    fn defer_call(&mut self, call: Expr, operands: Vec<Value>) -> R<Value> {
        let program = self
            .program
            .clone()
            .expect("a cooperative task interpreter holds its program");
        let coop = self.coop.clone();
        let statics = self.statics.clone();
        // What `parent.m()` resolves against; every other call carries its receiver as an operand.
        let (this, cur_class) = (self.this.clone(), self.cur_class.clone());
        let coro = task_coroutine(move |yielder: &TaskYielder, ()| {
            let ys = YielderSuspend::new(yielder);
            let mut task = Interp::for_task(program, coop, &ys);
            task.statics = statics; // PER-TASK-STATICS: the run's one store, not a fresh copy
            task.this = this;
            task.cur_class = cur_class;
            for (i, v) in operands.into_iter().enumerate() {
                task.frame.declare(&crate::ast::spawn_operand(i), v);
            }
            let ended = task.eval(&call);
            if let Err(Signal::Throw(v)) = &ended {
                task.coop.borrow_mut().throwing = Some(v.clone());
            }
            let result = task_result(&mut task, ended);
            (result, std::mem::take(&mut task.out))
        });
        let Ok(coro) = coro else {
            return rt(crate::value::faults::FAULT_TASK_STACK);
        };
        // The id is taken once the task exists, so a stack that cannot be mapped leaves no task behind.
        let id = self.coop.borrow_mut().sched.spawn();
        self.coop
            .borrow_mut()
            .spawned
            .push((id, Box::new(CoroutineTask::new(coro))));
        Ok(Value::Task(id))
    }
}

/// How a task's root call ended, flattening the interpreter's `Signal` control flow into the
/// `Result<Value, String>` the coroutine protocol carries (a fault body; the driver aborts the
/// program with it). Used for `main` (task 0) and every `spawn`ed task alike.
fn task_result(task: &mut Interp, ended: R<Value>) -> Result<Value, String> {
    match ended {
        Ok(v) => Ok(v),
        Err(Signal::Return(v)) => Ok(v),
        Err(Signal::Runtime(d)) => Err(d.message),
        Err(Signal::Throw(v)) => Err(task.uncaught(&v)),
        Err(Signal::Break | Signal::Continue) => {
            Err("internal error: loop control escaped a task".to_string())
        }
    }
}

/// Cooperative interpreter entry point (S4.3): run a `uses_concurrency` program with real task
/// interleaving. Seeds task 0 = `main` as a coroutine, then drives [`run_loop`]. Returns the merged
/// output + `main`'s exit code, or a runtime `Diagnostic` (a task fault / deadlock). The synchronous
/// [`interpret_main`](super::interpret_main) still serves every non-concurrent program, byte-identical.
pub fn run_cooperative_interp(
    program: &Program,
) -> Result<(String, i64), crate::diagnostic::Faulted> {
    crate::native::forget_program();
    let prog = Rc::new(program.clone());
    let coop = Rc::new(RefCell::new(Coop::new()));
    let t0 = coop.borrow_mut().sched.spawn(); // TaskId(0) — the entry/main task

    // Resolve `main` (top-level or class-static) exactly like the synchronous entry.
    let (entry_class, main) = match crate::ast::entry_for(program, crate::ast::EntryRole::Cli) {
        Some(e) => e,
        None => {
            return Err(crate::diagnostic::Fault::boxed(
                Diagnostic::runtime(
                    "no entry point: running needs an `#[Entry(kind: EntryKind.Cli)]` function",
                ),
                String::new(),
            ))
        }
    };
    let names: Vec<String> = main.params.iter().map(|p| p.name.clone()).collect();
    let args = if names.is_empty() {
        vec![]
    } else {
        vec![crate::native::process_args_value()]
    };
    let call_name = match entry_class {
        Some(c) => format!("{c}::{}", main.name),
        None => main.name.clone(),
    };
    let body = main.body.clone();

    let prog0 = prog.clone();
    let coop0 = coop.clone();
    // PER-TASK-STATICS: one statics store for the whole run. Task 0 seeds it (its `collect` filled
    // its own copy, its static initializers run next) and every task built later adopts it.
    let statics = Statics::default();
    let statics0 = statics.clone();
    let coro: TaskCoroutine = task_coroutine(move |yielder: &TaskYielder, ()| {
        let ys = YielderSuspend::new(yielder);
        let mut task = Interp::for_task(prog0.clone(), coop0, &ys);
        *statics0.borrow_mut() = std::mem::take(&mut *task.statics.borrow_mut());
        task.statics = statics0;
        // Non-literal static initializers run once, before main (mirrors `interpret_main`).
        if let Err(sig) = task.eval_static_inits(&prog0, &call_name) {
            let msg = match sig {
                Signal::Runtime(d) => d.message,
                Signal::Throw(v) => task.uncaught(&v),
                _ => "internal error: control escaped a static initializer".to_string(),
            };
            return (Err(msg), std::mem::take(&mut task.out));
        }
        let ended = task.run_call(&call_name, &names, &body, args, None, None, false);
        let result = task_result(&mut task, ended);
        (result, std::mem::take(&mut task.out))
    })
    .map_err(|fault| crate::diagnostic::Fault::boxed(Diagnostic::runtime(fault), String::new()))?;

    let mut tasks: HashMap<TaskId, Box<dyn Task>> = HashMap::new();
    tasks.insert(t0, Box::new(CoroutineTask::new(coro)));
    let ended = run_loop(&coop, &mut tasks);
    // The program is over: no task of it resumes again.
    drop(tasks);
    // DEC-204 / DEC-497: the shutdown handlers run however the program ended, after it, as on the
    // synchronous path, each as its own task; their output follows the program's.
    let (tail, handlers) = run_end_phase(&coop, |h| {
        let (prog1, coop1, statics1) = (prog.clone(), coop.clone(), statics.clone());
        let coro = task_coroutine(move |yielder: &TaskYielder, ()| {
            let ys = YielderSuspend::new(yielder);
            let mut task = Interp::for_task(prog1.clone(), coop1, &ys);
            task.statics = statics1;
            let ended = super::run_shutdown_handler(&mut task, h);
            (ended.map(|()| Value::Unit), std::mem::take(&mut task.out))
        });
        task_or_fault(coro)
    });
    match ended {
        Ok(out) => {
            let exit = coop.borrow().results.get(&t0).map_or(0, exit_code_of);
            Ok((out + &tail, handlers.exit_code(exit)))
        }
        // `Runtime.exit(code)` in ANY task (DEC-238): `run_loop` stops at the first task that ends
        // in an error, so the exit is immediate, PHP's `exit()`, and it is a clean completion.
        Err((msg, out)) => match crate::chunk::exit_sentinel_code(&msg) {
            Some(code) => Ok((out + &tail, handlers.exit_code(code))),
            None => Err(crate::diagnostic::Fault::new(
                Diagnostic::runtime(msg),
                out + &tail,
                handlers.exit,
            )),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::run_cooperative_interp;

    /// Parse + check + alias/generics-expand a source program to the backend-ready AST, then run it on
    /// the cooperative interpreter. Mirrors the front-end the CLI runs before a backend.
    fn coop_run(src: &str) -> Result<String, String> {
        let program = crate::cli::parse_checked_program(src)?;
        run_cooperative_interp(&program)
            .map(|(out, _exit)| out)
            .map_err(|f| f.diag.message)
    }

    /// THE LITMUS (S4.3 acceptance): a `recv`-ing consumer is **spawned**, so under the eager model it
    /// would run at `spawn` and fault `recv from empty channel`. Under the cooperative driver the call
    /// is deferred — `main` sends first, then the consumer runs and finds the value — so the program
    /// succeeds. This is exactly the plan's `spawn consume(ch); send(42)` litmus; passing here proves
    /// `spawn` truly defers on the interpreter (the VM half + the interp ≡ VM flip are the next step).
    #[test]
    fn litmus_spawned_recver_succeeds_only_when_deferred() {
        let src = r#"
package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;

function consume(Channel<int> ch): int {
    int v = ch.receive();
    Output.printLine("got {v}");
    return v;
}

#[Entry(kind: EntryKind.Cli)] function main(): void {
    Channel<int> ch = Channel.create();
    Task<int> t = spawn consume(ch);
    ch.send(42);
    int got = t.join();
    Output.printLine("done {got}");
}
"#;
        assert_eq!(coop_run(src).unwrap(), "got 42\ndone 42\n");
    }

    /// Genuine suspend/resume: `main` itself `recv`s on an empty channel (the producer is spawned and
    /// has not run), so it must BLOCK, yield to the spawned producer, be woken by the producer's
    /// `send`, and resume — all without deadlocking. Proves deep-stack coroutine suspension on the
    /// interpreter works without `unsafe` (the `green::spike` shape, now in the real engine).
    #[test]
    fn main_recv_blocks_until_spawned_producer_sends() {
        let src = r#"
package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;

function produce(Channel<int> ch): int {
    ch.send(99);
    return 1;
}

#[Entry(kind: EntryKind.Cli)] function main(): void {
    Channel<int> ch = Channel.create();
    Task<int> p = spawn produce(ch);
    int v = ch.receive();
    Output.printLine("recv {v}");
    int r = p.join();
    Output.printLine("done {r}");
}
"#;
        assert_eq!(coop_run(src).unwrap(), "recv 99\ndone 1\n");
    }

    /// The existing synchronous-degenerate `concurrency.phg` surface (producer fills before consumer
    /// drains, `spawn`+`join`) must produce the same output through the cooperative driver — the
    /// guarantee that flipping the entry point will not change non-blocking programs.
    #[test]
    fn fork_join_and_buffered_channels_match_eager_output() {
        let src = r#"
package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;

function square(int n): int { return n * n; }

#[Entry(kind: EntryKind.Cli)] function main(): void {
    Task<int> t = spawn square(9);
    Output.printLine("9 squared = {t.join()}");
    Channel<string> words = Channel.create();
    words.send("hello");
    words.send("world");
    Output.printLine("{words.receive()} {words.receive()}");
}
"#;
        assert_eq!(coop_run(src).unwrap(), "9 squared = 81\nhello world\n");
    }
}
