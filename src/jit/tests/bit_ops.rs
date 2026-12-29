//! `&`, `|`, `^`, `~`, `<<` and `>>` as native code against the kernels in `value` and the VM.

use super::boxed::ub_int;
use super::*;

const VALUES: [i64; 12] = [
    0,
    1,
    -1,
    6,
    -6,
    255,
    -256,
    0x0F0F_F0F0_1234_5678,
    -0x0F0F_F0F0_1234_5678,
    i64::MAX,
    i64::MIN,
    i64::MIN + 1,
];
const COUNTS: [i64; 10] = [0, 1, 7, 31, 32, 63, 64, 65, 127, i64::MAX];

type Two = fn(i64, i64) -> i64;
type Shift = fn(i64, i64) -> Result<i64, String>;

fn program(body: &str) -> BytecodeProgram {
    compile_source(&format!(
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\n{body}\n\
         #[Entry(kind: EntryKind.Cli)] function main() -> void {{}}"
    ))
}

#[test]
fn two_operand_bit_operations_are_native_and_exact() {
    let kernels: [(&str, Two); 3] = [
        ("&", crate::value::int_bitand),
        ("|", crate::value::int_bitor),
        ("^", crate::value::int_bitxor),
    ];
    for (op, kernel) in kernels {
        let p = program(&format!(
            "function f(int a, int b) -> int {{ return a {op} b; }}"
        ));
        let f = func_index(&p, "f");
        for a in VALUES {
            for b in VALUES {
                let got = ub_int(&p, f, &[Value::Int(a), Value::Int(b)]);
                assert_eq!(got, kernel(a, b), "{a} {op} {b}");
            }
        }
    }
    let p = program("function f(int a) -> int { return ~a; }");
    let f = func_index(&p, "f");
    for a in VALUES {
        assert_eq!(ub_int(&p, f, &[Value::Int(a)]), !a, "~{a}");
    }
}

#[test]
fn a_shift_follows_the_kernels_for_every_count() {
    let kernels: [(&str, Shift); 2] =
        [("<<", crate::value::int_shl), (">>", crate::value::int_shr)];
    for (op, kernel) in kernels {
        let by_value = program(&format!(
            "function f(int a, int n) -> int {{ return a {op} n; }}"
        ));
        let f = func_index(&by_value, "f");
        for n in COUNTS {
            let by_constant = program(&format!(
                "function f(int a) -> int {{ return a {op} {n}; }}"
            ));
            let g = func_index(&by_constant, "f");
            for a in VALUES {
                let want = kernel(a, n).unwrap();
                let got = ub_int(&by_value, f, &[Value::Int(a), Value::Int(n)]);
                assert_eq!(got, want, "{a} {op} {n}");
                let got = ub_int(&by_constant, g, &[Value::Int(a)]);
                assert_eq!(got, want, "{a} {op} {n}, a constant count");
            }
        }
    }
}

/// `main` with the native code and without it; the first also tells how many calls ran natively.
fn both(src: &str) -> (Result<String, String>, Result<String, String>, u64) {
    let p = compile_source(src);
    let cache = std::rc::Rc::new(std::cell::RefCell::new(crate::vm::JitCache::new()));
    let native = crate::vm::Vm::new(&p)
        .with_jit(cache.clone())
        .run()
        .map_err(|e| format!("{e:?}"));
    let vm = crate::vm::Vm::new(&p).run().map_err(|e| format!("{e:?}"));
    let hits = cache.borrow().hits;
    (native, vm, hits)
}

const HEAD: &str =
    "package Main; import Core.Output; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\n";

/// A negative count faults as on the VM: from a value, from a constant, in a loop after good rounds.
#[test]
fn a_negative_count_faults_with_the_vms_words() {
    for body in [
        "return a << (0 - a);",
        "return a >> (0 - a);",
        "return a << -1;",
        "return a >> -1;",
        "mutable int s = 0; for (int i in 0..9) { s = s ^ (a << (5 - i)); } return s;",
    ] {
        let (native, vm, _) = both(&format!(
            "{HEAD}function work(int a): int {{ {body} }}\n\
             #[Entry(kind: EntryKind.Cli)] function main(): void {{ Output.printLine(\"{{work(3)}}\"); }}"
        ));
        assert_eq!(native, vm, "{body}");
        let said = vm.expect_err(body);
        assert!(said.contains("negative"), "{body}: {said}");
    }
}

/// Loops whose sums the range analysis reads: a mask bounds its result, nothing else does. The sum of
/// large values must still overflow with the VM's fault.
#[test]
fn a_loop_of_bit_operations_is_native_and_overflows_like_the_vm() {
    let work = |step: &str| {
        both(&format!(
            "{HEAD}function work(int n): int {{ mutable int s = 0; mutable int x = 88172645463325252; \
             for (int i in 0..n) {{ x = x ^ (x << 13); x = x ^ ((x >> 7) & 144115188075855871); \
             x = x ^ (x << 17); s = {step}; }} return s; }}\n\
             #[Entry(kind: EntryKind.Cli)] function main(): void {{ Output.printLine(\"{{work(2000)}}\"); }}"
        ))
    };
    for step in [
        "s + (x & 1023)",
        "s + (1023 & x)",
        "s + (i & 7) * 3",
        "s + ((x | 1) & 255) - (~i & 15)",
        "s ^ (x >> 3)",
        "s ^ ~x",
    ] {
        let (native, vm, hits) = work(step);
        assert_eq!(native, vm, "{step}");
        assert!(vm.is_ok(), "{step}: {vm:?}");
        assert!(hits > 0, "{step} stayed on the VM");
    }
    for step in [
        "s + (x & 9223372036854775807)",
        "s + ((x | 4611686018427387904) & 9223372036854775807)",
        "s + (i | 4611686018427387904)",
    ] {
        let (native, vm, _) = work(step);
        assert_eq!(native, vm, "{step}");
        assert!(vm.is_err(), "{step}: {vm:?}");
    }
}

/// A masked value that a later round, or a later inner round, reads: it is not the mask of this round yet.
#[test]
fn a_mask_from_the_round_before_proves_nothing() {
    for (attribute, body, arg, expected) in [
        (
            "",
            "while (i < n) { y = 0; mutable int j = 0; while (j < 3) { s = s + xs[y]; y = (i | 1000) & 1023; \
             j = j + 1; } i = i + 1; }",
            20,
            None,
        ),
        // A mask below 0 keeps the high bits, so it bounds nothing.
        (
            "",
            "while (i < n) { s = s + xs[(i + 4) & (3 - 7)]; i = i + 1; }",
            3,
            None,
        ),
        (
            "",
            "while (i < 20) { s = s + y; y = (n | 4611686018427387904) & 9223372036854775807; i = i + 1; }",
            0,
            None,
        ),
        (
            "#[UncheckedOverflow]",
            "while (i < 400) { s = s + ((n & 9223372036854775807) + (n & 9223372036854775807)) % 8; i = i + 1; }",
            4_611_686_018_427_387_905_i64,
            Some("-2400\n"),
        ),
    ] {
        let (native, vm, _) = both(&format!(
            "{HEAD}import Core.Runtime.UncheckedOverflow;\n{attribute} function work(int n): int {{ \
             List<int> xs = [1, 2, 3, 4]; mutable int s = 0; mutable int y = 0; mutable int i = 0; {body} \
             return s; }}\n\
             #[Entry(kind: EntryKind.Cli)] function main(): void {{ Output.printLine(\"{{work({arg})}}\"); }}"
        ));
        assert_eq!(native, vm, "{body}");
        assert_eq!(vm.as_deref().ok(), expected, "{body}");
    }
}
