//! Sound static type-checker. Two sub-phases: `collect` (hoist decls + prelude),
//! then `check` (walk bodies). Returns all type errors at once.

use std::collections::{HashMap, HashSet};

use crate::ast::Program;
use crate::diagnostic::{Diagnostic, Stage};
use crate::limits::MAX_EXPR_DEPTH;
use crate::token::Span;
use crate::types::Ty;

// Self-contained post-check AST-rewrite passes (M-Decomp W1.3): each is a pure `Program -> Program`
// expansion run before the backends (alias expansion, generic erasure, `html"…"` hole resolution).
// Re-exported so callers keep using `checker::expand_aliases` etc.
mod capture_write;
mod collapse_injected;
mod copy_limits;
mod desugar_config;
mod desugar_db;
mod desugar_db_facts;
mod desugar_di;
mod desugar_router;
mod desugar_variadics;
mod dump_shape;
pub(crate) mod enforce_injected;
mod erase_tuples;
mod function_imports;
mod heir_bounds;
mod heir_reach;
mod inline_parent_ctor;
mod intrinsic_imports;
pub(crate) mod json_codec;
mod key_carry;
mod key_witness;
mod lower_compound;
mod member_vis;
mod order_bound;
mod order_witness;
mod overloads;
mod overloads_rename;
mod private_names;
mod qualify_variants;
mod resolve_variant_imports;
mod rewrite_alias;
mod rewrite_fills;
mod rewrite_foreach;
mod rewrite_generics;
mod rewrite_html;
mod rewrite_invoke_tostring;
mod rewrite_invoke_tostring_walk;
mod rewrite_new;
mod rewrite_pipe;
mod rewrite_tuple_fields;
mod rewrite_ufcs;
mod type_size;
pub use self::{desugar_config::desugar_config, desugar_db::desugar_db, desugar_di::desugar_di};
pub use self::{desugar_router::desugar_auto_router, desugar_variadics::desugar_variadic_params};
pub use self::{erase_tuples::erase_tuples, lower_compound::lower_compound_assigns};
pub use self::{qualify_variants::qualify_variants, rewrite_alias::expand_aliases};
pub use self::{rewrite_fills::apply_default_fills, rewrite_generics::erase_generics};
pub use self::{rewrite_tuple_fields::rewrite_tuple_fields, rewrite_ufcs::rewrite_ufcs};
pub use collapse_injected::collapse_injected_type_qualifiers;
pub use dump_shape::{interface_names, thread_dump_shapes, DumpShape};
pub use enforce_injected::enforce_injected_discipline;
pub use inline_parent_ctor::{inline_parent_ctors, CTOR_LOWERING_PREFIX};
pub use intrinsic_imports::resolve_intrinsic_imports;
pub use key_witness::{thread_key_witnesses, KEY_HELPER, KEY_PREFIX};
pub(in crate::checker) use member_vis::MemberVis;
pub use order_witness::{thread_order_witnesses, ORDERED_HELPER, WITNESS_PREFIX};
pub use overloads_rename::rename_overload_defs;
use private_names::MemberKind;
pub use private_names::{apply_member_uses, split_private_names, MemberUses};
pub use resolve_variant_imports::resolve_variant_imports;
pub use rewrite_foreach::{lower_foreach_iter, materialize_for_binds, materialize_tuple_binds};
pub use rewrite_html::{resolve_html, resolve_html_expr};
pub use rewrite_invoke_tostring::resolve_invoke_tostring;
pub use rewrite_new::{inject_optional_field_defaults, unwrap_new};
pub use rewrite_pipe::{lower_pipes, materialize_inferred_types};

// impl-cluster cohesion split (M-Decomp W2): one `impl Checker` block per cluster
// file; all share the private struct via `use super::*`.
mod assign;
mod assign_field;
mod calls;
mod casing;
mod collect;
pub(crate) mod common;
mod common_flow;
mod expr;
mod generic_narrow;
mod matches;
mod matches_cover;
mod program;
mod reflect;
mod resolutions;
mod resolve;
mod set_element;
mod stmt;
mod throws;
pub use resolutions::{
    check_resolutions, check_resolutions_mode, expr_key, ExprKey, HeldEmpty, Reified, VoidCallback,
};

// Stateless helpers live in `common`; this glob re-exposes them to `mod.rs`'s own bodies AND
// (transitively, via each cluster's `use super::*`) to every sibling cluster file.
pub(crate) use common::is_php_reserved_symbol_name;
use common::*;
use common_flow::*;

