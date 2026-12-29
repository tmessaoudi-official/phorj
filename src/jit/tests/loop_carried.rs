//! What a local carries from one round of a loop to the next: native code drops an overflow or a bounds
//! check only where no round can need it. Each program runs natively and on the VM.

use super::*;

const LIST: &str = "List<int> xs = [1, 2, 3, 4]; ";

/// The result of `work(arg)` with this body, or the words of its fault: natively, then on the VM.
fn legs(attribute: &str, body: &str, arg: i64) -> (String, String) {
    let program = compile_source(&format!(
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\n\
         import Core.Runtime.UncheckedOverflow; import Core.Output;\n\
         {attribute} function work(int n): int {{ mutable int s = 0; mutable int y = 0;\n\
           mutable int i = 0; {LIST}{body} return s; }}\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void {{ Output.printLine(\"{{work({arg})}}\"); }}"
    ));
    let said = |vm: crate::vm::Vm| match vm.run() {
        Ok(out) => out,
        Err(e) => format!("{e:?}"),
    };
    let cache = std::rc::Rc::new(std::cell::RefCell::new(crate::vm::JitCache::new()));
    let native = said(crate::vm::Vm::new(&program).with_jit(cache.clone()));
    let tried = cache.borrow().hits + cache.borrow().redos;
    assert!(tried > 0, "{body} stayed on the VM");
    (native, said(crate::vm::Vm::new(&program)))
}

fn faults(body: &str, arg: i64, words: &str) {
    let (native, vm) = legs("", body, arg);
    assert!(vm.contains(words), "{body}: the VM said {vm}");
    assert_eq!(native, vm, "{body}");
}

fn gives(attribute: &str, body: &str, arg: i64, expected: i64) {
    let (native, vm) = legs(attribute, body, arg);
    assert_eq!(vm, format!("{expected}\n"), "{body}");
    assert_eq!(native, vm, "{body}");
}

#[test]
fn an_index_from_the_round_before_keeps_its_bounds_check() {
    let inner = "while (i < n) { y = 0; mutable int j = 0; \
         while (j < 3) { s = s + xs[y]; y = (i + 1000) % 1024; j = j + 1; } i = i + 1; }";
    faults(inner, 20, "list index out of range");
    let outer = "while (i < n) { s = s + xs[y]; y = (i + 1000) % 1024; i = i + 1; }";
    faults(outer, 20, "list index out of range");
}

#[test]
fn the_counter_of_a_finished_loop_is_its_end() {
    let inside = "while (i < n) { mutable int j = 0; while (j < 4) { j = j + 1; } \
         s = s + xs[j]; i = i + 1; }";
    faults(inside, 20, "list index out of range");
    let before = "mutable int j = 0; while (i < n) { s = s + xs[j]; \
         while (j < 4) { j = j + 1; } i = i + 1; }";
    faults(before, 20, "list index out of range");
}

/// An inner loop that runs no round leaves what was there before it.
#[test]
fn a_loop_without_a_round_leaves_the_values_before_it() {
    let once = "mutable int j = 0; while (i < n) { y = i + 1000; \
         while (j < 3) { y = 1; j = j + 1; } s = s + xs[y]; i = i + 1; }";
    faults(once, 3, "list index out of range");
    let never = "while (i < n) { y = i + 4; mutable int j = 5; \
         while (j < 3) { y = 0; j = j + 1; } s = s + xs[y]; i = i + 1; }";
    faults(never, 3, "list index out of range");
    let sum = "mutable int j = 0; while (i < 10) { y = n % 9223372036854775807; \
         while (j < 3) { y = 1; j = j + 1; } s = s + y; i = i + 1; }";
    faults(sum, 4_611_686_018_427_387_905, "integer overflow");
}

#[test]
fn an_element_that_is_no_constant_may_be_any_number() {
    let index = "List<int> at = [n, 1]; while (i < 9) { s = s + xs[at[i % 2]]; i = i + 1; }";
    faults(index, 9, "list index out of range");
    let sum = "List<int> at = [n, 1]; while (i < 9) { s = s + at[0]; i = i + 1; }";
    faults(sum, 4_611_686_018_427_387_904, "integer overflow");
    let sign = "List<int> at = [n, 1]; while (i < 20) { s = s + at[0] % 4; i = i + 1; }";
    gives("", sign, -3, -60);
}

/// 2^62 a round, 2^35 rounds, 2^31 times: 2^128, which is 0 where it wraps.
#[test]
fn a_bound_past_128_bits_proves_nothing() {
    let body = "while (i < n) { mutable int j = 34359738365; \
         while (j < 34359738368) { s = s + 4611686018427387904; j = j + 1; } i = i + 1; }";
    faults(body, 3, "integer overflow");
}

/// The inner loop runs eight rounds, not four.
#[test]
fn a_counter_that_moves_only_in_an_if_bounds_no_rounds() {
    let body = "mutable int j = 0; while (i < 1) { while (j < 4) { y = y + 1; \
         s = s + 2000000000000000000; if (y % 2 == 0) { j = j + 1; } } i = i + 1; }";
    faults(body, 0, "integer overflow");
}

#[test]
fn a_sum_of_values_from_the_round_before_keeps_its_overflow_check() {
    let body = "while (i < 20) { s = s + y; y = n % 9223372036854775807; i = i + 1; }";
    faults(body, 4_611_686_018_427_387_905, "integer overflow");
}

#[test]
fn a_wrapped_value_is_not_taken_for_a_positive_one() {
    let body = "while (i < n) { s = s + (i * 4611686018427387905) % 8; i = i + 1; }";
    gives("#[UncheckedOverflow]", body, 400, -200);
}

#[test]
fn a_local_declared_and_written_in_an_if_is_no_local_after_it() {
    let body = "while (i < n) { if (i > 3) { mutable int z = 1; z = 2; s = s + z; } i = i + 1; }";
    gives("", body, 20, 32);
}

#[test]
fn a_value_that_stays_in_range_still_needs_no_check() {
    let program = compile_source(
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\n\
         function work(int n): int { List<int> xs = [1, 2, 3, 4]; mutable int s = 0;\n\
           mutable int x = 1; mutable int i = 0;\n\
           while (i < n) { s = s + xs[x]; x = (x * 31 + 7) % 4; i = i + 1; } return s; }\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void {}",
    );
    let func = &program.functions[func_index(&program, "work")];
    let base = super::range_proven_ops(func, None);
    let done = super::accumulator_elision(func, &base).expect("in scope");
    for (ip, op) in func.chunk.code.iter().enumerate() {
        if matches!(op, Op::Index | Op::AddI | Op::MulI | Op::RemI) {
            assert!(done.proven[ip], "{op:?} at {ip} keeps its check");
        }
    }
}
