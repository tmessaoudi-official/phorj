//! Every argument of a native call is evaluated once, left to right as written (DEC-643;
//! PHP-ARG-ORDER, PHP-EMITTER-REPEATS-ARGUMENT).
//!
//! A native's `php` emitter receives each argument's PHP text and places it where the builtin wants
//! it: `List.map(xs, f)` is `array_map(f, xs)`, `Map.getOrDefault(m, k, d)` names `m` and `k` twice
//! and `d` only on its false branch. The native legs evaluate the arguments once each, in source
//! order, before the call, so a side effect in an argument ran out of order, twice, or not at all on
//! the PHP leg.
//!
//! The fix is made here, once, for every emitter. The emitter is probed with placeholder variables to
//! learn where it puts each argument. When an argument that can have an effect (anything but a
//! literal or a lambda) is placed out of order, more than once, never, or after a conditional token,
//! those arguments are bound to temporaries first, inside an array literal, which PHP evaluates left
//! to right: `[$__phorj_a1 = m(), $__phorj_a2 = k(), $__phorj_a3 = d(), BODY][3]`. Binding inside
//! the expression, not before the statement, keeps an enclosing `&&` or `?:` lazy. A call whose
//! arguments are all literals, lambdas, or already in order is emitted exactly as before.

use crate::ast::{Expr, StrPart};

/// The placeholder the probe passes for argument `i`. `$__phorj_` is not a writable Phorj name, so it
/// never meets a user variable, and no emitter or helper spells `__phorj_q`.
pub(super) fn probe_arg(i: usize) -> String {
    format!("$__phorj_q{i}_")
}

/// The arguments the probed text names, in text order, each with whether PHP may skip it.
///
/// An argument is lazy when a group still open around it holds a token after which PHP may skip what
/// follows: a ternary, `??` or `?->` (`?`), `&&`, `||`, an arrow function body (`=>`), or a block
/// (`{`, a closure or `match` body). A group that closed before the argument does not count, so an
/// immediately invoked closure's own arguments, `(function($a){ … })($__phorj_q0_)`, are eager.
/// Quoted text is skipped (a `'?'` or `')'` in it is no token); an argument named inside a
/// double-quoted string counts as lazy, which only costs a binding. The test errs toward lazy
/// (a `=>` in an array literal, a finished ternary earlier in the same group), never the other way.
pub(super) fn arg_uses(text: &str) -> Vec<(usize, bool)> {
    const MARK: &[u8] = b"$__phorj_q";
    let b = text.as_bytes();
    // One flag per open group, the whole text being the outermost: whether a lazy token was seen in it.
    let mut open = vec![false];
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i..].starts_with(MARK) {
            let len = b[i + MARK.len()..]
                .iter()
                .take_while(|c| c.is_ascii_digit())
                .count();
            if let Ok(n) = text[i + MARK.len()..i + MARK.len() + len].parse::<usize>() {
                out.push((n, open.contains(&true)));
            }
            i += MARK.len() + len;
            continue;
        }
        match b[i] {
            q @ (b'\'' | b'"') => {
                // Skip to the closing quote; a placeholder inside a "…" string is lazy.
                let mut j = i + 1;
                while j < b.len() && b[j] != q {
                    if q == b'"' && b[j..].starts_with(MARK) {
                        let len = b[j + MARK.len()..]
                            .iter()
                            .take_while(|c| c.is_ascii_digit())
                            .count();
                        if let Ok(n) = text[j + MARK.len()..j + MARK.len() + len].parse::<usize>() {
                            out.push((n, true));
                        }
                    }
                    j += if b[j] == b'\\' { 2 } else { 1 };
                }
                i = j + 1;
                continue;
            }
            b'(' | b'[' => open.push(false),
            b'{' => open.push(true),
            b')' | b']' | b'}' if open.len() > 1 => {
                open.pop();
            }
            b'?' => *open.last_mut().expect("the outermost group") = true,
            b'&' | b'|' if b.get(i + 1) == Some(&b[i]) => {
                *open.last_mut().expect("the outermost group") = true;
            }
            b'=' if b.get(i + 1) == Some(&b'>') => {
                *open.last_mut().expect("the outermost group") = true;
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// Whether argument `e` can have an effect, or read state another argument's effect can change, so it
/// must keep its place: anything but a literal, a lambda (creating it does nothing, its captures are
/// by value), a local or `this`. No Phorj expression assigns a caller's local (assignment is a
/// statement, a lambda captures by value), so reading one gives the same value whenever it runs; a
/// field read (`this.items`) stays in, since a call beside it may change the shared instance or run
/// a hook.
pub(super) fn ordered(e: &Expr) -> bool {
    match e {
        Expr::Int(..)
        | Expr::Float(..)
        | Expr::Decimal { .. }
        | Expr::Bool(..)
        | Expr::Null(..)
        | Expr::Bytes(..)
        | Expr::Ident(..)
        | Expr::This(..)
        | Expr::Lambda { .. } => false,
        Expr::Str(parts, _) => parts.iter().any(|p| matches!(p, StrPart::Expr(_))),
        // A collection literal does nothing of its own: it is ordered when an element is.
        Expr::List(items, _) | Expr::Tuple(items, ..) => items.iter().any(ordered),
        Expr::Map(pairs, _) => pairs.iter().any(|(k, v)| ordered(k) || ordered(v)),
        _ => true,
    }
}

/// Whether the emitter's placement (`uses`, from [`arg_uses`]) breaks the rule for the `ordered`
/// arguments: one is named out of order, twice, never, or after a lazy token. Only then is anything
/// bound; a call with no `ordered` argument never is.
pub(super) fn needs_binding(uses: &[(usize, bool)], ordered: &[bool]) -> bool {
    let seen: Vec<(usize, bool)> = uses
        .iter()
        .copied()
        .filter(|(i, _)| ordered.get(*i).copied().unwrap_or(false))
        .collect();
    let want: Vec<usize> = (0..ordered.len()).filter(|i| ordered[*i]).collect();
    seen.iter().any(|(_, lazy)| *lazy) || seen.iter().map(|(i, _)| *i).ne(want.iter().copied())
}

/// Bind each `ordered` argument to a fresh temporary, in source order: the binding texts, and the
/// arguments to emit with (the temporary in place of each bound one).
pub(super) fn bind(
    argv: &[String],
    ordered: &[bool],
    tmp: &mut usize,
) -> (Vec<String>, Vec<String>) {
    let mut binds = Vec::new();
    let mut args = argv.to_vec();
    for (i, a) in args.iter_mut().enumerate() {
        if ordered.get(i).copied().unwrap_or(false) {
            *tmp += 1;
            let name = format!("$__phorj_a{tmp}");
            let value = if super::names::is_atomic_php(a) {
                a.clone()
            } else {
                format!("({a})")
            };
            binds.push(format!("{name} = {value}"));
            *a = name;
        }
    }
    (binds, args)
}

/// The call with its bindings in front: `[b1, …, bn, body][n]`, or `body` alone when nothing is bound.
pub(super) fn wrap(binds: &[String], body: String) -> String {
    if binds.is_empty() {
        body
    } else {
        format!("[{}, {body}][{}]", binds.join(", "), binds.len())
    }
}

#[cfg(test)]
#[path = "native_order_tests.rs"]
mod tests;
