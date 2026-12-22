//! PHP transpiler — types (M-Decomp W4). See mod.rs for the struct + core + entry points.

use super::*;

impl Transpiler {
    /// Render a `ClassName.field` static access as the PHP `ClassName::$field` lvalue (M-mut.7), or
    /// `None` if `object` is not a class name (then it is an instance member). Mirrors the backends'
    /// locals-first rule: a local binding shadowing a class name is an instance access.
    pub(super) fn static_ref(&self, object: &Expr, name: &str) -> Option<String> {
        if let Expr::Ident(cls, _) = object {
            if !self.is_local(cls) && self.classes.contains(cls) {
                let owner = self
                    .composition
                    .static_owners
                    .get(&(cls.clone(), name.to_string()))
                    .unwrap_or(cls);
                // Absolute in a namespaced program (XPKG-STATIC-NAME): a raw `Lib\A` is relative in PHP.
                return Some(format!("{}::${name}", php_type_ref(owner)));
            }
        }
        None
    }

    /// Render a `ClassName.NAME` **class-constant** access as PHP `ClassName::NAME` (Feature A) — no
    /// `$`, distinct from a static field's `ClassName::$name`. Checked before `static_ref` so a const
    /// never takes the static `::$` path. PHP resolves an inherited `Sub::MAX` itself.
    pub(super) fn const_ref(&self, object: &Expr, name: &str) -> Option<String> {
        if let Expr::Ident(cls, _) = object {
            if !self.is_local(cls) && self.consts.contains(&(cls.clone(), name.to_string())) {
                return Some(format!("{}::{}", php_type_ref(cls), php_const_name(name)));
            }
        }
        None
    }

    /// Render a type-name reference in a *type position* (param/return/field type, `instanceof` RHS,
    /// match type-pattern). M-RT S6c.3: a reference to a **decomposed** class (an ancestor of some
    /// multi-parent class, lowered to `interface I<name>` + `trait T<name>`) emits as its interface
    /// `I<name>` — a multi-parent subtype `implements I<name>` but does NOT `extends <name>`, so a
    /// `<name>`-typed slot or `instanceof <name>` would reject it under PHP. Construction (`new <name>`)
    /// and single `extends <name>` keep the concrete class (they use `php_type_ref` directly). S6 is
    /// namespaced like any type reference (`mi_companion_ref`, MI-CROSS-PACKAGE-TRANSPILE).
    pub(super) fn type_pos_ref(&self, name: &str) -> String {
        // A Phorj `Error` is a PHP `\Throwable` in every type position and type test (`is`, a
        // `match` arm, `as`, an overload test): it holds a user throwable (an `\Exception`) and a
        // declared foreign `\Error`-family class alike. PHP's own `Error` would refuse the first.
        // `catch` keeps `\Exception` (`php_catch_type`), so runtime faults stay uncatchable.
        if last_segment(name) == "Error" {
            "\\Throwable".to_string()
        } else if self.decomposed.contains(name) {
            mi_companion_ref("I", name)
        } else {
            php_type_ref(name)
        }
    }

    pub(super) fn emit_type(&self, ty: &Type) -> String {
        match ty {
            Type::Named { name, .. } => match name.as_str() {
                "int" => "int".into(),
                "float" => "float".into(),
                "bool" => "bool".into(),
                "string" => "string".into(),
                // `decimal` erases to a PHP `string` — BCMath's carrier (PHP has no native decimal).
                "decimal" => "string".into(),
                // PHP strings ARE byte arrays — `bytes` erases to `string` (M6 W0).
                "bytes" => "string".into(),
                // `Html` and `Attr` are render-ready text — both erase to `string`. The escaping
                // boundary lives in the `core.html` natives, not the type (see core.html design spec).
                "Html" | "Attr" => "string".into(),
                // The bottom type → PHP 8.1 native `never` (M-RT totality cluster). Valid only in
                // return position, which is where a `-> never` function uses it.
                "never" => "never".into(),
                // The two-type nothing model (S0a). `void` → PHP `: void` (forbids capture, matching
                // Phorj's uncapturable `void`). `empty` → `mixed` (capturable: a `-> empty` function
                // returns PHP `null`, which `: mixed` accepts — `: void` would make the result
                // uncapturable in PHP and break byte-identity for the holdable case).
                "void" => "void".into(),
                "empty" => "mixed".into(),
                "List" | "Map" | "Set" => "array".into(),
                // enum / class / interface name (FQN if cross-package; `I<name>` if a decomposed
                // multi-inheritance ancestor — M-RT S6c.3).
                other => self.type_pos_ref(other),
            },
            // A union → PHP 8.0 native `A|B` (M-RT S4). Members emit via the same `emit_type`, so a
            // cross-package member would carry its FQN; dedup defensively (the checker already
            // guarantees ≥2 distinct members). `int|int` can't occur in a well-typed program.
            // DEC-253: a `null` member (the `A | B | null` spelling) emits as PHP's own `null`
            // member — placed LAST, PHP's conventional order.
            Type::Union(members, _) => self.emit_union(members, false),
            // DEC-253: a nullable union `(A | B)?` → native PHP `A|B|null` (free byte-identity —
            // the twin type PHP itself uses). Other optionals keep the historical `mixed` fallback
            // below (upgrading them to `?T` is a recorded transpile-modernization follow-up).
            Type::Optional { inner, .. } if matches!(**inner, Type::Union(..)) => match &**inner {
                Type::Union(members, _) => self.emit_union(members, true),
                _ => "mixed".into(),
            },
            // An intersection → PHP 8.1 native `A&B` (M-RT S5). Members emit via `emit_type` (a
            // cross-package member carries its FQN); dedup defensively. The checker guarantees ≥2
            // distinct members, all interfaces plus at most one class — all valid PHP intersection
            // operands.
            Type::Intersection(members, _) => {
                let mut parts: Vec<String> = Vec::new();
                for m in members {
                    let p = self.emit_type(m);
                    if !parts.contains(&p) {
                        parts.push(p);
                    }
                }
                parts.join("&")
            }
            // A function-typed parameter/return erases to PHP `\Closure` (M3 S3).
            Type::Function { .. } => "\\Closure".into(),
            // `[T; N]` is a list at runtime — erases to a PHP `array`, exactly like `List` (Phase 1
            // types slice). The length is a compile-time-only guarantee, invisible to PHP.
            Type::FixedList { .. } => "array".into(),
            // An erased generic type parameter (M-RT S7) → PHP `mixed` (the runtime is untyped; the
            // checker already proved the program well-typed before erasure).
            Type::Erased(..) => "mixed".into(),
            // Optional types are a deferred corner the checker already rejects; be defensive.
            _ => "mixed".into(),
        }
    }

