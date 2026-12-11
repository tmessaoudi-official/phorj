//! Tests for `native_order.rs` (DEC-643).

use super::*;
use crate::native::registry;

/// Every registered emitter, given arguments that all can have an effect, evaluates each exactly
/// once, in source order, with nothing lazy in front of it: the final PHP text names argument `i` (as
/// its probe placeholder) once, in ascending order, before any conditional token.
#[test]
fn every_native_evaluates_each_argument_once_in_order() {
    let mut bound = Vec::new();
    for n in registry() {
        let k = n.params.len();
        let probe: Vec<String> = (0..k).map(probe_arg).collect();
        let shape = (n.php)(&probe);
        if shape.contains("__PHORJ_NATIVE_ONLY_UNICODE__") {
            continue; // refused at transpile (E-TRANSPILE-UNICODE)
        }
        let ordered = vec![true; k];
        let text = if needs_binding(&arg_uses(&shape), &ordered) {
            let mut tmp = 0;
            let (binds, args) = bind(&probe, &ordered, &mut tmp);
            let body = (n.php)(&args);
            if matches!(n.ret, crate::types::Ty::Void) {
                let head = body.trim_start();
                assert!(
                    !["echo", "print", "return", "throw"]
                        .iter()
                        .any(|w| head.starts_with(w)),
                    "{}.{}: a statement cannot be bound: {body}",
                    n.module,
                    n.name
                );
            }
            bound.push(format!("{}.{}", n.module, n.name));
            wrap(&binds, body)
        } else {
            shape
        };
        let want: Vec<(usize, bool)> = (0..k).map(|i| (i, false)).collect();
        assert_eq!(arg_uses(&text), want, "{}.{}: {text}", n.module, n.name);
    }
    // The emitters the review named (G5-S14 F9, F12) are among those bound.
    for name in [
        "Core.Map.getOrDefault",
        "Core.Map.entries",
        "Core.List.last",
        "Core.List.reduce",
        "Core.List.fill",
        "Core.Bytes.toString",
        "Core.String.replace",
        "Core.Hash.hkdf",
    ] {
        assert!(bound.iter().any(|b| b == name), "{name} not bound");
    }
}

#[test]
fn the_probe_reads_order_repeats_and_lazy_positions() {
    let t = "(array_key_exists($__phorj_q1_, $__phorj_q0_) ? $__phorj_q0_[$__phorj_q1_] : $__phorj_q2_)";
    assert_eq!(
        arg_uses(t),
        vec![(1, false), (0, false), (0, true), (1, true), (2, true)]
    );
    // An immediately invoked closure's arguments are eager: its body closed before them.
    assert_eq!(
        arg_uses("(function($t, $a) { return $t ? $a : ''; })($__phorj_q0_, $__phorj_q1_)"),
        vec![(0, false), (1, false)]
    );
    assert_eq!(
        arg_uses("(fn($h) => ($p = f($h)) === false ? null : $p)($__phorj_q0_)"),
        vec![(0, false)]
    );
    // A lazy token in a group still open around the argument counts, however deep the argument is.
    assert_eq!(arg_uses("($c ? g(h($__phorj_q0_)) : 0)"), vec![(0, true)]);
    // Quoted text is no token; an argument named inside a double-quoted string counts as lazy.
    assert_eq!(
        arg_uses("implode('?)', $__phorj_q0_) . \"{$__phorj_q1_}\" . $__phorj_q2_"),
        vec![(0, false), (1, true), (2, false)]
    );
    // A closure body names its uses lazily.
    assert_eq!(
        arg_uses("array_map(function($x) { return $x + $__phorj_q0_; }, $__phorj_q1_)"),
        vec![(0, true), (1, false)]
    );
    // The right operand of `&&` / `||` and an arrow function's body run only sometimes.
    assert_eq!(
        arg_uses("f($__phorj_q0_) && g($__phorj_q1_)"),
        vec![(0, false), (1, true)]
    );
    assert_eq!(
        arg_uses("f($__phorj_q0_) || g($__phorj_q1_)"),
        vec![(0, false), (1, true)]
    );
    assert_eq!(arg_uses("fn($x) => $__phorj_q0_"), vec![(0, true)]);
    // In order, once each, eager: nothing to bind.
    assert!(!needs_binding(&[(0, false), (1, false)], &[true, true]));
    // Out of order, a repeat, a skip, a lazy use: bind.
    assert!(needs_binding(&[(1, false), (0, false)], &[true, true]));
    assert!(needs_binding(&[(0, false), (0, false)], &[true]));
    assert!(needs_binding(&[(0, false)], &[true, true]));
    assert!(needs_binding(&[(0, false), (1, true)], &[true, true]));
    // An argument that cannot have an effect (a literal, lambda, local or `this`) may sit anywhere,
    // any number of times; with none that can, nothing is bound.
    assert!(!needs_binding(&[(1, false), (0, false)], &[true, false]));
    assert!(!needs_binding(
        &[(1, false), (0, true), (0, true)],
        &[false, false]
    ));
}

#[test]
fn binding_wraps_the_body_in_source_order() {
    let mut tmp = 4;
    let (binds, args) = bind(
        &["m()".into(), "'x'".into(), "$a . $b".into()],
        &[true, false, true],
        &mut tmp,
    );
    assert_eq!(binds, ["$__phorj_a5 = m()", "$__phorj_a6 = ($a . $b)"]);
    assert_eq!(args, ["$__phorj_a5", "'x'", "$__phorj_a6"]);
    assert_eq!(
        wrap(&binds, "f($__phorj_a6, $__phorj_a5)".into()),
        "[$__phorj_a5 = m(), $__phorj_a6 = ($a . $b), f($__phorj_a6, $__phorj_a5)][2]"
    );
    assert_eq!(wrap(&[], "f()".into()), "f()");
}
