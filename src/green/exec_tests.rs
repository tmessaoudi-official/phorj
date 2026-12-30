//! The executor loop ([`super::exec`]) driven by scripted tasks.

use super::super::sched::ChanId;
use super::*;

/// A scripted mock task: a queue of steps it returns on successive resumes. Lets the loop's
/// sequencing/output-ordering/wake/deadlock logic be tested without any real engine.
struct MockTask {
    steps: std::collections::VecDeque<Step>,
}
impl MockTask {
    fn new(steps: Vec<Step>) -> Self {
        Self {
            steps: steps.into(),
        }
    }
}
impl Task for MockTask {
    fn resume(&mut self, _coop: &std::cell::RefCell<Coop>) -> Step {
        self.steps
            .pop_front()
            .expect("mock task resumed more times than scripted")
    }
}

fn seed(coop: &std::cell::RefCell<Coop>) -> TaskId {
    coop.borrow_mut().sched.spawn() // TaskId(0) — the entry task
}

#[test]
fn single_task_output_passes_through() {
    let coop = std::cell::RefCell::new(Coop::new());
    let t0 = seed(&coop);
    let mut tasks: std::collections::HashMap<TaskId, Box<dyn Task>> =
        std::collections::HashMap::new();
    tasks.insert(
        t0,
        Box::new(MockTask::new(vec![Step::Finished(
            Ok(Value::Int(1)),
            "hello".into(),
        )])),
    );
    assert_eq!(run_loop(&coop, &mut tasks).unwrap(), "hello");
}

#[test]
fn two_tasks_interleave_output_in_resume_order() {
    // main prints "A", yields; worker prints "B", done; main resumes, prints "C", done.
    // The scheduler is FIFO: after main yields it goes behind worker. Expect "ABC".
    let coop = std::cell::RefCell::new(Coop::new());
    let main = seed(&coop);
    let worker = coop.borrow_mut().sched.spawn(); // TaskId(1), enqueued ready behind main
    let mut tasks: std::collections::HashMap<TaskId, Box<dyn Task>> =
        std::collections::HashMap::new();
    tasks.insert(
        main,
        Box::new(MockTask::new(vec![
            Step::Trapped(Trap::Yield, "A".into()),
            Step::Finished(Ok(Value::Unit), "C".into()),
        ])),
    );
    tasks.insert(
        worker,
        Box::new(MockTask::new(vec![Step::Finished(
            Ok(Value::Unit),
            "B".into(),
        )])),
    );
    assert_eq!(run_loop(&coop, &mut tasks).unwrap(), "ABC");
}

#[test]
fn recv_blocks_then_a_sender_wakes_it() {
    // consumer recvs (blocks), producer "sends" (wakes consumer via on_send) then finishes,
    // consumer resumes and finishes. Output "PC" (producer slice, then woken consumer).
    let coop = std::cell::RefCell::new(Coop::new());
    let consumer = seed(&coop);
    let producer = coop.borrow_mut().sched.spawn();
    let ch = coop.borrow_mut().sched.new_channel();
    let mut tasks: std::collections::HashMap<TaskId, Box<dyn Task>> =
        std::collections::HashMap::new();
    tasks.insert(
        consumer,
        Box::new(MockTask::new(vec![
            Step::Trapped(Trap::Recv(ch), String::new()), // blocks on empty channel
            Step::Finished(Ok(Value::Unit), "C".into()),  // resumes after the send
        ])),
    );
    // The producer's "send" wakes the consumer through the scheduler — modeled here by the mock
    // calling on_send during its slice via the `coop` parameter (the real `send` op does exactly
    // this). Note it does NOT store `coop`, so the task stays free of a self-referential borrow.
    struct Producer {
        ch: ChanId,
    }
    impl Task for Producer {
        fn resume(&mut self, coop: &std::cell::RefCell<Coop>) -> Step {
            coop.borrow_mut().sched.on_send(self.ch); // wake the first blocked receiver
            Step::Finished(Ok(Value::Unit), "P".into())
        }
    }
    tasks.insert(producer, Box::new(Producer { ch }));
    assert_eq!(run_loop(&coop, &mut tasks).unwrap(), "PC");
}

