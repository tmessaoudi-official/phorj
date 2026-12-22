//! PHP transpiler — the `for (T x in …)` loop (split out of `stmt.rs`, Invariant 13).
//!
//! A range written in the loop header counts: it becomes a PHP `for`, so it holds no list whatever its
//! width (DEC-832, RANGE-FOR-BUILDS-LIST). Every other source is a PHP `foreach`.

use super::*;

impl Transpiler {
    pub(super) fn emit_for(
        &mut self,
        ty: &Type,
        name: &str,
        val: Option<&(Type, String)>,
        iter: &Expr,
        body: &[Stmt],
    ) -> Result<(), String> {
        if let Expr::Range {
            start,
            end,
            inclusive,
            ..
        } = iter
        {
            return self.emit_for_range(ty, name, (start, end, *inclusive), body);
        }
        let it = self.emit_expr(iter)?;
        self.push_scope();
        if let Some((vty, vname)) = val {
            // B1 two-binding Map form → PHP `foreach ($map as $k => $v)`.
            self.line(&format!("foreach ({it} as ${name} => ${vname}) {{"));
            self.indent += 1;
            // PHP stores an integer-like string key and every bool key as an int; give it back as
            // the type the binding has.
            match kind_of_type(ty) {
                OpKind::Str => self.line(&format!("${name} = (string) ${name};")),
                OpKind::Bool => self.line(&format!("${name} = (bool) ${name};")),
                _ => {}
            }
            self.declare(name);
            self.declare_kind(name, kind_of_type(ty));
            self.declare(vname);
            self.declare_kind(vname, kind_of_type(vty));
        } else {
            // A `string` iterates its codepoints, as the backends' `char` walk does. PHP
            // `foreach` over a raw string is invalid, so the string goes through an inline
            // generator that reads one UTF-8 sequence at a time from the bytes: `str_split`
            // walked bytes, and any split holds the whole text in an array. Its own closure
            // scope keeps its locals apart from the loop body's. A List/Set transpiles to a
            // PHP array `foreach` directly.
            let src = if matches!(self.operand_kind(iter), OpKind::Str) {
                format!(
                    "(static function ($s) {{ $n = strlen($s); for ($i = 0; $i < $n; $i += $l) {{ \
                     $o = ord($s[$i]); $l = $o < 0x80 ? 1 : ($o < 0xE0 ? 2 : ($o < 0xF0 ? 3 : 4)); \
                     yield substr($s, $i, $l); }} }})({it})"
                )
            } else {
                it
            };
            self.line(&format!("foreach ({src} as ${name}) {{"));
            self.indent += 1;
            self.declare(name);
            // T6: the loop variable's element type drives operand specialization in the body
            // (`for (int i in 0..n) { … i / 2 … }` → native `intdiv`).
            self.declare_kind(name, kind_of_type(ty));
        }
        for st in body {
            self.emit_stmt(st)?;
        }
        self.pop_scope();
        self.indent -= 1;
        self.line("}");
        Ok(())
    }

    /// `for (int i in a..b)` → `for ($i = a, $end = b; $i < $end; $i++)`. Both bounds are evaluated once,
    /// the start first. PHP counts on `$i` itself: the checker refuses a second `i` in the function and
    /// any assignment to it, so nothing in the body can move it. An inclusive loop up to the largest
    /// integer would step to a float and never end, so it also stops once `$i` is no longer an int; a
    /// literal end below that needs no guard.
    fn emit_for_range(
        &mut self,
        ty: &Type,
        name: &str,
        (start, end, inclusive): (&Expr, &Expr, bool),
        body: &[Stmt],
    ) -> Result<(), String> {
        let s = self.emit_expr(start)?;
        let e = self.emit_expr(end)?;
        let (init, hi) = match end {
            Expr::Int(..) => (format!("${name} = {s}"), e),
            _ => {
                let hi = format!("$__phorj_r{}", self.tmp);
                self.tmp += 1;
                (format!("${name} = {s}, {hi} = {e}"), hi)
            }
        };
        let test = match end {
            _ if !inclusive => format!("${name} < {hi}"),
            Expr::Int(n, _) if *n < i64::MAX => format!("${name} <= {hi}"),
            _ => format!("is_int(${name}) && ${name} <= {hi}"),
        };
        self.line(&format!("for ({init}; {test}; ${name}++) {{"));
        self.push_scope();
        self.indent += 1;
        self.declare(name);
        self.declare_kind(name, kind_of_type(ty));
        for st in body {
            self.emit_stmt(st)?;
        }
        self.pop_scope();
        self.indent -= 1;
        self.line("}");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::transpile::tests::php;

    #[test]
    fn a_range_value_goes_through_the_helper_and_a_range_loop_counts() {
        // A range used as a value routes through `__phorj_range` (QW-13): the helper yields `[]` for an
        // empty/reversed range, where PHP's bare `range()` would descend. `inclusive` is the third arg.
        let out = php(
            "function f() -> List<int> { return 0..3; } function g() -> List<int> { return 1..=3; }",
        );
        assert!(out.contains("__phorj_range(0, 3, false)"), "{out}");
        assert!(out.contains("__phorj_range(1, 3, true)"), "{out}");
        assert!(out.contains("function __phorj_range"), "{out}");
        // Written in a loop header it is a counting `for`: no helper, no list. The guard against stepping
        // past the largest integer is there only when the end may be that integer.
        let loops = php(r#"import Core.Output;
    function main(int n) -> void {
        for (int i in 0..3) { Output.printLine("{i}"); }
        for (int j in 1..=3) { for (int k in j..n) { Output.printLine("{k}"); } }
        for (int m in 1..=n) { Output.printLine("{m}"); }
    }"#);
        for line in [
            "for ($i = 0; $i < 3; $i++) {",
            "for ($j = 1; $j <= 3; $j++) {",
            "for ($k = $j, $__phorj_r0 = $n; $k < $__phorj_r0; $k++) {",
            "for ($m = 1, $__phorj_r1 = $n; is_int($m) && $m <= $__phorj_r1; $m++) {",
        ] {
            assert!(loops.contains(line), "{line}\n{loops}");
        }
        assert!(!loops.contains("__phorj_range"), "{loops}");
    }
}
