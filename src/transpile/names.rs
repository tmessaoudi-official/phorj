//! Transpiler — PHP name shaping: namespaces, reserved-name mangling, variant names.

use super::*;

pub(super) fn namespace_of(name: &str) -> String {
    match name.rfind('\\') {
        Some(i) => name[..i].to_string(),
        None => "Main".to_string(),
    }
}

/// The trailing segment of a mangled name (`Acme\Util\compute` ⇒ `compute`), used as the function's
/// declared name inside its `namespace` block. A bare name is returned unchanged.
pub(super) fn last_segment(name: &str) -> &str {
    name.rsplit('\\').next().unwrap_or(name)
}

/// DEC-329.3: the PHP class name of an enum variant, SCOPED by its owning enum —
/// `Shape.Circle` ⇒ `final class Shape_Circle extends Shape`. Two enums sharing a variant name
/// emit distinct classes, so the old flat-name collision (the pre-329.3
/// `E-TRANSPILE-VARIANT-COLLISION` refusal) cannot occur, and the pre-329.3 reserved-word mangle
/// (`Int`→`Int_`) is subsumed: a scoped name always carries the `Enum_` prefix, so it can never be
/// a bare PHP reserved word. The name is **transpiler-only**: interp/VM address a variant by
/// its Phorj name (`EnumVal.variant`), and the PHP debug renderer maps the class back to
/// `Enum.Variant(…)` via the DEC-238 rows — program stdout is unaffected. The always-present PHP
/// builtin class/interface list is still guarded (DEC-213 single source — underscore builtins like
/// `__PHP_Incomplete_Class` exist); the unbounded extension-loaded tail stays caught by the
/// transpile→real-PHP oracle.
pub(super) fn php_scoped_variant_name(enum_name: &str, variant: &str) -> String {
    // Both trailing segments: the enum leaf scopes, the variant leaf names (`\Ns\Shape.Circle`
    // declares inside its namespace block, so the class name itself is namespace-free).
    let name = format!("{}_{}", last_segment(enum_name), last_segment(variant));
    if crate::php_names::is_php_builtin_class_name(&name) {
        format!("{name}_")
    } else {
        name
    }
}

/// The PHP name for a phorj FREE function, mangled when it would redeclare a builtin (DEC-420).
///
/// **Why mangle rather than reject** (developer-ruled 2026-07-31): rejecting would break programs that
/// compile today, and DEC-213 already set the precedent by mangling colliding enum VARIANTS instead of
/// refusing them. The trailing `_` is that same convention, so the two collision fixes read alike.
///
/// **Both the definition and every call site must route through here**, or the mangle turns one fatal
/// (`Cannot redeclare function count()`) into a different one (`Call to undefined function count_()`).
/// The sites are: the definition (`emit_function_named`) and an overload set's dispatcher
/// (`emit_overload_set`), the call (`emit_call`), the first-class-callable reference (`name(...)`) and
/// the `use function \Main\…` import of each other namespace block (`program_emit`).
///
/// Only the LAST segment is considered and rewritten, and it is rewritten in the namespaced (project)
/// emission too: a namespaced `Acme\Util\count` does not collide with the global builtin, but every
/// `Main` function is also `use function`-imported into each other namespace block, where a bare
/// `count` would hijack the builtin the emitted code calls there, and PHP 8.6 deprecates `let`/`is`
/// even namespaced (DEC-594). Keying on the leaf in both modes keeps the definition, every call, every
/// reference and every `use function` line on one name.
///
/// METHODS are never passed here — a `count()` method on a class is perfectly legal PHP.
pub(super) fn php_free_fn_name(name: &str) -> String {
    let leaf = last_segment(name);
    if !crate::php_names::is_php_builtin_function_name(leaf) {
        return name.to_string();
    }
    match name.rfind('\\') {
        Some(i) => format!("{}{}_", &name[..=i], leaf),
        None => format!("{leaf}_"),
    }
}

/// Property names PHP's `\Exception` declares untyped (M-faults 2b): `message` and `code`, plus the
/// private `previous`, which any type may redeclare. A Phorj `Error` subtype transpiles to
/// `extends \Exception`, so a promoted/declared field with one of these names would be a typed
/// redeclaration of an inherited untyped property — a PHP fatal — and must be emitted untyped.
/// `file` (`string`) and `line` (`int`) are typed there, so they keep their declared type, which
/// must then match it (TRANSPILE-ERROR-SUBCLASS).
pub(super) fn exception_reserved(name: &str) -> bool {
    matches!(name, "message" | "code" | "previous")
}

