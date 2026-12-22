//! PHP transpiler — writing an element: `xs[i] = v`, `m[k] = v`, `grid[r][c] = v`.
//!
//! A write past the end of a list, or through a list or map that is not there, is a fault. PHP would
//! add the element and build the missing arrays, so every write but the one that may add (a key of a
//! map held directly) goes through a helper that looks first.

use super::*;

impl Transpiler {
    /// The PHP text of `target = value`, with no `;`. A local or a field is its own PHP lvalue.
    /// `mutable` is erased: a PHP local can always be written.
    pub(super) fn assignment(&mut self, target: &Expr, value: &Expr) -> Result<String, String> {
        let lhs = match target {
            Expr::Index { .. } => return self.index_set(target, value),
            Expr::Ident(n, _) => format!("${n}"),
            Expr::Member { .. } => self.emit_expr(target)?,
            _ => unreachable!("checker rejects other assignment targets"),
        };
        let e = self.emit_expr(value)?;
        Ok(format!("{lhs} = {e}"))
    }

    /// [`Self::assignment`] to an element. The indices, then the value, are evaluated before the
    /// write is checked, as on the other legs.
    fn index_set(&mut self, target: &Expr, value: &Expr) -> Result<String, String> {
        let mut path = Vec::new();
        let mut root = target;
        while let Expr::Index { object, index, .. } = root {
            path.push(&**index);
            root = object;
        }
        path.reverse();
        let list = match target {
            Expr::Index { object, .. } => matches!(self.operand_kind(object), OpKind::List(_)),
            _ => false,
        };
        let place = self.emit_expr(root)?;
        let keys: Result<Vec<String>, String> = path.iter().map(|i| self.emit_expr(i)).collect();
        let keys = keys?.join(", ");
        let v = self.emit_expr(value)?;
        Ok(if path.len() > 1 {
            self.gates.uses_set_in = true;
            format!("__phorj_set_in({place}, [{keys}], {v}, {list})")
        } else if list {
            self.gates.uses_list_set = true;
            format!("__phorj_list_set({place}, {keys}, {v})")
        } else {
            format!("{place}[{keys}] = {v}")
        })
    }

    /// The helpers [`Self::index_set`] calls. The container comes by reference, so the write
    /// lands in the caller's array without a copy.
    pub(super) fn emit_index_set_helpers(&mut self) {
        let oob = "throw new \\Error('index or key not found: ' . (is_int($k) ? (string) $k : \"'\" . $k . \"'\"));";
        if self.gates.uses_list_set {
            self.line("function __phorj_list_set(&$o, $k, $v) {");
            self.indent += 1;
            self.line(&format!("if ($k < 0 || $k >= count($o)) {{ {oob} }}"));
            self.line("$o[$k] = $v;");
            self.indent -= 1;
            self.line("}");
        }
        if self.gates.uses_set_in {
            self.line("function __phorj_set_in(&$o, $path, $v, $list) {");
            self.indent += 1;
            self.line("$last = array_pop($path);");
            self.line("foreach ($path as $k) {");
            self.indent += 1;
            self.line(&format!("if (!array_key_exists($k, $o)) {{ {oob} }}"));
            self.line("$o = &$o[$k];");
            self.indent -= 1;
            self.line("}");
            self.line("$k = $last;");
            self.line(&format!(
                "if ($list && !array_key_exists($k, $o)) {{ {oob} }}"
            ));
            self.line("$o[$k] = $v;");
            self.indent -= 1;
            self.line("}");
        }
    }
}