#[test]
fn all_blocked_is_a_deadlock() {
    let coop = std::cell::RefCell::new(Coop::new());
    let t0 = seed(&coop);
    let ch = coop.borrow_mut().sched.new_channel();
    let mut tasks: std::collections::HashMap<TaskId, Box<dyn Task>> =
        std::collections::HashMap::new();
    tasks.insert(
        t0,
        Box::new(MockTask::new(vec![Step::Trapped(
            Trap::Recv(ch),
            String::new(),
        )])),
    );
    assert!(run_loop(&coop, &mut tasks)
        .unwrap_err()
        .0
        .contains("deadlock"));
}

#[test]
fn a_faulting_task_aborts_the_program() {
    let coop = std::cell::RefCell::new(Coop::new());
    let t0 = seed(&coop);
    let mut tasks: std::collections::HashMap<TaskId, Box<dyn Task>> =
        std::collections::HashMap::new();
    tasks.insert(
        t0,
        Box::new(MockTask::new(vec![Step::Finished(
            Err("boom".into()),
            "partial".into(),
        )])),
    );
    assert_eq!(run_loop(&coop, &mut tasks).unwrap_err().0, "boom");
}

/// A task that, in ONE resume, spawns a child (queued ready, executor parked in `coop.spawned`)
/// and then ends the program, the shape of `spawn child(); Runtime.exit(5);`.
struct SpawnThenEnd;
impl Task for SpawnThenEnd {
    fn resume(&mut self, coop: &std::cell::RefCell<Coop>) -> Step {
        let mut c = coop.borrow_mut();
        let child = c.sched.spawn();
        c.spawned.push((
            child,
            Box::new(MockTask::new(vec![Step::Finished(
                Ok(Value::Unit),
                "CHILD".into(),
            )])),
        ));
        Step::Finished(Err("exit".into()), "A".into())
    }
}

/// After the program ends, only the handler task runs: a blocked task and a just-spawned child
/// are abandoned, and nothing panics on a ready id whose executor was dropped.
#[test]
fn the_end_phase_runs_only_the_handlers() {
    let coop = std::cell::RefCell::new(Coop::new());
    let t0 = seed(&coop);
    let t1 = coop.borrow_mut().sched.spawn();
    let mut tasks: std::collections::HashMap<TaskId, Box<dyn Task>> =
        std::collections::HashMap::new();
    // t0 blocks on a channel nobody sends on; t1 spawns a child and ends the program.
    tasks.insert(
        t0,
        Box::new(MockTask::new(vec![Step::Trapped(
            Trap::Recv(ChanId(0)),
            "B".into(),
        )])),
    );
    tasks.insert(t1, Box::new(SpawnThenEnd));
    let (msg, out) = run_loop(&coop, &mut tasks).unwrap_err();
    assert_eq!((msg.as_str(), out.as_str()), ("exit", "BA"));
    // The first handler blocks forever; the second still runs, alone, and exits 9; the third
    // never runs.
    let _others = crate::shutdown::take_handlers();
    for n in 1..=3 {
        crate::shutdown::register(Value::Int(n));
    }
    let (tail, ended) = run_end_phase(&coop, |h| {
        let Value::Int(n) = h else { unreachable!() };
        let end = match n {
            2 => Err(format!("{}9", crate::chunk::EXIT_SENTINEL_PREFIX)),
            _ => Ok(Value::Unit),
        };
        Box::new(MockTask::new(vec![match n {
            1 => Step::Trapped(Trap::Recv(ChanId(1)), "H1".into()),
            _ => Step::Finished(end, format!("H{n}")),
        }]))
    });
    assert_eq!(tail, "H1H2");
    assert_eq!((ended.exit, ended.faulted), (Some(9), true));
}