#[derive(Clone)]
struct FnSig {
    params: Vec<Ty>,
    /// Per-parameter default value (M4 default parameters): `Some(literal)` for a defaulted (trailing)
    /// parameter, `None` for a required one. Parallel to `params`. The count of leading `None`s is the
    /// call's *required* arity; an under-filled call records a fill of the trailing defaults, applied
    /// by `fill_defaults` before any backend. Empty-of-defaults (all `None`) is the common case.
    defaults: Vec<Option<crate::ast::Expr>>,
    ret: Ty,
    /// Generic type parameters this function declares (`["T"]` for `function id<T>(T x) -> T`).
    /// Empty for a non-generic function. When non-empty, `params`/`ret` hold `Ty::Param`s that a
    /// call site unifies away (M-RT S7). Free functions AND class methods may be generic (M-RT
    /// generics-all); interface method signatures stay non-generic (empty `type_params`).
    type_params: Vec<String>,
    /// Per-type-param bounds (DEC-211): `(param, Interface)` pairs. At a generic call site, after the
    /// arguments bind each `T` (θ), the concrete binding must implement its bound (`E-BOUND-NOT-SATISFIED`)
    /// — the soundness guarantee that makes the def-site's bounded-`T` member resolution safe post-erasure.
    /// Empty for non-generic/unbounded functions and interface methods.
    type_param_bounds: Vec<(String, String)>,
    /// Checked exception types this function declares (`throws A | B` ⇒ `[A, B]`), resolved at
    /// collection time. Empty for the common no-throws case. A call site must *discharge* each
    /// member — catch it in an enclosing `try`, or propagate it with `?` and a matching enclosing
    /// `throws` (M-faults 2b). Free functions and class methods carry their declared set; interface
    /// method signatures keep it empty (dynamic-dispatch throws enforcement is a documented deferral).
    throws: Vec<Ty>,
    /// Whether this declaration is `static` (Statics-B). Only meaningful for methods; always `false`
    /// for free functions and natives. Every overload of one method name must agree on this
    /// (`E-OVERLOAD-STATIC-MIX`) so a static-call site resolves the same set on all backends.
    is_static: bool,
    /// DEC-298: the LAST parameter is variadic (`int ...nums`). Its `params` entry already holds the
    /// EFFECTIVE type `List<T>` (via `effective_param_ty`). At a call, `check_args_defaulted` collects
    /// the trailing args into one `[..]` list literal and records a REPLACE fill — so every backend
    /// sees a plain `f([a,b,c])` call with a `List<T>` param (byte-identity safe). Free functions only
    /// in v1 (like defaults); methods/lambdas with `...` are rejected (`E-VARIADIC-UNSUPPORTED`).
    variadic: bool,
    /// DEC-297: the parameter NAMES, parallel to `params` — needed to resolve a named call argument
    /// (`f(x: 1)`) to its positional slot. `FnSig` otherwise stores only types; `normalize_named_args`
    /// reads this to reorder named args into positional order (filling omitted defaults) before the
    /// positional arity/type check. Empty is treated as "no names available" (named args rejected).
    param_names: Vec<String>,
    /// DEC-417: `Some(..)` when the declaration carries `#[Deprecated]`. Compile-time only — the
    /// checker warns `W-DEPRECATED` at every USE site and the LSP tags declaration + usages; no
    /// backend ever sees it. `None` is the overwhelmingly common case.
    deprecated: Option<DeprecationNote>,
    /// DEC-527: a `private` free function's declaring-file span window, half-open `[lo, hi)`, copied
    /// from `FunctionDecl::private_window`. UFCS resolution rejects a call starting outside it
    /// (`E-VIS-PRIVATE`). `None` for methods, natives and every non-private function.
    private_window: Option<(usize, usize)>,
    /// The declaration a call to this signature runs: the class or trait that holds it (empty for a
    /// free function) and where it starts. `None` for natives, interface methods and foreign PHP.
    decl: Option<DeclAt>,
}

/// The class or trait that holds a declaration, and where the declaration starts.
type DeclAt = (String, usize);

/// One lexical binding: a parameter or a local. Its declaration SPAN lets DEC-339's `E-SHADOW-LOCAL`
/// point a secondary note at the binding being collided with, which makes the diagnostic actionable.
#[derive(Clone)]
struct Binding {
    ty: Ty,
    /// `mutable` — immutable by default (M-mut.1); only a `mutable` binding may be an assign target.
    mutable: bool,
    span: Span,
    /// For a flow-narrowing SHADOW only: the variable's DECLARED type, checked on assignment (DEC-537). A
    /// guard narrowing replaces the authored binding in the same scope map, so nothing below is left.
    declared: Option<Ty>,
    /// DEC-357: the `scopes` index where the VARIABLE was declared; a narrowing shadow keeps its variable's.
    home: usize,
}

/// DEC-417 — a harvested `#[Deprecated(message: "…")]`. Its own type (rather than a bare
/// `Option<Option<String>>`) so "deprecated without a message" stays distinguishable from "not
/// deprecated" at every read site.
#[derive(Clone)]
struct DeprecationNote {
    /// The author's `message:` literal; `None` ⇒ the bare-`#[Deprecated]` shape (warning names only it).
    message: Option<String>,
}

struct EnumInfo {
    /// variant name -> field types (in declaration order)
    variants: HashMap<String, Vec<Ty>>,
    /// Generic type parameters this enum declares (`["T"]` for `enum Option<T>`). Empty for a
    /// non-generic enum. When non-empty, `variants`' field types may contain `Ty::Param` occurrences:
    /// construction unifies a variant's fields against the call arguments to bind them, and a `match`
    /// substitutes them with the scrutinee's type arguments (M-RT generic enums).
    type_params: Vec<String>,
    /// True for a compiler-injected enum (`Json`/`RoundingMode`); its variants must be constructed and
    /// matched *qualified* (`Json.Object(…)`), bare use is `E-INJECTED-VARIANT-BARE` (B). Mirrors
    /// [`crate::ast::EnumDecl::injected`], carried through `collect_enum`.
    injected: bool,
    /// DEC-302 backed enum (PHP 8.1): `Some(Ty::Int | Ty::String)` when the enum declares a scalar
    /// backing type (`enum Suit: string { … }`), `None` for a plain enum. Read to type `s.value`
    /// (→ this Ty), `Enum.from(x)` (arg = this Ty → the enum), and `Enum.tryFrom(x)` (→ enum?);
    /// its presence also gates `.value`/`from`/`tryFrom` (`E-ENUM-NOT-BACKED` on a plain enum).
    backing: Option<Ty>,
}

