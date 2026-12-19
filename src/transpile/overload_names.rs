//! The PHP names of an overload set's members (OVERLOAD-MEMBER-ORDER): each member's body is emitted
//! under `<leaf>__ovl_<signature>`, keyed by its parameter types, never by its position. A subclass
//! that redeclares a parent's overloads in another order (or only some of them) then overrides each
//! one by name, as on the native legs; a positional `__ovl_<i>` paired `W::show(int)` with
//! `V::show(string)` and PHP refused the class.

use crate::ast::{FunctionDecl, Type};

/// The PHP names of a set's members, in `ovls` order. Two members whose types differ only where the
/// slug does not look (a tuple's labels, a function type's `throws`) would share a name, which PHP
/// refuses as a redeclaration: those, and only those, take their position as a suffix.
pub(super) fn member_names(leaf: &str, ovls: &[&FunctionDecl]) -> Vec<String> {
    let names: Vec<String> = ovls.iter().map(|f| ovl_member_name(leaf, f)).collect();
    names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            if names.iter().filter(|m| *m == n).count() > 1 {
                format!("{n}_P{i}")
            } else {
                n.clone()
            }
        })
        .collect()
}

/// The PHP method or function name of overload `f` of the set named `leaf`.
fn ovl_member_name(leaf: &str, f: &FunctionDecl) -> String {
    let sig: Vec<String> = f.params.iter().map(|p| slug(&p.ty)).collect();
    if sig.is_empty() {
        format!("{leaf}__ovl_")
    } else {
        format!("{leaf}__ovl_{}", sig.join("_C_"))
    }
}

/// A PHP-identifier spelling of `t` that two spellings of one type share (a union's or an
/// intersection's members are sorted) and two different types do not.
fn slug(t: &Type) -> String {
    let list = |ts: &[Type], sorted: bool| {
        let mut parts: Vec<String> = ts.iter().map(slug).collect();
        if sorted {
            parts.sort();
        }
        parts.join("_C_")
    };
    match t {
        Type::Named { name, args, .. } => {
            let base: String = name
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .collect();
            if args.is_empty() {
                base
            } else {
                format!("{base}_L_{}_R", list(args, false))
            }
        }
        Type::Optional { inner, .. } => format!("opt_L_{}_R", slug(inner)),
        Type::Union(ms, _) => format!("any_L_{}_R", list(ms, true)),
        Type::Intersection(ms, _) => format!("all_L_{}_R", list(ms, true)),
        Type::Infer(_) => "infer".to_string(),
        Type::Function { params, ret, .. } => {
            format!("fn_L_{}_T_{}_R", list(params, false), slug(ret))
        }
        Type::FixedList { elem, len, .. } => format!("fix{len}_L_{}_R", slug(elem)),
        Type::Tuple(ms, _, _) => format!("tup_L_{}_R", list(ms, false)),
        // An erased type parameter, by its position in its class's own list when it has one.
        Type::Erased(_, pos) => pos.map_or_else(|| "erased".to_string(), |p| format!("erased{p}")),
    }
}

#[cfg(test)]
mod tests {
    use super::member_names;
    use crate::ast::{FunctionDecl, Item};

    fn decls(src: &str) -> Vec<FunctionDecl> {
        let toks = crate::tokenizer::lex(src).expect("lex ok");
        let prog = crate::parser::Parser::new(toks)
            .parse_program()
            .expect("parse ok");
        prog.items
            .into_iter()
            .filter_map(|it| match it {
                Item::Function(f) => Some(f),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn members_are_named_by_signature_and_unique() {
        let fs = decls(
            "function f(int | string x): int { return 1; } function f(bool b): int { return 2; } \
             function f((a: int, b: string) t): int { return 3; } function f((c: int, d: string) t): int { return 4; }",
        );
        let refs: Vec<&FunctionDecl> = fs.iter().collect();
        let names = member_names("f", &refs);
        assert_eq!(names[0], "f__ovl_any_L_int_C_string_R");
        assert_eq!(names[1], "f__ovl_bool");
        // A union names alike in either order.
        let g = decls("function f(string | int x): int { return 1; }");
        assert_eq!(member_names("f", &[&g[0]])[0], names[0]);
        // The two tuples differ only in labels, which the slug ignores: positions keep them apart.
        assert_eq!(names[2], "f__ovl_tup_L_int_C_string_R_P2");
        assert_eq!(names[3], "f__ovl_tup_L_int_C_string_R_P3");
    }
}
