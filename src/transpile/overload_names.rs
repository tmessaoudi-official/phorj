//! The PHP names of an overload set's members: each member's body is emitted under
//! `<leaf>__ovl_<Owner>_<signature>`, keyed by its declaring class and its parameter types, never by
//! its position. A subclass must redeclare a whole set (`E-OVERRIDE-SIG`) and gets its own
//! dispatcher, so no member is ever overridden one by one: a name unique to its owner lets every
//! dispatcher reach exactly its own class's members, through `parent::`, through the trait alias that
//! emulates a second parent (`TB::m as __super_B_m`), or through a virtual call. A positional
//! `__ovl_<i>` paired `W::show(int)` with `V::show(string)` and PHP refused the class
//! (OVERLOAD-MEMBER-ORDER); a shared name let `parent::show` re-enter the subclass's member
//! (PARENT-OVERLOAD-CALL).

use super::Transpiler;
use crate::ast::{FunctionDecl, Type};
use std::collections::HashSet;

impl Transpiler {
    /// Whether a type that `owner` inherits from declares several methods `name`. For a trait,
    /// the types above the classes that use it count too.
    pub(super) fn set_above(&self, owner: &str, name: &str) -> bool {
        let mut seen: HashSet<String> = HashSet::new();
        let mut stack = self.supers_of(owner);
        stack.extend(self.users_of(owner).iter().flat_map(|u| self.supers_of(u)));
        while let Some(t) = stack.pop() {
            if t == owner || !seen.insert(t.clone()) {
                continue;
            }
            if self.method_sets.contains(&(t.clone(), name.to_string())) {
                return true;
            }
            stack.extend(self.supers_of(&t));
        }
        false
    }
}

/// The PHP names of a set's members, in `ovls` order. Two members whose types differ only where the
/// slug does not look (a tuple's labels, a function type's `throws`) would share a name, which PHP
/// refuses as a redeclaration: those, and only those, take their position as a suffix.
/// `owner` is the declaring class or trait of a method set (`None` for free functions).
pub(super) fn member_names(leaf: &str, owner: Option<&str>, ovls: &[&FunctionDecl]) -> Vec<String> {
    let head = match owner {
        Some(o) => format!("{leaf}__ovl_{}_", ident(o)),
        None => format!("{leaf}__ovl_"),
    };
    let names: Vec<String> = ovls.iter().map(|f| ovl_member_name(&head, f)).collect();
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

/// The PHP name of overload `f`: `head` (`<leaf>__ovl_` and the owner) and its signature.
fn ovl_member_name(head: &str, f: &FunctionDecl) -> String {
    let sig: Vec<String> = f.params.iter().map(|p| slug(&p.ty)).collect();
    format!("{head}{}", sig.join("_C_"))
}

/// `name` spelled as a PHP identifier fragment.
pub(super) fn ident(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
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
            let base = ident(name);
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
        let names = member_names("f", None, &refs);
        assert_eq!(names[0], "f__ovl_any_L_int_C_string_R");
        assert_eq!(names[1], "f__ovl_bool");
        // A union names alike in either order.
        let g = decls("function f(string | int x): int { return 1; }");
        assert_eq!(member_names("f", None, &[&g[0]])[0], names[0]);
        // A method set carries its owner, so two classes' members never share a name.
        assert_eq!(
            member_names("f", Some("Acme.V"), &[&g[0]])[0],
            "f__ovl_Acme_V_any_L_int_C_string_R"
        );
        // The two tuples differ only in labels, which the slug ignores: positions keep them apart.
        assert_eq!(names[2], "f__ovl_tup_L_int_C_string_R_P2");
        assert_eq!(names[3], "f__ovl_tup_L_int_C_string_R_P3");
    }
}