#[derive(Clone)]
struct ClassInfo {
    fields: HashMap<String, Ty>,
    /// DEC-257 generic interfaces: interface name → the type arguments this class implements it
    /// with (`class Ints implements Producer<int>` ⇒ `{"Producer": [int]}`). Arguments may mention
    /// the class's OWN type parameters as `Ty::Param` (`Boxed<T> implements Producer<T>`) — the
    /// use site substitutes the instance's arguments through them. Absent/empty for non-generic
    /// interfaces. Feeds interface-typed assignability and the foreach element lookup.
    iface_args: HashMap<String, Vec<Ty>>,
    /// DEC-241 asymmetric visibility: instance-field name → its SET visibility + declaring owner
    /// (`private(set)` ⇒ `Private`, `protected(set)` ⇒ `Protected`). Absent = assignable wherever
    /// the field is visible. Only `mutable` fields may carry one (an immutable field has no set
    /// path to gate — `E-SET-VIS-IMMUTABLE`); enforced at every assignment/`with` site.
    set_vis: HashMap<String, (MemberVis, String)>,
    /// DEC-241: as [`Self::set_vis`], for `static` fields (their own namespace).
    static_set_vis: HashMap<String, (MemberVis, String)>,
    /// Names of the `mutable` fields (M-mut.6) — explicit `mutable Type f;` decls and promoted ctor
    /// params carrying `mutable`. Only these may be the target of `o.f = e` (`E-ASSIGN-IMMUTABLE`);
    /// every other field is immutable by default. A subset of `fields`' keys.
    mutable_fields: std::collections::HashSet<String>,
    /// `static` field name → type (M-mut.7). Class-level, accessed as `ClassName.field` — disjoint
    /// from `fields` (statics are never instance members). Each has a literal-const initializer.
    statics: HashMap<String, Ty>,
    /// `const NAME` → its [`ConstEntry`] (Feature A). Class-level, compile-time, immutable, accessed
    /// only `ClassName.NAME` — disjoint from `fields`/`statics`. Inherited consts are merged into a
    /// subclass (own/nearer wins), so `Sub.MAX` resolves an inherited `MAX`. Visibility is enforced at
    /// the access site.
    consts: HashMap<String, ConstEntry>,
    /// The subset of `statics` declared `static mutable` — only these may be the target of
    /// `ClassName.field = e` (`E-ASSIGN-IMMUTABLE`).
    static_mut: std::collections::HashSet<String>,
    /// Method overload sets (M-RT overloading): a name maps to one *or more* signatures (dynamic
    /// multiple dispatch). Length 1 in the common case; >1 when methods share a name with distinct
    /// parameter signatures (all sharing a return type — `E-OVERLOAD-RETURN`).
    methods: HashMap<String, Vec<FnSig>>,
    /// Property hooks (M-mut.7b) — virtual members keyed by name. Disjoint from `fields`/`statics`
    /// (a hook has no storage). The flags record whether the hook is readable (`has_get`) and/or
    /// writable (`has_set`): reading a `!has_get` hook is `E-HOOK-NO-GET`, writing a `!has_set` one
    /// is `E-HOOK-NO-SET`. A member read/write resolves a hook here before the instance-field path.
    hooks: HashMap<String, HookInfo>,
    /// constructor parameter types, for `ClassName(args)` calls. For a class with no own constructor
    /// under single inheritance (M-RT S6c.2a), this is the *inherited* parent constructor's signature.
    ctor: Vec<Ty>,
    /// DEC-236 — the constructor's default literals, parallel to [`Self::ctor`] (`None` = required).
    /// Validated (literal-only, trailing-only, type-assignable) at collection; consumed by the
    /// construction check via the M4 fill (every backend sees a full-arity `new`). Inherited
    /// alongside `ctor`.
    ctor_defaults: Vec<Option<crate::ast::Expr>>,
    /// DEC-297: the constructor's parameter NAMES, parallel to [`Self::ctor`] — for resolving a named
    /// construction argument (`new Cookie(name: "sid")`) to its positional slot. Inherited alongside
    /// `ctor`. Empty when unknown (named construction then rejected).
    ctor_param_names: Vec<String>,
    /// DEC-221: the constructor's declared checked-exception set (resolved + flattened), read at the
    /// construction site (`new X(args)` routes each through `route_call_throw`, so the caller must
    /// `try`/`catch` or `?`-propagate) and to seed `cur_throws` while checking the ctor body. Inherited
    /// alongside [`Self::ctor`] for a class with no own constructor. Empty for a non-throwing ctor.
    ctor_throws: Vec<Ty>,
    /// Whether the class declares its **own** constructor (vs. inheriting one). Distinguishes a class
    /// with a zero-arg ctor from one with no ctor at all (both leave `ctor` empty) — `merge_inherited_pass`
    /// inherits a single parent's `ctor` only into a class that has none of its own (M-RT S6c.2a).
    has_ctor: bool,
    /// DEC-194 2b: this class carries the `#[Attribute]` marker → it is a user-defined attribute type,
    /// so `#[ClassName(...)]` is a legal attribute use (validated against `ctor`). Set in `collect_class`.
    is_user_attribute: bool,
    /// Constructor member visibility (Soundness Batch A) — `public` (default) unless the `constructor`
    /// keyword carries `private`/`protected`. Enforced at the construction site (`new C(...)`) so a
    /// private/protected ctor blocks external construction (the factory/singleton pattern), the 7th
    /// member-visibility access site. Inherited alongside `ctor` for a class with no own constructor.
    ctor_vis: MemberVis,
    /// The class that *declares* the constructor (Batch A) — itself for an own ctor, the parent for an
    /// inherited one. The owner for the `protected`-scope subtype check and the `E-CTOR-VISIBILITY`
    /// message, mirroring [`ConstEntry`]'s `owner`.
    ctor_owner: String,
    /// Generic type parameters this class declares (`["T"]` for `class Box<T>`). Empty for a
    /// non-generic class. When non-empty, `fields`/`ctor`/`methods` may contain `Ty::Param`
    /// occurrences: construction unifies the ctor against the arguments to bind them, and member
    /// access substitutes them with the instance's type arguments (M-RT generics-all).
    type_params: Vec<String>,
    /// `abstract class` (M-RT S6b) — not instantiable (`E-ABSTRACT-INSTANTIATE`); may carry abstract
    /// (bodyless) methods a concrete subclass must implement.
    is_abstract: bool,
    /// Member visibility for instance fields (incl. promoted ctor params): field name → (vis, owner).
    /// The owner is the *declaring* class, preserved through inheritance so a `private`/`protected`
    /// access is checked against the real owner (mirrors [`ConstEntry`]). Enforced at the
    /// instance-field read/write sites (Wave 1.1) so `interp ≡ VM ≡ transpiled PHP` — which enforces
    /// visibility natively — all reject an out-of-scope access instead of diverging at runtime.
    field_vis: HashMap<String, (MemberVis, String)>,
    /// Static-field visibility + declaring owner, parallel to [`Self::statics`] (like [`Self::field_vis`]
    /// for instance fields). W0-2: a `private`/`protected` static read/write from outside its scope is
    /// rejected here, closing the interp ≡ VM ≡ PHP hole (PHP emits a real `private static` property).
    static_vis: HashMap<String, (MemberVis, String)>,
    /// Method visibility: name → (vis, owner); per-NAME. Enforced at the method-call site.
    method_vis: HashMap<String, (MemberVis, String)>,
    /// **Per-OVERLOAD** visibility, index-aligned with [`Self::methods`] (DEC-379). `method_vis` above
    /// collapses a set to its first overload — the E-IFACE-VIS BYPASS; see `collect::conformance`.
    method_overload_vis: HashMap<String, Vec<MemberVis>>,
    /// Names of the `static` methods (Batch-1 D / slice B0). Callable via the class name
    /// (`ClassName.method(args)`) with no receiver; a *non*-static method called that way is
    /// `E-STATIC-CALL`. Inherited alongside `methods`; a subset of its keys.
    static_methods: std::collections::HashSet<String>,
    /// DEC-331 D9a: instance methods carrying `#[Invoke]` (decl order, deduped) — a non-empty set makes
    /// the class callable via `x(args)`. Inherited with the methods (subclass/trait keep the role).
    invoke_methods: Vec<String>,
    /// DEC-331 D9b: the single `#[ToString]` method (at most one, `E-TOSTRING-DUPLICATE`) — the class's
    /// stringification in string context. Inherited with the method; `None` ⇒ `E-NO-TOSTRING`.
    to_string_method: Option<String>,
}