    /// A PHP union hint for `members`, plus PHP's `null` when `nullable` (a `(A | B)?`). A `null`
    /// member emits as PHP's own `null`, last. An `empty` member is PHP `null` too (a `-> empty`
    /// function returns `null`), so in a union that is not nullable it emits as `null`: its
    /// standalone hint `mixed` is a compile error inside a PHP union (UNION-WITH-EMPTY-PHP-FATAL).
    /// In a nullable one PHP cannot tell `empty` from `null`, so it keeps `mixed`, a loud PHP error
    /// rather than a silent merge, until DEC-688 is ruled.
    fn emit_union(&self, members: &[Type], nullable: bool) -> String {
        let is_named = |m: &Type, n: &str| matches!(m, Type::Named { name, args, .. } if name == n && args.is_empty());
        let null_member = nullable || members.iter().any(|m| is_named(m, "null"));
        let mut parts: Vec<String> = Vec::new();
        let mut has_null = nullable;
        for m in members {
            if is_named(m, "null") || (!null_member && is_named(m, "empty")) {
                has_null = true;
                continue;
            }
            let p = self.emit_type(m);
            if !parts.contains(&p) {
                parts.push(p);
            }
        }
        if has_null {
            parts.push("null".into());
        }
        parts.join("|")
    }

    pub(super) fn ret_hint(&self, ret: &Option<Type>) -> String {
        match ret {
            // `empty` return → NO PHP return hint (empty string). PHP then accepts a fall-off, a bare
            // `return;`, or `return null;` — all yielding a capturable `null`, the holdable-nothing
            // value. (`: mixed` would reject a fall-off — "none returned"; `: null` would reject a
            // bare `return;`.) `ret_suffix` drops the `:` entirely for this case.
            Some(Type::Named { name, .. }) if name == "empty" => String::new(),
            // The same for a union holding `empty` and no `null` (`empty | int`): its body may end
            // with a bare `return;`, which PHP refuses under any return hint but none. A union that
            // can also hold `null` keeps its loud hint until DEC-688 is ruled (see `emit_union`).
            Some(Type::Union(members, _)) if union_holds_empty_not_null(members) => String::new(),
            Some(t) => self.emit_type(t),
            None => "void".into(),
        }
    }

    /// The PHP return-type suffix for a signature — `": int"`, `": void"`, … — or the empty string
    /// when there is no hint (an `empty` return, see [`Self::ret_hint`]), so the `:` is dropped and
    /// PHP infers a capturable `null`.
    pub(super) fn ret_suffix(&self, ret: &Option<Type>) -> String {
        let hint = self.ret_hint(ret);
        if hint.is_empty() {
            String::new()
        } else {
            format!(": {hint}")
        }
    }
}

/// Whether a union has an `empty` member and no `null` member: the one shape whose `empty` member
/// emits as PHP `null` (`emit_union`) and whose return position drops its hint (`ret_hint`).
fn union_holds_empty_not_null(members: &[Type]) -> bool {
    let is_named = |m: &Type, n: &str| matches!(m, Type::Named { name, args, .. } if name == n && args.is_empty());
    members.iter().any(|m| is_named(m, "empty")) && !members.iter().any(|m| is_named(m, "null"))
}
