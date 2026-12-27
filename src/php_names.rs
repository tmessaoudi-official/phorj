//! Single source of truth for **PHP builtin class/interface names** — the always-preloaded Zend
//! engine + SPL + json + date classes that exist in every PHP process with no `use`/extension.
//!
//! Two backends consult this same list, and they MUST agree (DEC-213, byte-identity spine):
//!   - the **checker** rejects a top-level class/enum/interface/trait whose name collides with one
//!     of these (`E-RESERVED-NAME`, DEC-202) — a user-chosen API name that would become a
//!     `Cannot redeclare class` fatal in the flat single-package emission;
//!   - the **transpiler** silently mangles an enum *variant* with a colliding name
//!     (`final class <Variant> extends <Enum>` would otherwise redeclare the builtin).
//!
//! Before DEC-213 the transpiler kept its own hand-copied ~17-name subset, so a variant named after
//! an SPL/date/json builtin (e.g. `DateTime`) passed the checker, ran fine, but its transpiled PHP
//! threw `Cannot redeclare class DateTime` — a live byte-identity break. Both paths now read THIS
//! list, so the reject set and the mangle set can never drift apart again.
//!
//! Case-insensitive (PHP class names are). The list is the always-loaded core only — extension
//! classes (mysqli, PDO, …) are intentionally excluded: they are not present without the extension,
//! and gating on them would reject legal names. Kept in sync empirically against the transpile floor
//! (php-8.5.8), PLUS the 8.6 additions that could collide with a plausible user type name
//! (`SortDirection`, `Stream*`): the 8.5 gate cannot see those, so they are listed from the 8.7-dev probe
//! of the 2026-10-01 parity review and pinned by `tests/php_86_compat.rs`.

use std::collections::HashSet;
use std::sync::OnceLock;

/// The always-preloaded PHP builtin class/interface names (lowercased), the union consulted by both
/// the DEC-202 reject and the DEC-213 variant mangle. See the module doc for the invariant.
const BUILTIN_CLASSES: &[&str] = &[
    // Always-present classes the list lacked (PHP-BUILTIN-CLASS-LIST-INCOMPLETE): Reflection, hash and
    // the 8.4-8.6 core additions. `every_always_present_class_of_the_oracle_php_is_reserved` pins the set.
    // `RoundingMode` stays out: the transpiler renames that type instead (`php_class_name`).
    "internaliterator",
    "sensitiveparametervalue",
    "nodiscard",
    "delayedtargetvalidation",
    "propertyhooktype",
    "streambucket",
    "emptyiterator",
    "hashcontext",
    "reflector",
    "reflection",
    "reflectionexception",
    "reflectionfunctionabstract",
    "reflectionfunction",
    "reflectiongenerator",
    "reflectionparameter",
    "reflectiontype",
    "reflectionnamedtype",
    "reflectionuniontype",
    "reflectionintersectiontype",
    "reflectionmethod",
    "reflectionclass",
    "reflectionobject",
    "reflectionproperty",
    "reflectionclassconstant",
    "reflectionextension",
    "reflectionzendextension",
    "reflectionreference",
    "reflectionattribute",
    "reflectionenum",
    "reflectionenumunitcase",
    "reflectionenumbackedcase",
    "reflectionfiber",
    "reflectionconstant",
    // Core
    "stdclass",
    "exception",
    "error",
    "throwable",
    "typeerror",
    "valueerror",
    "argumentcounterror",
    "arithmeticerror",
    "divisionbyzeroerror",
    "errorexception",
    "unhandledmatcherror",
    "closure",
    "generator",
    "fiber",
    "fibererror",
    "weakreference",
    // PHP 8.6 (verified present on the 8.7-dev build, absent on the 8.5 gate — so the gate cannot see a
    // collision): a user `enum SortDirection` fatals there with `Class SortDirection_Asc cannot extend enum`.
    "sortdirection",
    "streamerror",
    "streamexception",
    "streamerrorstore",
    "streamerrormode",
    "streamerrorcode",
    "streampollhandle",
    "weakmap",
    "stringable",
    "traversable",
    "iterator",
    "iteratoraggregate",
    "arrayaccess",
    "countable",
    "serializable",
    "unitenum",
    "backedenum",
    "attribute",
    "sensitiveparameter",
    "returntypewillchange",
    "allowdynamicproperties",
    "override",
    "deprecated",
    // SPL exceptions
    "runtimeexception",
    "logicexception",
    "invalidargumentexception",
    "domainexception",
    "lengthexception",
    "outofboundsexception",
    "outofrangeexception",
    "rangeexception",
    "overflowexception",
    "underflowexception",
    "unexpectedvalueexception",
    "badfunctioncallexception",
    "badmethodcallexception",
    // json
    "jsonexception",
    "jsonserializable",
    // date
    "datetime",
    "datetimeimmutable",
    "datetimeinterface",
    "datetimezone",
    "dateinterval",
    "dateperiod",
    "dateerror",
    "dateobjecterror",
    "daterangeerror",
    "dateexception",
    "dateinvalidoperationexception",
    "dateinvalidtimezoneexception",
    "datemalformedintervalstringexception",
    "datemalformedperiodstringexception",
    "datemalformedstringexception",
    // SPL containers / iterators
    "arrayiterator",
    "arrayobject",
    "splobjectstorage",
    "splfixedarray",
    "splstack",
    "splqueue",
    "spldoublylinkedlist",
    "splpriorityqueue",
    "splheap",
    "splminheap",
    "splmaxheap",
    "splfileinfo",
    "splfileobject",
    "spltempfileobject",
    "splobserver",
    "splsubject",
    "directoryiterator",
    "filesystemiterator",
    "recursivedirectoryiterator",
    "recursiveiteratoriterator",
    "iteratoriterator",
    "callbackfilteriterator",
    "recursivecallbackfilteriterator",
    "filteriterator",
    "limititerator",
    "appenditerator",
    "cachingiterator",
    "recursivecachingiterator",
    "infiniteiterator",
    "multipleiterator",
    "norewinditerator",
    "regexiterator",
    "recursiveregexiterator",
    "recursivefilteriterator",
    "recursivetreeiterator",
    "recursivearrayiterator",
    "parentiterator",
    "outeriterator",
    "recursiveiterator",
    "seekableiterator",
    "globiterator",
    "directory",
    "php_user_filter",
    "__php_incomplete_class",
    "assertionerror",
    "compileerror",
    "parseerror",
    "closedgeneratorexception",
    "requestparsebodyexception",
];

