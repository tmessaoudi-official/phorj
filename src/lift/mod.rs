//! M-Lift — the **inverse** of `transpile`: read PHP, emit a Phorj **draft** (`phg lift foo.php`).
//!
//! Deliberately named `lift`, NOT "transpile": the downward direction (Phorj→PHP) is total and
//! byte-identity-verified; the upward direction is **best-effort, review-required** — PHP is larger
//! and dynamic, Phorj is smaller and typed, so the map is partial by nature (see the plan's
//! verdict). A lift is a scaffold a human checks, annotated `// lifted (verify)`; anything dynamic
//! (`$$x`, `eval`, magic methods) is refused loudly (`// CANNOT LIFT: <reason>`), never guessed.
//!
//! Build order (demo angle first): **L1 PHP lexer** → L2 Tier-1 parser → L3 Phorj pretty-printer →
//! L4 lifter → L6 `phg lift` CLI + playground "paste PHP → see Phorj". This file is the module root;
//! L1 lives in [`lexer`].

/// The banner `phg lift` prefixes to every draft. ONE constant, shared with the shipped-pair gate
/// (`tests_examples.rs`), so the CLI output and the gate can never disagree about the header.
pub const LIFT_BANNER: &str =
    "// lifted (verify) — a best-effort PHP->Phorj draft; review before trusting it.";

pub mod ast;
mod ast_exprs;
mod ast_names;
mod escapes;
pub mod lexer;
pub mod lifter;
mod name_refs;
mod numbers;
pub mod parser;
pub mod printer;
pub mod project;
mod words;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod parser_tests;
#[cfg(test)]
mod parser_tests_attrs;
#[cfg(test)]
mod parser_tests_closures;
#[cfg(test)]
mod parser_tests_doc_errors;
#[cfg(test)]
mod parser_tests_ns;
#[cfg(test)]
mod parser_tests_refusals;

#[cfg(test)]
mod parser_tests_try;

#[cfg(test)]
mod printer_tests;
#[cfg(test)]
mod tests_examples;

#[cfg(test)]
mod lifter_tests;
#[cfg(test)]
mod lifter_tests_arity;
#[cfg(test)]
mod lifter_tests_attrs;
#[cfg(test)]
mod lifter_tests_binders;
#[cfg(test)]
mod lifter_tests_callable;
#[cfg(test)]
mod lifter_tests_closures;
#[cfg(test)]
mod lifter_tests_compound_place;
#[cfg(test)]
mod lifter_tests_const_arrays;
#[cfg(test)]
mod lifter_tests_division;
#[cfg(test)]
mod lifter_tests_echo_registry;
#[cfg(test)]
mod lifter_tests_empty;
#[cfg(test)]
mod lifter_tests_enums;
#[cfg(test)]
mod lifter_tests_escapes;
#[cfg(test)]
mod lifter_tests_first_class;
#[cfg(test)]
mod lifter_tests_foreach_destructure;
#[cfg(test)]
mod lifter_tests_hoist;
#[cfg(test)]
mod lifter_tests_interp_holes;
#[cfg(test)]
mod lifter_tests_keyword_names;
#[cfg(test)]
mod lifter_tests_list;
#[cfg(test)]
mod lifter_tests_map_union;
#[cfg(test)]
mod lifter_tests_match_true;
#[cfg(test)]
mod lifter_tests_meanings;
#[cfg(test)]
mod lifter_tests_ns;
#[cfg(test)]
mod lifter_tests_octal;
#[cfg(test)]
mod lifter_tests_ordering;
#[cfg(test)]
mod lifter_tests_php83;
#[cfg(all(test, feature = "regex"))]
mod lifter_tests_preg;
#[cfg(all(test, feature = "regex"))]
mod lifter_tests_preg_all;
#[cfg(all(test, feature = "regex"))]
mod lifter_tests_preg_captures;
#[cfg(test)]
mod lifter_tests_reassigned_params;
#[cfg(test)]
mod lifter_tests_refusals;
#[cfg(test)]
mod lifter_tests_reordered;
#[cfg(test)]
mod lifter_tests_shapes;
#[cfg(test)]
mod lifter_tests_shapes_calls;
#[cfg(test)]
mod lifter_tests_shapes_props;
#[cfg(test)]
mod lifter_tests_spread;
#[cfg(test)]
mod lifter_tests_static_local;
#[cfg(test)]
mod lifter_tests_ternary_stmt;
#[cfg(test)]
mod lifter_tests_throw_expr;
#[cfg(test)]
mod lifter_tests_throws;
#[cfg(test)]
mod lifter_tests_var_locals;
