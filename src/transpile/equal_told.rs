//! What the generated PHP is told of the values an `==` compares: the checker's own types, and what a
//! caller or an instance says (`checker::equal`, STRING-EQ-DECIMAL-ERASED).

use super::eq_shape::EqShape;
use super::*;
use crate::checker::equal::{classes_beside, EQUAL_PREFIX};
use crate::checker::Reified;
use crate::token::Span;
use crate::types::Ty;

/// Reads the shape a caller or an instance hands on: JSON text, with the caller's own shapes put into it.
pub(super) const SHAPES: &str = r#"function __phorj_debug_shape($s, ...$args) {
    static $said = [];
    if (!is_string($s)) { return $s; }
    $s = $said[$s] ??= json_decode($s, true, 0x7fffffff);
    return $args === [] ? $s : __phorj_debug_bind($s, array_map(fn($a) => __phorj_debug_shape($a), $args));
}
function __phorj_debug_bind($s, $args) {
    if (!is_array($s)) { return $s; }
    if (isset($s['p'])) { return $args[$s['p']] ?? 0; }
    if (is_array($s['m'] ?? 0)) { $s['m'] = $args[$s['m']['p']]['k'] ?? '?'; }
    foreach ($s as $x => $v) { $s[$x] = __phorj_debug_bind($v, $args); }
    return $s;
}"#;

/// The line of `__phorj_eq_places` that asks the instance `$v` what its class's type parameters are: an
/// interface, or a parent that has them in another order, says nothing of them, and two instances of one class may
/// differ.
pub(super) const ASK_INSTANCE: &str = "    foreach (__phorj_eq_held()[$class] ?? [] as $i => $p) {
        $w = ((array)$v)[chr(0) . $class . chr(0) . '__phorj_same_' . $p] ?? false;
        if (!is_array($k)) { $k = []; }
        if ($w !== false) { $k['g'][$i] = __phorj_debug_shape($w); }
    }
";

impl EqShape {
    /// The shape of a value the checker typed `ty`.
    pub(super) fn of_ty(ty: &Ty) -> EqShape {
        let all = |ts: &[Ty]| ts.iter().map(Self::of_ty).collect();
        match ty {
            Ty::Decimal => Self::decimal(),
            Ty::List(e) | Ty::FixedList(e, _) | Ty::Map(_, e) => Self::elements(Self::of_ty(e)),
            Ty::Tuple(ts, _) => Self::positions(all(ts)),
            Ty::Optional(t) => Self::of_ty(t),
            Ty::Union(ts) | Ty::Intersection(ts) => {
                let each = ts.iter().map(Self::of_ty);
                let all = each.fold(EqShape::default(), EqShape::or);
                match matches!(ty, Ty::Union(_)) && !classes_beside(ts).is_empty() {
                    true => all.asked(),
                    false => all,
                }
            }
            Ty::Named(n, args) if !args.is_empty() => Self::instantiation(n, all(args)),
            _ => EqShape::default(),
        }
    }
}

impl Transpiler {
    /// Take what the checker knows of equality, and which instances say what they hold.
    pub(super) fn seed_equal(&mut self, program: &Program, reified: &Reified) {
        self.equal_types.clone_from(&reified.equal.types);
        self.equal_held = kept_params(program, EQUAL_PREFIX);
        self.silent_types.clone_from(&reified.dumps.silent);
        self.seed_class_params(reified);
    }

    /// The type parameters of each generic class, by index.
    pub(super) fn seed_class_params(&mut self, reified: &Reified) {
        let names = |ids: &[crate::checker::CarryId]| ids.iter().map(|(_, p)| p.clone()).collect();
        let classes = reified.keys.classes.iter();
        self.class_params = classes.map(|(c, ids)| (c.clone(), names(ids))).collect();
    }

    /// Where the values compared at `span` hold decimals, by the types the checker gave them.
    pub(super) fn equal_shape(&self, span: Span) -> EqShape {
        let types = self.equal_types.get(&span.start).into_iter().flatten();
        types.fold(EqShape::default(), |s, t| s.or(EqShape::of_ty(t)))
    }

    /// `__phorj_eq_told(l, r, what)`, as `checker::equal` writes it.
    pub(super) fn emit_told_eq(&mut self, args: &[Expr]) -> Result<String, String> {
        self.gates.uses_eq = true;
        let bs = if self.namespaced { "\\" } else { "" };
        let sides = self.emit_args(&args[..2])?;
        let told = self.emit_expr(&args[2])?;
        Ok(format!(
            "{bs}__phorj_eq({sides}, {})",
            self.told_shape(&told)
        ))
    }

    /// The PHP that reads `told`, a shape a caller handed on.
    pub(super) fn told_shape(&mut self, told: &str) -> String {
        self.gates.uses_eq_shapes = true;
        self.gates.uses_shapes = true;
        let bs = if self.namespaced { "\\" } else { "" };
        format!("{bs}__phorj_debug_shape({told})")
    }

    /// `'Class' => [index => 'T'], …`: the type parameters each instance keeps the shape of.
    pub(super) fn kept_rows(&self, held: &BTreeMap<String, Vec<String>>) -> String {
        let rows = held.iter().map(|(class, held)| {
            let params = self.class_params.get(class).into_iter().flatten();
            let cols: Vec<String> = params
                .enumerate()
                .filter(|(_, p)| held.contains(p))
                .map(|(at, p)| format!("{at} => '{p}'"))
                .collect();
            let class = self.runtime_class(class, names::php_class_decl(class));
            format!("'{class}' => [{}]", cols.join(", "))
        });
        rows.collect::<Vec<_>>().join(", ")
    }
}

/// The type parameters each class keeps the shape of, in a field of this `prefix` and the name.
pub(super) fn kept_params(program: &Program, prefix: &str) -> BTreeMap<String, Vec<String>> {
    let mut out = BTreeMap::new();
    for item in &program.items {
        let Item::Class(c) = item else { continue };
        let kept = c.members.iter().filter_map(|m| match m {
            ClassMember::Field { name, .. } => name.strip_prefix(prefix),
            _ => None,
        });
        let kept: Vec<String> = kept.map(str::to_string).collect();
        if !kept.is_empty() {
            out.insert(c.name.clone(), kept);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_helper_reads_the_field_the_checker_writes() {
        assert!(super::ASK_INSTANCE.contains(&format!("'{}'", super::EQUAL_PREFIX)));
    }
}
