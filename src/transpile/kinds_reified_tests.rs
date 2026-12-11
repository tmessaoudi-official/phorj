//! `kind_of_ty` must give a checker type the kind `kind_of_type_in` gives the annotation that spells
//! it: the fallback and the annotated path would otherwise pick different PHP operators for one value.

use super::super::kinds_generic::kind_of_type_in;
use super::*;
use crate::token::Span;

fn named(name: &str, args: Vec<Type>) -> Type {
    Type::Named {
        name: name.to_string(),
        args,
        span: Span {
            start: 0,
            len: 0,
            line: 1,
            col: 1,
        },
    }
}

#[test]
fn the_ty_map_agrees_with_the_annotation_map() {
    let cases: Vec<(Type, Ty)> = vec![
        (named("int", vec![]), Ty::Int),
        (named("float", vec![]), Ty::Float),
        (named("decimal", vec![]), Ty::Decimal),
        (named("string", vec![]), Ty::String),
        (named("bool", vec![]), Ty::Bool),
        (
            named("List", vec![named("int", vec![])]),
            Ty::List(Box::new(Ty::Int)),
        ),
        (
            named(
                "Map",
                vec![named("string", vec![]), named("decimal", vec![])],
            ),
            Ty::Map(Box::new(Ty::String), Box::new(Ty::Decimal)),
        ),
        (named("Box", vec![]), Ty::Named("Box".into(), vec![])),
        (
            named("Box", vec![named("int", vec![])]),
            Ty::Named("Box".into(), vec![Ty::Int]),
        ),
        (
            Type::Optional {
                inner: Box::new(named("float", vec![])),
                span: Span {
                    start: 0,
                    len: 0,
                    line: 1,
                    col: 1,
                },
            },
            Ty::Optional(Box::new(Ty::Float)),
        ),
    ];
    for (annotation, ty) in &cases {
        assert_eq!(
            kind_of_ty(ty),
            kind_of_type_in(annotation, &[]),
            "`{ty}` and its annotation map to different kinds"
        );
    }
}

#[test]
fn a_conflicting_or_unknown_record_is_not_a_kind() {
    let mut r = Reified::default();
    r.operands.insert(1, Ty::Int);
    r.operands.insert(2, Ty::Float);
    r.operand_conflicts.insert(2);
    r.operands.insert(3, Ty::Error);
    let kinds = reified_kinds(&r);
    assert_eq!(kinds.get(&1), Some(&OpKind::Int));
    assert_eq!(kinds.get(&2), None, "a conflicting record is skipped");
    assert_eq!(kinds.get(&3), None, "an unknown type is not a kind");
}
