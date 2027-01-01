//! PHP-lift — enums (scout forcing function, lane L1, 2026-09-07).
//!
//! Three things a PHP enum does that the lifter got wrong or refused outright, all of them on the
//! path to scout's `Rent/Core/Tenure.php` and so to the tenure-classifier depth target:
//!
//! 1. **`Tenure::PLAI` is an enum CASE, not a class constant** — and PHP spells the two identically,
//!    so telling them apart needs to know which names are enums. It used to lift as `Tenure::PLAI`,
//!    which is not phorj syntax at all: the draft "lifted" and then failed `phg check` with
//!    `E-UNKNOWN-IDENT`. A payload-less variant is CONSTRUCTED, like everything else (Invariant 12,
//!    mandatory `new`) — `new Tenure.PLAI()`, qualified by its enum so a class of the same name
//!    cannot make it ambiguous (DEC-737).
//! 2. **`self::CASE` inside an enum method** refused with *"`self` outside a class body"*, because
//!    `parse_enum` never set `current_class`. Fixed in the parser; the rule is R-7's, unchanged.
//! 3. **A PHP enum METHOD has no phorj form** — phorj enums carry no methods, by design
//!    (`MASTER-PLAN.md:2413`), and UFCS is the substitute. **DEC-509**: a method lowers to a FREE
//!    FUNCTION taking the enum as its first parameter, and UFCS resolves `$t->isExcluded()` to
//!    `t.isExcluded()` with the call site unchanged. Verified byte-identical on interpreter, VM and
//!    transpiled PHP before the ruling was taken.
//!
//! The registry is thread-local for the same reason `LIFTED_NATIVE_MODULES` is: the lifter is
//! stateless free functions and a lift runs on one thread. It is cleared at the start of every
//! `lift`, so runs never leak into each other, and the PROJECT lift seeds it with every enum in the
//! tree before any file is lifted — a `Tenure::PLAI` in one file naming an enum declared in another
//! is the common case, not the exception.

use super::*;

/// The methods an enum declares, each with whether it is static.
type Methods = std::collections::BTreeMap<String, bool>;

