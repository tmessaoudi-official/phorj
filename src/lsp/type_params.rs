//! A type parameter (`T` in `function id<T>(T a): T`) names itself in its declaration, whatever a
//! top-level type of the same name is.

use super::scope::{enclosing_item, enclosing_member};
use crate::ast::{ClassMember, Item, Program};
use crate::token::{Span, Token, TokenKind};

/// The type parameters in reach at `offset`, the innermost first, each list with where its declaration starts:
/// those of the method around it, then those of the function, class, enum or interface.
fn in_reach(program: &Program, offset: usize) -> Vec<(usize, &[String])> {
    let method = |members| match enclosing_member(members, offset) {
        Some(ClassMember::Method(f)) => Some((f.span.start, f.type_params.as_slice())),
        _ => None,
    };
    match enclosing_item(program, offset) {
        Some(Item::Function(f)) => vec![(f.span.start, &f.type_params)],
        Some(Item::Enum(e)) => vec![(e.span.start, &e.type_params)],
        Some(Item::Interface(i)) => vec![(i.span.start, &i.type_params)],
        Some(Item::Class(c)) => {
            let own = (c.span.start, c.type_params.as_slice());
            method(&c.members).into_iter().chain([own]).collect()
        }
        Some(Item::Trait(t)) => method(&t.members).into_iter().collect(),
        Some(Item::Import { .. } | Item::TypeAlias { .. } | Item::Test { .. }) | None => vec![],
    }
}

/// The names of [`in_reach`], for completion.
pub(super) fn names(program: &Program, offset: usize) -> impl Iterator<Item = &String> {
    in_reach(program, offset)
        .into_iter()
        .flat_map(|(_, params)| params)
}

/// Where the type parameter that `name` means at `offset` is written, if it means one.
pub(super) fn definition(text: &str, program: &Program, name: &str, offset: usize) -> Option<Span> {
    let reach = in_reach(program, offset);
    let (start, _) = reach
        .iter()
        .find(|(_, params)| params.iter().any(|p| p == name))?;
    // The case `T` of an enum that has a parameter `T` is no type, nor is a member of that name.
    if let Some(Item::Enum(e)) = enclosing_item(program, offset) {
        let on = |s: &Span| (s.start..=s.start + s.len).contains(&offset);
        if e.variants.iter().any(|v| v.name == name && on(&v.span)) {
            return None;
        }
    }
    let tokens = crate::tokenizer::lex(text).ok()?;
    let on = |t: &Token| {
        (t.span.start..=t.span.start + t.span.len).contains(&offset)
            && matches!(&t.kind, TokenKind::Ident(n) if n == name)
    };
    let member = |w: &[Token]| w[0].kind == TokenKind::Dot && on(&w[1]);
    if tokens.windows(2).any(member) {
        return None;
    }
    // Its list is the first `<…>` of the declaration; a bound there is written after a `:`.
    let mut from = tokens.windows(2).skip_while(|w| w[0].span.start < *start);
    let at = from.find(|w| {
        matches!(w[0].kind, TokenKind::Lt | TokenKind::Comma)
            && matches!(&w[1].kind, TokenKind::Ident(n) if n == name)
    })?;
    Some(at[1].span)
}

#[cfg(test)]
mod tests {
    use crate::lsp::tests::{did_open, req_at};
    use crate::lsp::Server;

    /// `T` is a type of the file on line 1, the parameter of `Box` on 2 to 4 and that of `id` on 5.
    const FILE: &str = "package Main;
type T = int;
class Box<K, T> { constructor(private T v) {}
  function get(): T { T mine = this.v; return mine; }
  function other<U>(U u, T t): T { return t; } }
function id<T>(T a): T { T b = a; return b; }
function plain(T a): T { return a; }
interface Give<T> { function give(): T; }
enum Maybe<T> { Some(T value), None }
trait Same { function same<T>(T a): T { T b = a; return b; } }
enum E<V> { V(V v), None }
class F<T> { function f(T a): E<int> { return new E.V(1); } }
class G<V> { function g(V a): E<int> { return new E.V(1); } }
";