/// Whether `ty` is the built-in marker `Error` (bare `Error` or optional `Error?`). Used by M-faults
/// 2c to recognize a conventional `cause` field whose value feeds PHP's native exception chain. A
/// type literally named `Error` in PHP would resolve to the unrelated *engine* `Error` class, so an
/// `Error`-typed cause must be emitted as `?\Throwable` (the type of `\Exception::$previous`), which
/// accepts every Phorj `Error` (each transpiles to `extends \Exception`).
pub(super) fn is_error_marker_type(ty: &Type) -> bool {
    match ty {
        Type::Named { name, .. } => name == "Error",
        Type::Optional { inner, .. } => is_error_marker_type(inner),
        _ => false,
    }
}

impl Transpiler {
    /// The PHP name of a multiple-inheritance companion of class `name`: its interface (`prefix` `I`) or
    /// its trait (`T`). The prefix goes on the leaf and the namespace is kept (`Lib\A` ⇒ `\Lib\IA`), so it
    /// resolves from any namespace block like [`php_type_ref`]; a bare name stays bare (`A` ⇒ `IA`), so a
    /// single-package program is byte-identical (MI-CROSS-PACKAGE-TRANSPILE).
    pub(super) fn mi_companion_ref(&self, prefix: &str, name: &str) -> String {
        let leaf = last_segment(name);
        php_type_ref(&format!(
            "{}{}",
            &name[..name.len() - leaf.len()],
            self.mi_companion_decl(prefix, name)
        ))
    }

    /// The declared name of that companion, written in the class's own namespace block (the leaf only).
    /// `IF` is a PHP keyword and `IShape` may be a type of the program's own: the companion is then
    /// `F_I`, which only a case of an enum of the class's own name could take.
    pub(super) fn mi_companion_decl(&self, prefix: &str, name: &str) -> String {
        let leaf = last_segment(name);
        let made = format!("{prefix}{leaf}");
        if self.type_leaves.contains(&made.to_ascii_lowercase())
            || crate::checker::is_php_reserved_symbol_name(&made, "class")
            || crate::php_names::is_php_builtin_class_name(&made)
        {
            format!("{leaf}_{prefix}")
        } else {
            made
        }
    }
}

/// The last name segment, lower-cased as PHP compares them, of every type `program` declares.
pub(super) fn type_leaves(program: &Program) -> HashSet<String> {
    program
        .items
        .iter()
        .filter_map(|it| match it {
            Item::Class(c) => Some(&c.name),
            Item::Enum(e) => Some(&e.name),
            Item::Interface(i) => Some(&i.name),
            Item::Trait(t) => Some(&t.name),
            _ => None,
        })
        .map(|n| last_segment(n).to_ascii_lowercase())
        .collect()
}

/// A type *reference* in PHP: a mangled (`\`-bearing) cross-package name becomes an absolute FQN
/// (leading `\`, so it resolves regardless of the surrounding `namespace` block — uniform with
/// function de-mangling, no `use`); a bare same-/`Main`-namespace name stays bare (M-RT cross-package
/// types). Byte-identical to the pre-lift output for a single-package program (no `\` names).
pub(super) fn php_type_ref(name: &str) -> String {
    if name.contains('\\') {
        format!("\\{name}")
    } else {
        php_class_name(name)
    }
}

/// The name `name` is declared by in PHP, written inside its package's `namespace` block. A package's own type may
/// carry the name of a class of PHP: no other leg renames it, and in a namespace nothing collides.
pub(super) fn php_class_decl(name: &str) -> String {
    if name.contains('\\') {
        last_segment(name).to_string()
    } else {
        php_class_name(name)
    }
}