thread_local! {
    /// Every enum in scope for the file being lifted right now, mapped to the method names that
    /// DEC-509 lowers to free functions. The methods matter at call sites: `Tenure::fallback()` is a
    /// call to a lowered function, while `Tenure::from(…)` is the backed-enum builtin and must keep
    /// naming its enum. Only a method the enum DECLARES is lowered.
    static ENUM_NAMES: std::cell::RefCell<std::collections::BTreeMap<String, Methods>> =
        const { std::cell::RefCell::new(std::collections::BTreeMap::new()) };
    /// Enums declared ELSEWHERE in the project. The directory lift fills this once, before any file
    /// is lifted, because `Tenure::PLAI` in one file naming an enum declared in another is the
    /// common case; a single-file lift leaves it empty and sees only its own.
    static ENUM_BASELINE: std::cell::RefCell<std::collections::BTreeMap<String, Methods>> =
        const { std::cell::RefCell::new(std::collections::BTreeMap::new()) };
    /// The receiver parameter a lowered enum method's `$this` resolves to, while that body is being
    /// lifted. `None` everywhere else, so an ordinary method's `$this` is untouched.
    static ENUM_RECEIVER: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// The project lift's whole-tree seed. Replaces the baseline; pass an empty set to clear it, which
/// is what keeps a directory lift from leaking into a later single-file lift on the same thread.
pub(in crate::lift) fn set_project_enum_names(names: EnumSymbols) {
    ENUM_BASELINE.with(|e| *e.borrow_mut() = names);
}

/// Begin one file: the visible set is the project baseline plus this file's own enums. Called at the
/// top of every `lift`, so no run can inherit a previous file's private names.
pub(in crate::lift) fn begin_file(prog: &php::PhpProgram) {
    let mut names = ENUM_BASELINE.with(|e| e.borrow().clone());
    names.extend(enum_names_of(prog));
    ENUM_NAMES.with(|e| *e.borrow_mut() = names);
}

/// DEC-737 (i): a class and an enum variant of one package may not share a name, and the lifter
/// never renames one of them itself (DEC-166). A PHP case named like a class of its namespace, in this file
/// or another of the project, is refused here, naming both, instead of drafting a file that `phg check`
/// rejects at the enum.
pub(in crate::lift) fn refuse_case_named_like_a_class(
    prog: &php::PhpProgram,
) -> Result<(), String> {
    let class = |name: &str| super::project_names::is_class(&prog.namespace, name);
    for it in &prog.items {
        let php::PhpItem::Enum(e) = it else { continue };
        if let Some(c) = e.cases.iter().find(|c| class(&c.name)) {
            return Err(format!(
                "lift: enum `{}` has a case `{}` and its namespace a class `{}`; phorj refuses a \
                 class and an enum variant of one name in one package (`E-VARIANT-AMBIGUOUS`). \
                 Rename the case or the class in the PHP and re-run.",
                e.name, c.name, c.name
            ));
        }
    }
    Ok(())
}

/// The full name of an enum, in small letters (`app\tenure`), and the methods it declares: two namespaces may each
/// have an enum of one name, or an enum and a class.
pub(in crate::lift) type EnumSymbols = std::collections::BTreeMap<String, Methods>;

pub(in crate::lift) fn enum_names_of(prog: &php::PhpProgram) -> EnumSymbols {
    prog.items
        .iter()
        .filter_map(|i| match i {
            php::PhpItem::Enum(e) => Some((
                super::class_calls::full_name(&prog.namespace, &e.name).to_lowercase(),
                e.methods
                    .iter()
                    .map(|m| (m.name.clone(), m.is_static))
                    .collect(),
            )),
            _ => None,
        })
        .collect()
}

/// The full name of what the word `class` means in this file, which the parser has made one word of each path.
fn meant(class: &str) -> String {
    super::project_names::with_kin(|kin| kin.key(class))
}

pub(super) fn is_enum(name: &str) -> bool {
    ENUM_NAMES.with(|e| e.borrow().contains_key(&meant(name)))
}

/// The call `class::method(…)` when the enum DECLARES that method, so DEC-509 lowered it to a free function:
/// `Tenure::fallback()` is `fallback()`. A method of a case, called on the one it runs on, takes it first:
/// `self::label()` is `label(tenure)`. `Tenure::from("X")` is none of the two (the backed-enum builtin, which still
/// names its enum), and neither is anything on an ordinary class.
pub(super) fn call_of_lowered(
    class: &str,
    method: &str,
    mut args: Vec<Expr>,
) -> Result<Option<Expr>, String> {
    let of = meant(class);
    let declared = |e: &EnumSymbols| e.get(&of)?.get(method).copied();
    let Some(is_static) = ENUM_NAMES.with(|e| declared(&e.borrow())) else {
        return Ok(None);
    };
    if !is_static {
        let Some(on) = receiver() else {
            return Ok(None);
        };
        args.insert(0, Expr::Ident(on, SP));
    }
    super::project_names::refuse_out_of_sight(method, Some(&of))?;
    Ok(Some(Expr::Call {
        callee: Box::new(Expr::Ident(method.to_string(), SP)),
        args,
        type_args: Vec::new(),
        span: SP,
    }))
}

/// What `->name(…)` is called on. Where it is an enum's value the draft finds a function, which this file must see.
/// What `new` makes is none.
pub(super) fn lift_receiver(recv: &php::PhpExpr, name: &str) -> Result<Expr, String> {
    let of_class = match recv {
        php::PhpExpr::Var(v) => v == "this",
        php::PhpExpr::New { .. } => true,
        _ => false,
    };
    if !of_class {
        super::project_names::refuse_out_of_sight(name, None)?;
    }
    lift_expr(recv)
}

/// The name `$this` lifts to right now, if a lowered enum-method body is being lifted.
pub(super) fn receiver() -> Option<String> {
    ENUM_RECEIVER.with(|r| r.borrow().clone())
}

fn with_receiver<T>(name: &str, f: impl FnOnce() -> T) -> T {
    ENUM_RECEIVER.with(|r| *r.borrow_mut() = Some(name.to_string()));
    let out = f();
    ENUM_RECEIVER.with(|r| *r.borrow_mut() = None);
    out
}

/// `Tenure` → `tenure`. Deterministic and readable; a name is never invented beyond lowering the
/// first character; a variable of the method that has it is renamed (`keyword_locals`).
pub(super) fn receiver_name(enum_name: &str) -> String {
    let mut cs = enum_name.chars();
    match cs.next() {
        Some(c) => c.to_lowercase().collect::<String>() + cs.as_str(),
        None => String::from("it"),
    }
}

/// DEC-509 — lower every method of `e` to a free function.
///
/// An INSTANCE method gains a leading receiver parameter typed as the enum, and its `$this` becomes
/// that parameter. A STATIC method has no `$this`, so it lowers to a plain free function of the same
/// arity — PHP's `Tenure::fromLabel($s)` and phorj's `fromLabel(s)` mean the same thing.
///
/// `lifted_names` accumulates across the whole file so a second enum declaring the same method name
/// is caught: two free functions of one name in one package do not compile, and the lifter does not
/// invent a disambiguating name (DEC-166). It refuses and says which name collided.
pub(super) fn lower_methods(
    l: &mut Lifter,
    e: &php::PhpEnum,
    lifted_names: &mut HashSet<String>,
) -> Result<Vec<FunctionDecl>, String> {
    let mut out = Vec::new();
    for m in &e.methods {
        if m.body.is_none() {
            return Err(format!(
                "lift: enum `{}` method `{}` has no body (Tier-2)",
                e.name, m.name
            ));
        }
        if !lifted_names.insert(m.name.clone()) {
            return Err(format!(
                "lift: enum method `{}` lowers to a free function whose name is already taken in \
                 this file — two enums declaring `{}` would emit two functions of one name \
. Rename one in the PHP and re-run.",
                m.name, m.name
            ));
        }
        super::project_names::refuse_beside(e, m)?;
        let recv = receiver_name(&e.name);
        let mut params = Vec::new();
        if !m.is_static {
            params.push(php::PhpParam {
                ty: Some(php::PhpType::Named(e.name.clone())),
                name: recv.clone(),
                default: None,
                promotion: None,
                is_readonly: false,
            });
        }
        params.extend(m.params.iter().cloned());
        let f = php::PhpFunction {
            attrs: Vec::new(),
            name: m.name.clone(),
            params,
            ret: m.ret.clone(),
            body: m.body.clone().unwrap_or_default(),
            line: m.line,
        };
        let lifted = if m.is_static {
            l.lift_function(&f)?
        } else {
            with_receiver(&recv, || l.lift_function(&f))?
        };
        out.push(lifted);
    }
    Ok(out)
}