/// `true` if `name` collides with an always-preloaded PHP builtin class/interface (case-insensitive).
pub fn is_php_builtin_class_name(name: &str) -> bool {
    BUILTIN_CLASSES.contains(&name.to_ascii_lowercase().as_str())
}

/// PHP builtin FUNCTION names (DEC-420). The functions-half of the same problem the class list above
/// solves: a phorj `function count(…)` passed `phg check`, ran on both Rust backends, and transpiled to
/// `Cannot redeclare function count()` — `phg run` fine, PHP leg dead.
///
/// The data is `src/lift/lifter/php_internal_functions.txt`, ONE list the lifter reads too
/// ([`php_internal_function_names`]): `get_defined_functions()["internal"]` of the php-8.5.11 oracle
/// plus the PHP 8.6.0 build's additions (`clamp`, `chroot`, …) and `iconv` (compiled into the official
/// php images the gate runs on, absent from that build). It was a hand-curated ~160-name list
/// until PHP-BUILTIN-FN-COLLISION (2026-12-03): `getopt` and 230 other single-word internals were
/// missing, so `function getOpt()` died on the PHP leg. It includes extension functions (`bcadd`,
/// `bzopen`): a name is only ever RENAMED here, never rejected, so covering a function some PHP build
/// lacks costs a trailing `_` in the output and nothing else. `tests/differential.rs`
/// (`every_internal_function_of_the_oracle_php_is_mangled`) fails when the gating PHP grows a function
/// this list lacks. PHP function names are case-insensitive, so the list is lowercase and the lookup
/// folds case.
pub fn php_internal_function_names() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| {
        include_str!("lift/lifter/php_internal_functions.txt")
            .lines()
            .filter(|l| !l.is_empty())
            .collect()
    })
}

/// PHP's keywords: a parse error as a function or a type name, in any namespace (`php -l`, 8.5 and 8.6).
/// Most are phorj keywords too, but a capitalised `Final` or `Try` is not, and a lowercase `use` is a
/// name. The checker refuses one in `Main`, and as a type of any package (`E-RESERVED-NAME`); the
/// transpiler renames a library's function.
#[rustfmt::skip]
const KEYWORDS: &[&str] = &[
    "array", "list", "print", "echo", "unset", "isset", "empty", "eval", "exit", "die", "include",
    "include_once", "require", "require_once", "global", "goto", "clone", "and", "or", "xor",
    "yield", "match", "fn", "declare", "namespace", "use", "switch", "case", "default", "foreach",
    "elseif", "endif", "endfor", "endforeach", "endwhile", "endswitch", "enddeclare", "insteadof",
    "callable", "as", "var", "abstract", "break", "catch", "class", "const", "continue", "do",
    "else", "extends", "final", "finally", "for", "function", "if", "implements", "instanceof",
    "interface", "new", "private", "protected", "public", "return", "static", "throw", "trait",
    "try", "while",
];

/// Whether `lower` (in lower case, as PHP compares them) is a keyword of PHP.
pub fn is_php_keyword(lower: &str) -> bool {
    KEYWORDS.contains(&lower)
}

/// Words that are not internal functions of the gating PHP yet cannot be a PHP function name.
const NOT_INTERNAL_FUNCTION_NAMES: &[&str] = &[
    // Words PHP 8.6 deprecates as a FUNCTION name (`Calling a function "let" is deprecated since 8.6`,
    // namespaced too; a method of that name is fine). Renamed the same way (DEC-594, probed on 8.6.0
    // 2026-11-23); `Is`/`Let` as a TYPE name are rejected instead
    // (`checker::common::is_php_reserved_symbol_name`).
    "let", "is", "readonly",
    // Removed in PHP 8.0; kept renamed so the output does not change for programs that use the name.
    "each",
];

/// `true` if `name` collides with a PHP builtin FUNCTION or a word PHP refuses as one (case-insensitive).
///
/// The FUNCTION twin of [`is_php_builtin_class_name`], and the same DEC-213 rule applies: whatever
/// consults this must be the ONLY thing that decides, so the reject/mangle set cannot drift from the
/// emit set. Today the sole consumer is the transpiler's `php_free_fn_name`.
pub fn is_php_builtin_function_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    php_internal_function_names().contains(lower.as_str())
        || NOT_INTERNAL_FUNCTION_NAMES.contains(&lower.as_str())
        || is_php_keyword(&lower)
}

#[cfg(test)]
mod tests {
    use super::is_php_builtin_class_name;

    #[test]
    fn core_and_spl_and_date_and_json_all_match_case_insensitively() {
        for n in [
            "Exception",
            "exception",
            "DateTime",
            "RuntimeException",
            "ArrayObject",
            "JsonException",
        ] {
            assert!(is_php_builtin_class_name(n), "{n} should be a builtin");
        }
    }

    #[test]
    fn non_builtins_do_not_match() {
        for n in ["Tok", "MyClass", "Plain", "Widget", ""] {
            assert!(!is_php_builtin_class_name(n), "{n} should not be a builtin");
        }
    }
}