/// Mangle a PHP-reserved **class/enum** name that a Phorj type name would collide with. The only
/// case today is `RoundingMode`: PHP 8.4+ ships a built-in `enum RoundingMode`, so the injected M-NUM
/// S2 enum (`abstract class RoundingMode` + its variant subclasses) would otherwise fatal with
/// "cannot extend enum RoundingMode". Append `_` (`RoundingMode` → `RoundingMode_`), transpiler-only:
/// interp/VM address the enum by its Phorj name (`EnumVal.ty`), never a PHP class name, so
/// program stdout is unaffected. Distinct from [`php_variant_name`] (which mangles reserved *variant*
/// names like `Int`); the enum *type* name and its variant names mangle independently.
pub(super) fn php_class_name(name: &str) -> String {
    // `Iterator` (DEC-257): the injected `Core.IteratorModule` interface collides with PHP's root
    // builtin interface `Iterator` in the (un-namespaced) transpiled output — same mangle, same
    // rationale as `RoundingMode`. interp/VM never see a PHP class name, so stdout is
    // unaffected; META-7 disclosure lives in the CHANGELOG entry.
    if name.eq_ignore_ascii_case("RoundingMode") || name == "Iterator" {
        format!("{name}_")
    } else {
        name.to_string()
    }
}

/// A class constant's PHP name. PHP reserves `class` as a constant name in any case (`Foo::class`
/// is the class-name fetch), so a Phorj `CLASS` would make the whole file fatal. It is renamed to
/// the lowercase `class_`, which no Phorj constant can be (constants are SCREAMING_SNAKE_CASE), so
/// the rename never collides. Transpiler-only: no leg prints a constant's name.
pub(super) fn php_const_name(name: &str) -> String {
    if name.eq_ignore_ascii_case("class") {
        "class_".to_string()
    } else {
        name.to_string()
    }
}

/// Whether a native's PHP erasure is a global function call (`strlen(...)`, `str_replace(...)`) — an
/// identifier immediately followed by `(`. Such calls need a leading `\` inside a namespace block so
/// they resolve to the global PHP builtin, not `CurrentNs\strlen`. A language construct like
/// `echo … . "\n"` (`console.println`) is not a function call and is left alone (M5-8).
pub(super) fn looks_like_global_call(s: &str) -> bool {
    let mut chars = s.char_indices();
    match chars.next() {
        Some((_, c)) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    for (_, c) in chars {
        if c == '(' {
            return true;
        }
        if !(c.is_ascii_alphanumeric() || c == '_') {
            return false;
        }
    }
    false
}

/// A native's PHP erasure made safe as an operand: parenthesized unless [`is_atomic_php`] already sees
/// one operand. A `void` native (`echo …`) is a statement, never an operand, and `(echo …)` would
/// not parse, so it is returned as is.
pub(super) fn one_operand(php: String, void: bool) -> String {
    if void || is_atomic_php(&php) {
        php
    } else {
        format!("({php})")
    }
}

/// Whether a native's PHP erasure is ONE operand already — a (namespaced) call `f(…)` whose closing
/// paren ends the text, a `$var`, or an expression wrapped whole in one pair of parens. Anything else
/// (`count($xs) === 0`, `($n) % 2 === 0`) is an operator expression, which the call site parenthesizes:
/// the transpiler treats a call as primary, so an unwrapped `!` or `==` would bind INTO it — `!xs.isEmpty()`
/// emitted `!count($xs) === 0`, i.e. `(!count($xs)) === 0`, always false. Quotes are skipped, so a
/// paren inside a string literal (`implode(')', $x)`) does not end the group.
pub(super) fn is_atomic_php(s: &str) -> bool {
    let s = s.strip_prefix('\\').unwrap_or(s);
    let head = s
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '\\' || c == '$'))
        .unwrap_or(s.len());
    if head == s.len() {
        return s.starts_with('$') && s.len() > 1;
    }
    if !s[head..].starts_with('(') {
        return false;
    }
    // The paren opened at `head` must close at the very last character.
    let (mut depth, mut quote, mut escaped) = (0usize, None::<char>, false);
    for (i, c) in s[head..].char_indices() {
        if let Some(q) = quote {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                _ if c == q => quote = None,
                _ => {}
            }
            continue;
        }
        match c {
            '\'' | '"' => quote = Some(c),
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return head + i + 1 == s.len();
                }
            }
            _ => {}
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::is_atomic_php;

    #[test]
    fn one_operand_is_atomic_and_an_operator_expression_is_not() {
        for atom in [
            "count($xs)",
            "\\strlen($s)",
            "$x",
            "(count($m) === 0)",
            "implode(')', $x)",
        ] {
            assert!(is_atomic_php(atom), "{atom}");
        }
        for op in [
            "count($xs) === 0",
            "($s) === ''",
            "($n) % 2 === 0",
            "f($a) . g($b)",
            "@unlink($p)",
        ] {
            assert!(!is_atomic_php(op), "{op}");
        }
    }
}
