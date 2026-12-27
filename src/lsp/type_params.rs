//! A type parameter (`T` in `function id<T>(T a): T`) names itself in its declaration, whatever a
//! top-level type of the same name is.

use super::scope::{enclosing_item, enclosing_member};
use crate::ast::{ClassMember, Item, Program};
use crate::token::{Span, TokenKind};

/// Where the type parameter that `name` means at `offset` is written, if it means one: that of the method around
/// it, else that of the function, class, enum or interface.
pub(super) fn definition(text: &str, program: &Program, name: &str, offset: usize) -> Option<Span> {
    let has = |params: &[String]| params.iter().any(|p| p == name);
    let (start, declared) = match enclosing_item(program, offset)? {
        Item::Function(f) => (f.span.start, has(&f.type_params)),
        Item::Enum(e) => (e.span.start, has(&e.type_params)),
        Item::Interface(i) => (i.span.start, has(&i.type_params)),
        Item::Class(c) => match enclosing_member(&c.members, offset) {
            Some(ClassMember::Method(f)) if has(&f.type_params) => (f.span.start, true),
            _ => (c.span.start, has(&c.type_params)),
        },
        Item::Import { .. } | Item::Trait(_) | Item::TypeAlias { .. } | Item::Test { .. } => {
            return None
        }
    };
    if !declared {
        return None;
    }
    // Its list is the first `<…>` of the declaration; a bound there is written after `implements`.
    let tokens = crate::tokenizer::lex(text).ok()?;
    let mut from = tokens.windows(2).skip_while(|w| w[0].span.start < start);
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
        ] {
            let found = ask("definition", from.0, from.1);
            let start = format!("\"start\":{{\"line\":{},\"character\":{}}}", to.0, to.1);
            assert!(found.contains(&start), "{from:?}: {found}");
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