/// A property hook's declared type and which accessors it provides (M-mut.7b).
#[derive(Clone)]
struct HookInfo {
    ty: Ty,
    has_get: bool,
    has_set: bool,
}

/// A class constant (Feature A): its declared type, member visibility, and the class that *declares*
/// it (preserved through inheritance so a `private`/`protected` access is checked against the real
/// owner, not the accessing subclass).
#[derive(Clone)]
struct ConstEntry {
    ty: Ty,
    vis: MemberVis,
    owner: String,
}

/// An interface's own method signatures plus its declared parent interfaces (`extends`). The
/// flattened method set (own + every parent's) is computed on demand, cycle-guarded (M-RT S2).
struct InterfaceInfo {
    methods: HashMap<String, FnSig>,
    extends: Vec<String>,
    /// Generic type parameters (`interface Iterator<T>`, DEC-257) — declaration order. Method
    /// signatures mention them as `Ty::Param`; a class's `implements Iterator<int>` substitutes
    /// them positionally for conformance. Empty for the common non-generic interface.
    type_params: Vec<String>,
}

pub struct Checker {
    /// Free-function overload sets (M-RT overloading): a name maps to one *or more* signatures.
    funcs: HashMap<String, Vec<FnSig>>,
    main_fns: std::collections::HashSet<String>, // user `Main` functions, hidden from libraries (`visible_fn`)
    enums: HashMap<String, EnumInfo>,
    classes: HashMap<String, ClassInfo>,
    interfaces: HashMap<String, InterfaceInfo>,
    /// `sealed` class/interface names (W5-3). A `match` over a scrutinee of a sealed type is
    /// exhaustiveness-checked over its whole-program permitted subtypes (every concrete class that is
    /// a subtype), so no `_` is needed. Compile-time-only — never reaches a backend.
    sealed_types: std::collections::BTreeSet<String>,
    /// Trait names (M-RT S8). A trait's members are collected into [`Self::classes`] under its name
    /// (so member lookup while checking the trait body and merging into a using class reuse the class
    /// machinery), but a trait is **not a type**: this set lets `resolve_type`/`instanceof`/construction
    /// reject a trait name where a type is expected.
    traits: std::collections::HashSet<String>,
    /// Trait name → the classes that `use` it (row 4b, TRAIT-BARE-NAME): a trait body runs with `this`
    /// = a using class, so a bare name one of them stores as a field is a field read there.
    trait_users: HashMap<String, Vec<String>>,
    /// Whether the program holds internal private names, and the uses that mean one.
    private_names: bool,
    private_uses: HashMap<(usize, String), String>,
    /// The uses in a trait's own body whose object has the class using the trait for its type
    /// (`this.x`, or `me.x` after `var me = this;`): each copy of the trait holds its own.
    trait_uses: HashSet<(usize, String)>,
    /// The overloads the calls chose: signatures a subclass may answer, and who answers them.
    used_keys: calls::UsedKeys,
    answers: calls::Answers,
    /// Type names registered by the name-binding **pre-pass** (`prebind_types`) before any member type
    /// is resolved, so a type reference is **order-independent** — a forward reference (a later type in
    /// the same file) and a cross-file reference (a sibling file merged earlier, after the loader's
    /// alphabetical sort) both resolve. Without this, `collect_class` only pre-bound its *own* name, so
    /// `class Order { … List<OrderLine> … }` failed when `OrderLine` was declared/merged later. The set
    /// also carries duplicate detection (a name seen twice in the pre-pass is the "already defined"
    /// error), so a per-item collector treats a prebound name as "fill my placeholder", not a duplicate.
    prebound: std::collections::HashSet<String>,
    /// DEC-737: variant names refused at their declarations (`collect/class_variant.rs`).
    class_variant_clashes: std::collections::HashSet<String>,
    /// Transitively-flattened interface set each class implements (the `instanceof`/subtyping table),
    /// computed once via [`crate::ast::class_implements`] and shared verbatim with the backends so
    /// the runtime test can never diverge from the static one (M-RT S2).
    class_implements: std::collections::BTreeMap<String, Vec<String>>,
    /// Transitively-flattened ancestor-class set for every class (M-RT S6), computed once via
    /// [`crate::ast::class_supertypes`]. Drives nominal subtyping (`Dog <: Animal`) alongside
    /// `class_implements`; a class appearing in its own set marks an `extends` cycle (`E-MI-CYCLE`).
    class_supertypes: std::collections::BTreeMap<String, Vec<String>>,
    /// lexical block scopes; last is innermost. Each binding carries its type and whether it is
    /// `mutable` (reassignable) — immutable by default (M-mut.1); only a `mutable` binding may be
    /// the target of `Stmt::Assign`.
    scopes: Vec<HashMap<String, Binding>>,
    /// DEC-339 — the index in `scopes` where the CURRENT function's own scopes begin: the shadowing rule
    /// looks no further (*"a lambda starts a new function"*, UNIFIED-SPEC shadowing cases 19-21).
    fn_scope_floor: usize,
    /// DEC-357 — `Some(floor)` inside a lambda body: a binding below it is a by-value capture.
    lambda_floor: Option<usize>,
    /// The enclosing locals the lambda being checked reads. A capture shares the lambda's PHP scope,
    /// so nothing in the body may declare its name again (`E-SHADOW-LOCAL`).
    captured: HashSet<String>,
    errors: Vec<Diagnostic>,
    /// Non-fatal lints (e.g. `W-FORCE-UNWRAP`). Surfaced to stderr by the CLI but never fail the
    /// build — the first member of Phorj's warning channel (M3 S2.5).
    warnings: Vec<Diagnostic>,
    /// return type of the function/method currently being checked
    cur_ret: Ty,
    /// Checked-exception set the function/method currently being checked is declared to `throws`
    /// (M-faults 2b). A `throw e` or a `?`-propagated throwing call discharges against this set;
    /// saved/restored exactly like [`Self::cur_ret`] at every body-checking site. Empty inside a
    /// constructor, property hook, or lambda (none may declare `throws`).
    cur_throws: Vec<Ty>,
    /// Whether the function currently being checked is the program entry `main` (M-faults 2b).
    /// `main` may not declare `throws`, and an undischarged throw reaching it is `E-UNCAUGHT-THROW`
    /// (rather than the generic `E-THROW-UNDECLARED`).
    cur_is_main: bool,
    /// Stack of the active enclosing `try` blocks' catch-type sets — innermost last — while checking
    /// a `try` *body* (popped before its own catch/finally are checked, since a throw there is not
    /// caught by the same `try`). A thrown type is *caught* iff it is `<:` some type in any frame.
    /// Cleared around a lambda body (a closure passed to a native does not see the lexical `try`).
    try_catch_stack: Vec<Vec<Ty>>,
    /// One-shot flag set by a throws-mode `?` so the immediately-wrapped throwing call skips its own
    /// call-site discharge check (the `?` propagates instead). Consumed (taken) by the call.
    skip_throws_discharge: bool,
    /// Throws collected from the `?`-operand's OUTERMOST call while `skip_throws_discharge` was
    /// honored (free fns AND methods — the method half closed the documented `free_call_throws`
    /// deferral). Read + validated by [`Checker::try_throws_propagate`]; empty ⇒ the call throws
    /// nothing (Result-mode / position-error fallback, no re-check).
    propagate_sink: Vec<Ty>,
    /// One-shot flag (Feature C) set by `check_new` so the immediately-wrapped construction call
    /// recognizes it was `new`-prefixed and skips `E-NEW-REQUIRED`. Taken (cleared) at the top of
    /// `check_named_call` — before its arguments are checked — so a bare construction *argument* still
    /// requires its own `new`.
    under_new: bool,
    /// GENERIC-WILDCARD-ALIAS: the declared type of the position a construction is written in,
    /// keyed by its span (`calls/uninferred.rs`).
    ctor_expected: Option<(usize, Ty)>,
    /// Set while type-checking a **field/static initializer** (Phase 1 closures slice). A lambda
    /// default there may not capture `this` (`E-LAMBDA-THIS`): the instance is only partially built
    /// when an initializer runs, so capturing the receiver is the F8 footgun. Outside this context a
    /// method-body lambda *may* capture `this`.
    in_field_init: bool,
    /// Set while type-checking a **static** field initializer (Batch A). The init runs in the class's
    /// own scope (so it may call a `private`/`protected` constructor — the singleton pattern, and
    /// `cur_class` is set to the owner for that visibility check), but there is no instance, so `this`
    /// is forbidden even though `cur_class` is `Some`. Distinct from `in_field_init` (an *instance*
    /// field initializer, where `this` IS in scope).
    in_static_init: bool,
    /// TEST MODE (M-Test): when true, `test "name" { … }` items are allowed and their bodies checked;
    /// when false (run/transpile/build) a `test` item is `E-TEST-OUTSIDE-TESTS`, so production code
    /// cannot smuggle test blocks. Default `false`; set by `check_resolutions_mode` — always under `phg
    /// test`, and (DEC-486) under check/`--json`/LSP when the document declares a `test` item.
    test_mode: bool,
    /// Set while checking a **static method** body (Batch E, finding #5). A static method has no
    /// instance, so `this` and bare instance-field references are rejected (`E-STATIC-THIS`) even
    /// though `cur_class` stays set — static-member access (`Class.field`) and constructing the class
    /// (a static factory, whose ctor visibility is checked against `cur_class`) remain valid.
    in_static_method: bool,
    /// Set while checking a **constructor** body (B1b). `parent.constructor(…)` forwarding is valid
    /// only inside a constructor body (`E-PARENT-CTOR-OUTSIDE` otherwise).
    in_constructor: bool,
    /// DEC-524: the own immutable, uninitialized, unpromoted fields the constructor body being
    /// checked may assign (`program/ctor_once.rs`). Empty everywhere else — a lambda clears it.
    ctor_once_fields: std::collections::BTreeSet<String>,
    /// Set true by [`check_stmt`] just before checking a bare `Stmt::Expr`/`Stmt::Discard` whose
    /// expression is exactly a `parent.constructor(…)` call, then consumed (taken) by
    /// [`check_parent_ctor_call`] (B1b). Guarantees `parent.constructor(…)` is statement-only
    /// (`E-PARENT-CTOR-STMT` otherwise) so the front-end inline pass catches every occurrence and the
    /// backends never see a `ParentCall{method:"constructor"}`.
    parent_ctor_ok: bool,
    /// class currently being checked (for `this` and bare field refs)
    cur_class: Option<String>,
    /// Q-B DV-3: the PACKAGE of the code currently being checked, derived from the mangled name of the
    /// enclosing class (methods) or free function — the mangled form is `Pkg\Sub\Name` (Main → bare),
    /// so the package is the prefix before the last `\`. Empty string = the `Main`/loose package. Used
    /// only to gate `internal` MEMBER access (package-subtree) via [`Self::pkg_subtree_contains`].
    cur_package: String,
    /// live `check_expr` recursion depth, bounded by [`MAX_EXPR_DEPTH`]
    depth: usize,
    /// number of enclosing loops being checked (M-mut.3). `break`/`continue` are valid only when
    /// this is `> 0` (`E-BREAK-OUTSIDE-LOOP`/`E-CONTINUE-OUTSIDE-LOOP`).
    loop_depth: u32,
    /// `Some(loop_depth at entry)` while a `finally` block is being checked (DEC-595/596,
    /// `E-FINALLY-EXIT`; `stmt/jumps.rs`). Saved and cleared at a lambda boundary.
    finally_loop_base: Option<u32>,
    /// `type Name = Type;` aliases, stored as raw AST types and expanded in `resolve_type`.
    aliases: HashMap<String, crate::ast::Type>,
    /// alias names currently being expanded — detects `type A = B; type B = A;` cycles.
    alias_stack: Vec<String>,
    /// The aliases whose type was refused (one too large among them, `type_size.rs`): reported once,
    /// never expanded again.
    refused_aliases: HashSet<String>,
    /// What each alias stands for, kept while one use is expanded: an alias of aliases names each of
    /// them many times over.
    expanded_aliases: HashMap<String, Ty>,
    /// The aliases whose expansion reported an error, with what they stand for: a second use would
    /// report every error of the chain again.
    reported_aliases: HashMap<String, Ty>,
    /// Alias names already reported as part of a cycle (W0-4). Dedupes the collect-time graph walk
    /// against the resolve-time use-site detection so one cycle yields exactly one `E-ALIAS-CYCLE`.
    alias_cycle_reported: std::collections::HashSet<String>,
    /// Active import map (leaf qualifier → full dotted module path; see [`crate::native::import_map`]).
    /// Drives namespaced native-call resolution (`console.println`) and the shadowing guard that
    /// keeps an imported qualifier disjoint from every value binding (M3 Wave 1).
    imports: HashMap<String, String>,
    /// DEC-197: bare call-site name → (native module, real leaf) for member-imported module
    /// FUNCTIONS (`import Core.Output.printLine [as p];` ⇒ `p`/`printLine` → (`Core.Output`,
    /// `printLine`)). Built in `collect` from [`function_imports::function_import_bindings`];
    /// consumed by `check_named_call` to resolve a bare call to its native (after user functions —
    /// `local > user fn > imported native`) and record the qualified rewrite `rewrite_ufcs` applies.
    /// Empty unless the program member-imports a stdlib function.
    fn_imports: HashMap<String, (String, String)>,
    /// Span-keyed node substitutions applied by [`resolve_html`] after a successful check, so the
    /// backend-facing AST is free of front-end-only nodes. Keyed by `Span.start` (byte offset —
    /// unique per source occurrence in a single file). Two producers share it:
    /// (1) type-directed `html"…"` desugarings — each entry is the `html.concat([…])` replacement
    ///     for an [`crate::ast::Expr::Html`] literal (core.html Wave 3);
    /// (2) throws-mode `?` erasure — a throwing call's `?` is a checker-only propagation marker, so
    ///     its [`crate::ast::Expr::Propagate`] node is replaced by its inner call expression (the
    ///     call's own throw already unwinds; M-faults 2b). Result-mode `?` is *not* recorded here —
    ///     it carries real lowering and is left for the backends.
    html_resolutions: HashMap<usize, crate::ast::Expr>,
    /// Span-keyed `Call`-node substitutions applied by [`rewrite_ufcs`] after a successful check
    /// (Slice 6, UFCS). When a member call `x.f(args)` does not resolve to a method but `f` resolves
    /// as a free function or imported native, the checker records the desugared free/native call here,
    /// keyed by the *enclosing `Call`* node's `Span.start` (each call site's `(` token is at a unique
    /// byte offset, so chained UFCS — `xs.filter(p).map(g)` — never collides). The backends never see
    /// the original `Member`-call: it is rewritten to an ordinary call they already handle, so UFCS
    /// adds no new `Op`/`Value` and is byte-identical by construction (the "erase front-end sugar
    /// before any backend" discipline shared with `type` aliases / generics / `html"…"`).
    ufcs_resolutions: HashMap<usize, crate::ast::Expr>,
    /// Span-keyed `Call`-node substitutions for `Reflection.typeName(x)` (Core.Reflection, the precise
    /// static-type pass). Built by [`reflect::check_reflect_type_name`] from `x`'s static type — a
    /// value type → a string-literal `Expr`, an object → a `Reflection.className(x)` call, an optional →
    /// a single-eval `match` null-branch, an erased generic → `Reflection.kind(x)`. Merged into the
    /// combined call-rewrite map alongside [`ufcs_resolutions`] (keys are disjoint — a `typeName`
    /// call site is a native member call, never a UFCS site) and applied by [`rewrite_ufcs`], so the
    /// backends see only ordinary calls/literals — the same "erase front-end sugar before any backend"
    /// discipline. No new `Op`/`Value`; byte-identical by construction.
    reflect_resolutions: HashMap<usize, crate::ast::Expr>,
    /// DEC-760: the types `Json.decode` / `Json.encode` calls convert, and the classes they reach.
    json_codecs: json_codec::JsonCodecs,
    /// Span-keyed **default-argument fills** (M4 default parameters): a call that omits trailing
    /// defaulted parameters maps its `Call` node's `Span.start` to the **full replacement `Call`**
    /// (provided args + appended default literals). Merged into the call-rewrite map and applied by
    /// [`rewrite_ufcs`] like a UFCS/reflect substitution — so the interpreter/VM/transpiler only ever
    /// see full-arity calls (the "expand before backends" discipline; byte-identical by construction
    /// since the default literal is the same everywhere). No new pass, no new walker.
    default_fills: HashMap<usize, crate::ast::Expr>,
    /// DEC-257: `for … in` loops whose iterable is an `Iterator<T>` implementor (or an
    /// `Iterator<T>`-typed value), keyed by the `Stmt::For` node's `Span.start`. The pipeline's
    /// `lower_foreach_iter` stmt-rewrite lowers each into a `hasNext()/next()` while-pull BLOCK
    /// before any backend runs (invariant 5 discipline — backends never see foreach-over-Iterator).
    /// The generated pulls are BARE calls: `?` is a checker-only marker (the runtime unwind is a
    /// plain throw either way), and `check_for` already discharged the concrete methods' throws.
    for_iter_lowerings: std::collections::HashSet<usize>,
    /// DEC-280 / Invariant 7 (CTy-operand): resolved types for INFERRED foreach bindings, keyed by
    /// the `Stmt::For` span start — `(key_or_elem, value)`, each `Some` only when the source wrote
    /// no annotation. `materialize_for_binds` writes them into the AST post-check so the VM
    /// compiler's `resolve_cty` (and the transpiler's kind analysis) see the concrete types the
    /// checker proved — an inferred `v` stays a first-class arithmetic operand.
    for_bind_resolutions: HashMap<usize, (Option<Ty>, Option<Ty>)>,
    /// DEC-288 / Invariant 7 (CTy-operand): resolved per-position types for a tuple destructuring,
    /// keyed by the `DestructurePat::Tuple` span start. A DEDICATED, user-only map (destructure pat
    /// spans never collide with a prelude's 0-based spans — unlike `reified_operands`, which is
    /// prelude+user and would clobber, the [[span-collision-prelude-user]] hazard). `materialize_tuple_binds`
    /// writes each inferred binder's type into the AST so the VM compiler gives the local its concrete
    /// `CTy` (an inferred `var (id, …)` binder stays a first-class arithmetic operand).
    tuple_bind_resolutions: HashMap<usize, Vec<Ty>>,
    /// Span-keyed substitutions for a primitive `as`-cast that is a value CONVERSION (M4 as-matrix),
    /// keyed by the `Cast` node's `Span.start` (the `as` token offset — distinct from any wrapped
    /// call's span). The replacement is a leaf-qualified native call (`Convert.toFloat(v)` etc.) the
    /// backends resolve via `index_of_by_leaf` without an import, exactly like a UFCS rewrite. Merged
    /// into the combined call-rewrite map applied by [`rewrite_ufcs`]. Identity casts (`T as T`) are
    /// NOT recorded (they stay `Expr::Cast`, handled trivially by each backend); only conversions are
    /// rewritten. No new `Op`/`Value` — byte-identical by construction.
    cast_resolutions: HashMap<usize, crate::ast::Expr>,
    /// Set by [`check_named_call`]/[`check_native_call`] when a call legally omits trailing defaulted
    /// arguments: the list of default expressions to append. [`check_call`] consumes it (it holds the
    /// original callee + args + span) to build the replacement `Call` recorded in `default_fills`.
    pending_fill: Option<Vec<crate::ast::Expr>>,
    /// DEC-298: set by `check_args_defaulted` when a call resolves to a VARIADIC free function — holds
    /// the FIXED param count. `record_pending_fill` (post-resolution, so overload-safe) consumes it to
    /// build a REPLACE fill: `args[..fixed]` + one `[args[fixed..]]` list literal, so every backend
    /// sees a plain `f([a,b,c])` call with a `List<T>` param. Distinct from `pending_fill` (which
    /// APPENDS defaults) — variadic REPLACES the trailing args.
    pending_variadic: Option<usize>,
    /// What the calls copied of the defaults they leave out ([`Self::filled`]).
    default_copies: usize,
    /// DEC-297: set by a call checker (`set_pending_named`) after `normalize_named_args` resolves a
    /// mixed named/positional call to its full argument list. `record_pending_fill` (post-resolution,
    /// with the callee in hand) records it as a REPLACE fill in `default_fills`: an ordinary positional
    /// call, or the WRITTEN-order list with slotted `Expr::NamedArg`s (DEC-643, `ast::named_order`).
    pending_named: Option<Vec<crate::ast::Expr>>,
    /// Type parameters in scope while resolving the signature/body of the generic function currently
    /// being checked (`["T", "U"]`). A bare type name in this set resolves to `Ty::Param` rather than
    /// being looked up as an alias/enum/class. Set around each generic function and cleared after;
    /// empty for everything else (M-RT S7).
    active_type_params: Vec<String>,
    /// Per-type-param bounds in scope while checking the current function/method body (DEC-211):
    /// `(param, Interface)` pairs, the union of the class's and the function's own bounds. A bounded
    /// `Ty::Param("T")`'s member access resolves against the bound interface (`bound_of`). Recomputed
    /// per function (empty for a non-generic/unbounded body); mirrors `active_type_params`.
    active_type_param_bounds: Vec<(String, String)>,
    /// Type parameters of the generic *class* whose body is currently being checked (`["T"]` for a
    /// method/constructor inside `class Box<T>`). Unioned with the method's own `type_params` so a
    /// method body sees both. Empty for free functions and non-generic classes (M-RT generics-all).
    cur_class_type_params: Vec<String>,
    /// Bounds of the generic *class* whose body is currently being checked (DEC-211), unioned into
    /// `active_type_param_bounds` for each method. Empty for free functions and non-generic classes.
    cur_class_type_param_bounds: Vec<(String, String)>,
    /// Every generic class's and enum's DEC-211 bounds by type name, filled by `prebind_types`; a
    /// construction checks the type arguments it ends with against them (`enforce_type_bounds`).
    type_decl_bounds: HashMap<String, Vec<(String, String)>>,
    /// Return-type-overload classification (M-RT Slice C1), built by [`Self::finalize_overloads`]
    /// between collection and body-checking. Maps a free-function name whose overload set is a *pure
    /// return-overload set* (all members share identical parameter signatures, ≥2 distinct return
    /// types) to the list of `(return Ty, mangled name)` members. Consumed by call-checking: a call to
    /// such a name needs a `<Type>` selector (C1) or it is `E-OVERLOAD-NO-CONTEXT`. Empty for the common
    /// case (no return-overloaded function in the program).
    return_overload_sets: HashMap<String, Vec<(Ty, String)>>,
    /// Free-function declaration sites accumulated during collection — `(name, decl span, resolved
    /// params, resolved ret)` — so [`Self::finalize_overloads`] can emit a span-keyed rename for each
    /// member of a return-overload set without threading a span through `FnSig`.
    free_fn_decls: Vec<(String, Span, Vec<Ty>, Ty)>,
    /// Span-keyed **definition renames** for return-overload members (M-RT Slice C1): a
    /// `FunctionDecl`'s `span.start` → its mangled name (`f__ret_int`). Applied by
    /// [`crate::checker::rename_overload_defs`] before any backend, so the backends see distinct,
    /// single-overload functions. Single-return names are never renamed ⇒ programs byte-identical.
    overload_def_renames: HashMap<usize, String>,
    /// Span-keyed `Call`-node substitutions for resolved overload selectors (M-RT Slice C1): an
    /// `Expr::OverloadSelect`'s `span.start` → the mangled `Expr::Call` the checker chose.
    /// Merged into the combined call-rewrite map and applied by [`rewrite_ufcs`] (whose `rexpr` gains an
    /// `OverloadSelect` arm), so no backend sees the selector wrapper. No new `Op`/`Value`.
    overload_resolutions: HashMap<usize, crate::ast::Expr>,
    /// Return-type-overload classification for **methods** (M-RT S2.2), built by
    /// [`Self::finalize_method_overloads`] — the method analog of [`Self::return_overload_sets`],
    /// keyed by `(class, method)`. A `(class, method)` is a *pure return-overload method set* when it
    /// has ≥2 overloads sharing one parameter signature with pairwise-distinct returns. A bare call to
    /// such a method needs a `<Type>` selector (C1, like free functions without a sink) or it is
    /// `E-OVERLOAD-NO-CONTEXT`; the selector path mangles per return before any backend.
    return_overload_methods: HashMap<(String, String), Vec<(Ty, String)>>,
    /// S2.1-broad: per-expression *reified operand type* (`Call`/`Member`/`Index` `span.start` → `Ty`), and
    /// (GENERIC-PAYLOAD-OPERAND) each `match` binding's substituted payload type ([`Reified`]). The VM
    /// compiler's `ctype` falls back to them where its own type is unknown, so a generic method result
    /// (`box.get() + 1`), field read, `List<T>`/`Map` return, or `Option.Some(v) => v * 2` specializes as
    /// the operand the checker proved — the interp↔VM "CTy-operand trap" for results erased to `mixed`.
    /// The checker is authoritative on the runtime type; `CTy::Other` entries are dropped at the boundary.
    reified_operands: Reified,
    /// DEC-329.3: resolved VARIANT USES, `span.start` → owning enum (feeds `qualify_variants`).
    variant_resolutions: HashMap<usize, String>,
    /// DEC-239: contextual pipe-lambda parameter resolutions — the checker-inferred `Ty` of each
    /// lambda parameter written as `Type::Infer` (the pipe lambda `x |> (v => …)` and the multi-`%`
    /// IIFE), keyed by the parameter's `span.start`. `cli::check_and_expand_reified` materializes
    /// each into the AST param (`checker::materialize_inferred_types`, LAST in the rewrite chain) so
    /// the VM compiler's `resolve_cty` and the transpiler's kind analysis see a concrete type —
    /// leaving `Infer` in a backend-bound param is exactly the interp ≠ VM CTy-operand trap.
    /// The same table carries each unannotated `var`'s inferred type, keyed by the `var` token's
    /// `span.start`: a tuple (DEC-504), an `int` or a `decimal` (UNTYPED-DECIMAL-OPERAND), else
    /// `Ty::Error`, which the materializer skips (`Checker::record_inferred_var`).
    inferred_type_resolutions: HashMap<usize, Ty>,
    /// DEC-504: named-tuple field resolutions — a `t.bp` `Member` span → the field's POSITION in
    /// the tuple. `cli::check_and_expand_reified` rewrites each into an `Index` before the tuple
    /// erasure runs (`checker::rewrite_tuple_fields`), so no backend ever learns that a tuple's
    /// fields had names. Recorded rather than rewritten in place because the checker must not
    /// mutate the tree it is walking, and a clone spliced later goes stale.
    tuple_field_indices: HashMap<usize, usize>,
    /// DEC-331 D9: resolved rewrite decisions for `resolve_invoke_tostring` (keyed by `span.start`).
    /// `invoke_call_targets`: a `x(args)` `Call` span → the chosen `#[Invoke]` method name (→ rewritten
    /// `x.<name>(args)`). `to_string_targets`: a string-context expression span (interpolation hole or
    /// `Conversion.toString` arg) → the class's `#[ToString]` method name (→ wrapped `<expr>.<name>()`).
    /// Both applied on the LIVE post-fill AST, so backends see plain method calls — byte-identity by
    /// construction. Empty for programs using neither sugar.
    invoke_call_targets: HashMap<usize, String>,
    to_string_targets: HashMap<usize, String>,
    /// Method declaration sites accumulated during collection — `(class, method, decl span, resolved
    /// params, resolved ret)` — so [`Self::finalize_method_overloads`] can emit a span-keyed rename for
    /// each member of a return-overload method set (reusing [`Self::overload_def_renames`], the same map
    /// the free-fn members use; method and free-fn decl spans are disjoint).
    method_fn_decls: Vec<(String, String, Span, Vec<Ty>, Ty)>,
    /// Inheritance tables for `parent`/super resolution (M-RT super/parent), computed once in
    /// [`Self::collect`]: direct parents, transitive ancestors (MRO), and the method-dispatch origins.
    /// Threaded to `ast::resolve_parent_method`, the single resolver shared with both backends.
    parent_parents: std::collections::BTreeMap<String, Vec<String>>,
    parent_mro: std::collections::BTreeMap<String, Vec<String>>,
    parent_origins: std::collections::BTreeMap<(String, String), (String, String)>,
}

