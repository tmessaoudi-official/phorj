//! `impl Value` — type names, display, truthiness — and AST-literal conversion.

use super::*;

/// If `v` is a lazy `Json` node (DEC-294), materialize one level to a `Value::Enum`; otherwise return
/// it unchanged. Always compiled (the VM's `MatchTag`/`GetEnumField` call it unconditionally): with the
/// `json` feature off there is no `JsonLazy` variant, so this is the identity.
#[cfg(feature = "json")]
pub fn materialize_if_lazy(v: Value) -> Value {
    crate::ext::json::materialize_if_lazy(v)
}
#[cfg(not(feature = "json"))]
#[inline]
pub fn materialize_if_lazy(v: Value) -> Value {
    v
}

impl Value {
    /// Short name for diagnostics. Composite types fold to a constant so the
    /// return can stay `&'static str`.
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Int(_) => "int",
            Value::Float(_) => "float",
            Value::Decimal { .. } => "decimal",
            Value::Bool(_) => "bool",
            Value::Str(_) => "string",
            Value::Bytes(_) => "bytes",
            Value::Unit => "unit",
            Value::Null => "null",
            Value::List(_) => "list",
            Value::Map(_) => "map",
            Value::Set(_) => "set",
            Value::Instance(_) => "instance",
            Value::Enum(_) => "enum",
            #[cfg(feature = "json")]
            Value::JsonLazy(_) => "enum", // a lazy Json node IS an enum (DEC-294) — no materialize needed
            Value::Closure(_) => "function",
            Value::Channel(..) => "channel",
            Value::Task(_) => "task",
            Value::Db(h) => h.kind(),
        }
    }

    /// The identity of the shared storage behind a list, map, set or long string: two values with the
    /// same id are the same storage. `None` for every other value.
    pub fn storage_id(&self) -> Option<*const ()> {
        match self {
            Value::List(xs) => Some(Rc::as_ptr(xs).cast()),
            Value::Map(m) => Some(Rc::as_ptr(m).cast()),
            Value::Set(s) => Some(Rc::as_ptr(s).cast()),
            Value::Str(PhStr::Heap(s)) => Some(Rc::as_ptr(s).cast()),
            _ => None,
        }
    }

    /// Whether this value is the only one that holds its [`storage_id`](Value::storage_id).
    pub fn storage_is_unique(&self) -> bool {
        match self {
            Value::List(xs) => Rc::strong_count(xs) == 1,
            Value::Map(m) => Rc::strong_count(m) == 1,
            Value::Set(s) => Rc::strong_count(s) == 1,
            Value::Str(PhStr::Heap(s)) => Rc::strong_count(s) == 1,
            _ => false,
        }
    }

    /// Render a *primitive* value for interpolation / `println`. `None` for a
    /// composite value (the caller turns that into a runtime `Diagnostic`). Floats use
    /// Rust `{}` formatting (EV-6): `12.0` -> `"12"`.
    pub fn as_display(&self) -> Option<String> {
        match self {
            Value::Int(n) => Some(n.to_string()),
            Value::Float(x) => Some(format!("{x}")),
            // A decimal renders with exactly `scale` fractional digits (BCMath pads), never `-0`.
            // The same `fmt_decimal` both backends use, and the emitted PHP string already carries
            // this form (a BCMath result string `(string)`s identically) — so interpolating a decimal
            // is byte-identical across interp/VM/PHP (M-NUM S1).
            Value::Decimal { unscaled, scale } => Some(fmt_decimal(*unscaled, *scale)),
            Value::Bool(b) => Some(b.to_string()),
            Value::Str(s) => Some(s.as_str().to_string()),
            Value::Unit => Some("unit".to_string()),
            // Functions cannot be displayed (the checker forbids interpolating a function
            // value; this arm is only reached through the fallback `_ => None` path — EV-7).
            Value::Closure(_) => None,
            _ => None,
        }
    }
}

// --- Arithmetic & comparison kernels (single-sourced; both backends call these) ---
//
// The `Op::Neg` parity bug (M2 P3.5 Wave 0) was possible because integer arithmetic lived in two
// hand-kept-identical copies, one per backend. These kernels are the *one* implementation both the
// tree-walker (`interpreter::arith`/`eval_unary`/`compare`) and the VM (`vm.rs` arith arms +
// `compare`) dispatch into, so the two can no longer drift. They return the bare fault *body*
// (`String`); each backend wraps it in its own error type. Floats can't fault (NaN/inf are valid
// `f64`); only integer overflow and integer division/modulo by zero are faults. The op→bool / op→fn
// projection stays in each backend — their op enums (`BinaryOp` vs `Op`) differ, so only the
// arithmetic and the fault strings are shared, not the dispatch.

/// DEC-302 canonical fault body for `Enum.from(x)` when no variant carries the value `x`. Single-
/// sourced so the interpreter's `rt(..)` and the VM's `Op::EnumFrom` fault render byte-identically
/// (Invariant #4 — fault bodies are parity-affecting). The value is shown in its literal form (a
/// quoted string, a bare int); any other `Value` is checker-unreachable for a backed-enum arg.
pub fn enum_from_miss(enum_name: &str, value: &Value) -> String {
    let shown = match value {
        Value::Str(s) => format!("\"{}\"", s.as_str()),
        Value::Int(n) => n.to_string(),
        other => other.type_name().to_string(),
    };
    super::faults::no_enum_case(enum_name, &shown)
}

/// Evaluate a compile-time **literal-constant** expression to a `Value` — used to seed `static`
/// field storage once at program load (M-mut.7). Both backends call this (F3), so the interpreter's
/// `statics` map and the VM's `static_slots` seeds hold identical values. Returns `None` for anything
/// that is not a literal; the checker rejects a non-literal static initializer (`E-STATIC-INIT-CONST`),
/// so a `None` is checker-unreachable at load. Scalars (a negative number included) + `null` + `bytes`;
/// a class `const` also takes collection literals, via [`const_value`] (DEC-533).
pub fn const_literal(e: &crate::ast::Expr) -> Option<Value> {
    use crate::ast::{Expr, StrPart};
    match e {
        Expr::Int(n, _) => Some(Value::Int(*n)),
        Expr::Float(f, _) => Some(Value::Float(*f)),
        Expr::Decimal {
            unscaled, scale, ..
        } => Some(Value::Decimal {
            unscaled: *unscaled,
            scale: *scale,
        }),
        Expr::Bool(b, _) => Some(Value::Bool(*b)),
        Expr::Null(_) => Some(Value::Null),
        // A plain string literal is a single `Literal` part; any interpolation makes it non-const.
        Expr::Str(parts, _) => match parts.as_slice() {
            [] => Some(Value::Str(PhStr::empty())),
            [StrPart::Literal(s)] => Some(Value::Str(PhStr::literal(s))),
            _ => None,
        },
        Expr::Bytes(b, _) => Some(Value::Bytes(Rc::new(b.clone()))),
        // A negative number (DEC-533): `-` on a numeric literal is itself a literal — the parser
        // leaves `-5` as `Unary(Neg, 5)`. Negated through the checked kernels, so `-i64::MIN`-style
        // overflow is not a constant (the checker then reports it) rather than a wrapped value.
        Expr::Unary {
            op: crate::ast::UnaryOp::Neg,
            expr,
            ..
        } => match const_literal(expr)? {
            Value::Int(n) => super::int_neg(n).ok().map(Value::Int),
            Value::Float(x) => Some(Value::Float(-x)),
            Value::Decimal { unscaled, scale } => super::decimal_neg(unscaled, scale).ok(),
            _ => None,
        },
        _ => None,
    }
}
