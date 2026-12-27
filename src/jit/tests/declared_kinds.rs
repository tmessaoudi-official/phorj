//! The entry's parameters have the kinds the program declares: no operator has to prove them.

use super::*;

#[test]
fn unboxed_float_comparison_of_two_params_matches_vm() {
    // Nothing in `less` but the DECLARED types says these words are floats: icmp on the bits would order
    // a negative pair, or a NaN, wrongly.
    let program = compile_source(
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\n\
         function less(float a, float b) -> int { if (a < b) { return 1; } return 0; }\n\
         #[Entry(kind: EntryKind.Cli)] function main() -> void {}",
    );
    let f = func_index(&program, "less");
    let values = [-2.5, -1.0, -0.0, 0.0, 1.0, f64::INFINITY, f64::NAN];
    for (a, b) in values.iter().flat_map(|a| values.map(|b| (*a, b))) {
        let args = [Value::Float(a), Value::Float(b)];
        let JitRun::Value(v) = Compiled::compile_unboxed(&program, f)
            .expect("declared floats are compared natively")
            .run_unboxed(&args, 1)
        else {
            panic!("less({a}, {b}) stopped")
        };
        assert_eq!(
            as_int(&v),
            vm_int(&program, f, args.to_vec()),
            "less({a}, {b})"
        );
    }
}

#[test]
fn unboxed_returns_a_param_of_its_declared_kind() {
    // A returned param no operator says anything about (`identity`), a returned bool param (`retb`) and
    // a computed bool (`isSmall`): each comes back as a value of its declared type.
    let program = compile_source(
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\n\
         function isSmall(int n) -> bool { return n < 10; }\n\
         function identity(int n) -> int { return n; }\n\
         function retb(bool b, int n) -> bool { if (n > 0) { return b; } return b; }\n\
         #[Entry(kind: EntryKind.Cli)] function main() -> void {}",
    );
    let f = func_index(&program, "identity");
    for n in [0, -1, i64::MIN, i64::MAX] {
        assert_eq!(jit_int(&program, f, &[Value::Int(n)]), n);
    }
    let f = func_index(&program, "retb");
    let retb = Compiled::compile_unboxed(&program, f).expect("a returned bool param is native");
    for b in [true, false] {
        match retb.run_unboxed(&[Value::Bool(b), Value::Int(1)], 1) {
            JitRun::Value(Value::Bool(got)) => assert_eq!(got, b),
            _ => panic!("retb({b}) is not a bool"),
        }
    }
    let f = func_index(&program, "isSmall");
    let compiled = Compiled::compile_unboxed(&program, f)
        .expect("a proven bool return is in the subset (hofpipe predicate shape)");
    for n in [-3_i64, 9, 10, 42] {
        match compiled.run_unboxed(&[Value::Int(n)], 1) {
            crate::jit::JitRun::Value(Value::Bool(b)) => {
                assert_eq!(b, n < 10, "isSmall({n}) must decode as the oracle's bool")
            }
            other => panic!("isSmall({n}) must return a decoded Bool, got {other:?}"),
        }
    }
}