    fn ask(method: &str, line: u32, character: u32) -> String {
        let mut s = Server::default();
        s.handle(&did_open("file:///x.phg", FILE));
        s.handle(&req_at(method, line, character))[0].clone()
    }

    fn at(line: usize, needle: &str, plus: usize) -> (u32, u32) {
        let col = FILE.lines().nth(line).unwrap().find(needle).unwrap() + plus;
        (line as u32, col as u32)
    }

    #[test]
    fn a_type_parameter_hides_a_type_of_its_name() {
        for (from, to) in [
            (at(2, "private T", 8), at(2, "K, T>", 3)),
            (at(3, "T mine", 0), at(2, "K, T>", 3)),
            (at(4, "T t)", 0), at(2, "K, T>", 3)),
            (at(4, "(U u", 1), at(4, "<U>", 1)),
            (at(5, "T b", 0), at(5, "<T>", 1)),
            (at(6, "(T a", 1), at(1, "type T", 0)),
            (at(7, "): T", 3), at(7, "<T>", 1)),
            (at(8, "(T value", 1), at(8, "<T>", 1)),
            (at(9, "T b", 0), at(9, "<T>", 1)),
            (at(10, "(V v", 1), at(10, "<V>", 1)),
        ] {
            let found = ask("definition", from.0, from.1);
            let start = format!("\"start\":{{\"line\":{},\"character\":{}}}", to.0, to.1);
            assert!(found.contains(&start), "{from:?}: {found}");
        }
    }

    /// The case `V` and the parameter `V` of `E` are two names, so a rename of one leaves the other.
    #[test]
    fn a_case_of_an_enum_is_not_its_type_parameter() {
        for (from, line) in [
            (at(10, "{ V(", 2), 10),
            (at(12, "E.V(", 2), 12),
            (at(12, "E.V(", 3), 12),
        ] {
            let found = ask("definition", from.0, from.1);
            let (line, col) = at(line, "<V>", 1);
            let param = format!("\"start\":{{\"line\":{line},\"character\":{col}}}");
            assert!(!found.contains(&param), "{from:?}: {found}");
        }
        let (line, col) = at(10, "(V v", 1);
        let uses = ask("references", line, col);
        assert_eq!(uses.matches("\"uri\"").count(), 2, "{uses}");
    }

    #[test]
    fn completion_offers_the_type_parameters_in_reach() {
        for (from, offered) in [
            (at(4, "T { return t", 0), &["U", "K", "T"][..]),
            (at(5, "T b", 0), &["T"]),
            (at(9, "T b", 0), &["T"]),
            (at(6, "T { return a", 0), &[]),
        ] {
            let got = ask("completion", from.0, from.1);
            for name in ["K", "T", "U"] {
                let item =
                    format!("\"label\":\"{name}\",\"kind\":25,\"detail\":\"type parameter\"");
                assert_eq!(
                    got.contains(&item),
                    offered.contains(&name),
                    "{from:?} {name}: {got}"
                );
            }
        }
    }

    #[test]
    fn its_hover_and_its_uses_are_its_own() {
        let (line, col) = at(5, "T b", 0);
        let hover = ask("hover", line, col);
        assert!(hover.contains("type parameter T"), "{hover}");
        assert!(!hover.contains("int"), "{hover}");
        // `<T>`, `T a`, `: T`, `T b`; and `type T`, `T a`, `: T` of the type.
        let uses = ask("references", line, col);
        assert_eq!(uses.matches("\"uri\"").count(), 4, "{uses}");
        let (line, col) = at(6, "(T a", 1);
        let uses = ask("references", line, col);
        assert_eq!(uses.matches("\"uri\"").count(), 3, "{uses}");
    }
}