mod placeholder;
mod plumbing;

/// Type-check `program`. On success returns the collected non-fatal warnings (the warning channel,
/// M3 S2.5) — possibly empty; on failure returns the errors. Warnings never gate the build: the CLI
/// renders them to stderr and proceeds.
/// Run the checker over a program and return the populated `Checker` (errors, warnings, and the
/// `html"…"` desugarings collected along the way). The single shared entry behind both [`check`]
/// (gate only) and [`check_resolutions`] (gate + html replacements for the backend pipeline).
fn run_checker(program: &Program) -> Checker {
    run_checker_mode(program, false)
}

/// The shared checker driver. `test_mode` is `true` only under `phg test` — it allows `test` items
/// (M-Test); every other entry runs with it `false`.
pub(crate) fn run_checker_mode(program: &Program, test_mode: bool) -> Checker {
    let mut c = Checker::new();
    c.test_mode = test_mode;
    let split;
    let program = if crate::ast::has_private_names(program) || !private_names::may_split(program) {
        program
    } else {
        split = split_private_names(program.clone());
        &split
    };
    c.private_names = crate::ast::has_private_names(program);
    if c.inherits_too_much(program) {
        c.show_source_names();
        return c;
    }
    c.collect(program);
    // M-RT Slice C1: the return-overload sets, once every signature is known and before any body.
    c.finalize_overloads();
    // M-RT S2.2: classify return-overload *method* sets too (same timing/discipline as free fns).
    c.finalize_method_overloads();
    c.check_program(program);
    // INIT-READ-BEFORE-SET (DEC-587): replays each construction, so it runs on a clean program only.
    if c.errors.is_empty() {
        c.check_init_read_order(program);
    }
    if c.errors.is_empty() {
        c.answer_used_keys();
    }
    c.show_source_names();
    c
}

pub fn check(program: &Program) -> Result<Vec<Diagnostic>, Vec<Diagnostic>> {
    let c = run_checker(program);
    if c.errors.is_empty() {
        Ok(c.warnings)
    } else {
        Err(c.errors)
    }
}

/// Like [`check`], but in **test mode**: `test "name" { … }` items are accepted and their bodies
/// type-checked (run/transpile/build reject them as `E-TEST-OUTSIDE-TESTS`). Used by the `phg test`
/// runner (M-Test T3) so a test file is checked as a real program plus its test blocks.
pub fn check_tests(program: &Program) -> Result<Vec<Diagnostic>, Vec<Diagnostic>> {
    let c = run_checker_mode(program, true);
    if c.errors.is_empty() {
        Ok(c.warnings)
    } else {
        Err(c.errors)
    }
}

#[cfg(test)]
mod tests;
