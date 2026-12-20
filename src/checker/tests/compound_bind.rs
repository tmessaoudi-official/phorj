//! COMPOUND-HOOK-STEP-TWICE: the checker and `lower_compound_assigns` read one fact per field step.

use super::support::*;
use crate::types::Ty;

const SRC: &str = r#"import Core.Runtime.Entry; import Core.Runtime.EntryKind;
class Acct { mutable int n = 0; constructor() {} }
class Wallet { Acct inner = new Acct(); constructor() {} }
function make(Wallet w): Wallet { return w; }
#[Entry(kind: EntryKind.Cli)] function main(): void { Wallet w = new Wallet(); make(w).inner.n += 1; }"#;

/// Every compound temporary of `p`, as `(name, still untyped)`.
fn temps(p: &Program) -> Vec<(String, bool)> {
    let dump = format!("{p:?}");
    dump.match_indices("name: \"__phorj_ca")
        .map(|(i, _)| {
            let name: String = dump[i + 7..].chars().take_while(|c| *c != '"').collect();
            let head = &dump[..i];
            let ty = &head[head.rfind("VarDecl {").expect("a temporary is a VarDecl")..];
            (name, ty.contains("ty: Infer("))
        })
        .collect()
}

fn lowered(conflict: bool) -> Vec<(String, bool)> {
    let p = prog(SRC);
    let mut inferred = check_resolutions(&p).expect("checks").5;
    if conflict {
        // What a second check of the body under another type leaves at the bound step.
        for ty in inferred.values_mut() {
            if matches!(ty, Ty::Named(n, _) if n == "Acct") {
                *ty = Ty::Error;
            }
        }
    }
    let p = lower_compound_assigns(p, &inferred);
    temps(&crate::checker::materialize_inferred_types(p, &inferred))
}

#[test]
fn a_bound_class_step_is_one_typed_temporary() {
    let got = lowered(false);
    assert_eq!(got.len(), 1, "{got:?}");
    assert!(!got[0].1, "the bound step is typed: {got:?}");
}

#[test]
fn a_step_the_lowering_declines_still_finds_its_inner_parts_typed() {
    // The lowering falls back to binding the root `make(w)`, which the checker recorded too.
    let got = lowered(true);
    assert_eq!(got.len(), 1, "{got:?}");
    assert!(!got[0].1, "the root temporary is typed: {got:?}");
}
