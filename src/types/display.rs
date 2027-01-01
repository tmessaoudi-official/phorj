//! How a checker type reads in a diagnostic, an editor hover and `phg explain`.

use super::{Ty, DROPPED_MARK, OWN_MARK};
use std::fmt;

impl fmt::Display for Ty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Ty::Int => write!(f, "int"),
            Ty::Float => write!(f, "float"),
            Ty::Decimal => write!(f, "decimal"),
            Ty::Bool => write!(f, "bool"),
            Ty::String => write!(f, "string"),
            Ty::Bytes => write!(f, "bytes"),
            Ty::Html => write!(f, "Html"),
            Ty::Attr => write!(f, "Attr"),
            Ty::Void => write!(f, "void"),
            Ty::Empty => write!(f, "empty"),
            Ty::Never => write!(f, "never"),
            Ty::Named(n, args) => {
                if args.is_empty() {
                    write!(f, "{n}")
                } else if let ("Task", [t, errors @ ..]) = (n.as_str(), &args[..]) {
                    write!(f, "Task<{t}>")?;
                    for (i, e) in errors.iter().enumerate() {
                        write!(f, "{}{e}", if i == 0 { " throws " } else { ", " })?;
                    }
                    Ok(())
                } else {
                    let a = args
                        .iter()
                        .map(|a| a.to_string())
                        .collect::<Vec<_>>()
                        .join(", ");
                    write!(f, "{n}<{a}>")
                }
            }
            Ty::List(e) => write!(f, "List<{e}>"),
            Ty::FixedList(e, n) => write!(f, "[{e}; {n}]"),
            Ty::Map(k, v) => write!(f, "Map<{k}, {v}>"),
            Ty::Set(e) => write!(f, "Set<{e}>"),
            Ty::Tuple(ts, ls) => {
                // DEC-504: named and positional tuples render through ONE helper so the two
                // spellings cannot drift between diagnostics, LSP hover and `phg explain`.
                crate::ast::render_members(f, ts, ls.as_deref())
            }
            // A union inner needs parens — `(A | B)?` — or the rendered form re-reads as
            // `A | (B?)` (`?` binds to its immediate member in the grammar). DEC-253.
            // Row 5y: `?` binds tightest — `(int) -> int?` is a function RETURNING `int?`.
            Ty::Optional(e)
                if matches!(**e, Ty::Union(_) | Ty::Intersection(_) | Ty::Function(..)) =>
            {
                write!(f, "({e})?")
            }
            Ty::Optional(e) => write!(f, "{e}?"),
            Ty::Null => write!(f, "null"),
            Ty::Param(n) => match n.strip_suffix(DROPPED_MARK) {
                Some(n) => write!(f, "parent's {n}"),
                None => write!(f, "{}", n.trim_end_matches(OWN_MARK)),
            },
            Ty::Union(members) => {
                let m = members
                    .iter()
                    .map(|t| t.to_string())
                    .collect::<Vec<_>>()
                    .join(" | ");
                write!(f, "{m}")
            }
            Ty::Intersection(members) => {
                let m = members
                    .iter()
                    .map(|t| t.to_string())
                    .collect::<Vec<_>>()
                    .join(" & ");
                write!(f, "{m}")
            }
            Ty::Error => write!(f, "<error>"),
            Ty::Unknown => write!(f, "unknown"),
            Ty::Function(params, ret, throws) => {
                let ps = params
                    .iter()
                    .map(|p| p.to_string())
                    .collect::<Vec<_>>()
                    .join(", ");
                // A non-throwing function prints exactly as before (byte-identity of existing messages);
                // a throwing one appends ` throws A, B` in the canonical sorted order (DEC-222).
                if throws.is_empty() {
                    write!(f, "({ps}) -> {ret}")
                } else {
                    let es = throws
                        .iter()
                        .map(|e| e.to_string())
                        .collect::<Vec<_>>()
                        .join(", ");
                    write!(f, "({ps}) -> {ret} throws {es}")
                }
            }
        }
    }
}
