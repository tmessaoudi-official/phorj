//! Where a value of a kind holds a `decimal`, for `__phorj_eq` (`runtime_php_eq.rs`).
//!
//! A `decimal` is a PHP string, so the helper cannot tell it from a `string` by looking at it. The
//! transpiler says where the decimals are: a [`EqShape`] for the operands, built from their static
//! kind, and a table with one row per class and enum variant that holds one, built from the declared
//! field types. The helper compares the strings at those places as decimals, exactly, and every other
//! string byte for byte.
//!
//! The PHP form of a shape is `0` (no decimal), `1` (a decimal), `['p' => i]` (the owner's type
//! argument `i`) or an array of the parts that hold one: `'s'` the value itself, `'e'` each element of a
//! list or value of a map, `'t'` a tuple's positions, `'g'` a generic type's arguments. An interface's are
//! left out, and those of a class whose heir has them in another order: they say nothing of the class's own, which
//! the instance says itself (`equal_told.rs`).

use super::*;
use crate::checker::equal::classes_written_beside;
use std::collections::{BTreeMap, BTreeSet};

/// The own fields of a class or trait, and an enum variant's payload, with their shapes.
pub(super) type FieldTable<S> = BTreeMap<(String, Option<String>), Vec<(String, S)>>;
pub(super) type EqFields = FieldTable<EqShape>;

#[derive(Clone, Default, PartialEq, Debug)]
pub(super) struct EqShape {
    /// The value itself may be a decimal.
    dec: bool,
    /// The value is of the owner's type parameter of this index.
    param: Option<usize>,
    elem: Option<Box<EqShape>>,
    tuple: Vec<EqShape>,
    args: Vec<EqShape>,
    /// The generic type `args` belongs to.
    of: Option<String>,
    /// Classes in a union: the instance says what its type arguments are (`ASK_INSTANCE`).
    beside: bool,
}

impl EqShape {
    /// No decimal and no type parameter anywhere.
    fn is_plain(&self) -> bool {
        !self.dec
            && self.param.is_none()
            && self.elem.as_ref().is_none_or(|e| e.is_plain())
            && self.tuple.iter().chain(&self.args).all(EqShape::is_plain)
    }

    /// The shape of a value that may be of either kind (`A | B`, or the two sides of `==`).
    pub(super) fn or(mut self, o: EqShape) -> EqShape {
        self.dec |= o.dec;
        self.param = self.param.or(o.param);
        self.elem = match (self.elem, o.elem) {
            (Some(a), Some(b)) => Some(Box::new(a.or(*b))),
            (a, b) => a.or(b),
        };
        self.tuple = zip_longest(self.tuple, o.tuple);
        self.args = zip_longest(self.args, o.args);
        self.of = self.of.or(o.of);
        match self.beside || o.beside {
            true => self.asked(),
            false => self,
        }
    }

    /// The same without type arguments: what only the instance says.
    pub(super) fn asked(mut self) -> EqShape {
        self.args.clear();
        self.of = None;
        self.beside = true;
        self
    }

    pub(super) fn decimal() -> EqShape {
        EqShape {
            dec: true,
            ..EqShape::default()
        }
    }

    pub(super) fn elements(e: EqShape) -> EqShape {
        EqShape {
            elem: Some(Box::new(e)),
            ..EqShape::default()
        }
    }

    pub(super) fn positions(tuple: Vec<EqShape>) -> EqShape {
        EqShape {
            tuple,
            ..EqShape::default()
        }
    }

    pub(super) fn instantiation(of: &str, args: Vec<EqShape>) -> EqShape {
        EqShape {
            args,
            of: Some(of.to_string()),
            ..EqShape::default()
        }
    }

    /// The shape of a value of kind `k`.
    pub(super) fn of_kind(k: &OpKind) -> EqShape {
        let mut s = EqShape::default();
        match k {
            OpKind::Decimal => s.dec = true,
            OpKind::List(e) | OpKind::Map(_, e) => s.elem = Some(Box::new(Self::of_kind(e))),
            OpKind::Tuple(ks) => s.tuple = ks.iter().map(Self::of_kind).collect(),
            // An instantiation `[Class, args…]`, or the members of an optional or a union.
            OpKind::Wrapped(ks) => {
                s = ks.iter().fold(s, |s, k| s.or(Self::of_kind(k)));
                if let Some((OpKind::Class(name), args)) = ks.split_first() {
                    s.args = args.iter().map(Self::of_kind).collect();
                    s.of = Some(name.clone());
                }
            }
            _ => {}
        }
        s
    }

    /// The shape of a field declared `ty`, its owner's type parameters kept as such.
    pub(super) fn of_type(ty: &Type) -> EqShape {
        let mut s = EqShape::default();
        match ty {
            Type::Erased(_, i) => s.param = *i,
            Type::Optional { inner, .. } => return Self::of_type(inner),
            Type::Union(ms, _) | Type::Intersection(ms, _) => {
                let all = ms.iter().fold(s, |s, m| s.or(Self::of_type(m)));
                let one = !matches!(ty, Type::Union(..)) || classes_written_beside(ms).is_empty();
                return if one { all } else { all.asked() };
            }
            Type::Tuple(ms, ..) => s.tuple = ms.iter().map(Self::of_type).collect(),
            Type::FixedList { elem, .. } => s.elem = Some(Box::new(Self::of_type(elem))),
            Type::Named { name, args, .. } => match (name.as_str(), args.last()) {
                ("decimal", _) => s.dec = true,
                ("List" | "Map", Some(e)) => s.elem = Some(Box::new(Self::of_type(e))),
                (_, Some(_)) => {
                    s.args = args.iter().map(Self::of_type).collect();
                    s.of = Some(name.clone());
                }
                _ => {}
            },
            Type::Function { .. } | Type::Infer(_) => {}
        }
        s
    }
}

fn zip_longest(a: Vec<EqShape>, b: Vec<EqShape>) -> Vec<EqShape> {
    let n = a.len().max(b.len());
    let (mut a, mut b) = (a.into_iter(), b.into_iter());
    (0..n)
        .map(|_| {
            a.next()
                .unwrap_or_default()
                .or(b.next().unwrap_or_default())
        })
        .collect()
}

/// The fields `members` declare, written, hooked or promoted from a constructor parameter, with `shape` of
/// their types.
fn member_shapes<S>(members: &[ClassMember], shape: impl Fn(&Type) -> S) -> Vec<(String, S)> {
    let mut out = Vec::new();
    for m in members {
        match m {
            // A hook may keep a value of its own, stored under its name.
            ClassMember::Field { ty, name, .. } | ClassMember::Hook { ty, name, .. } => {
                out.push((name.clone(), shape(ty)))
            }
            ClassMember::Constructor { params, .. } => out.extend(
                params
                    .iter()
                    .filter(|p| p.modifiers.iter().any(Modifier::is_member_visibility))
                    .map(|p| (p.name.clone(), shape(&p.ty))),
            ),
            ClassMember::Method(_) => {}
        }
    }
    out
}

/// The own fields of every class, trait and enum variant of the program whose `shape` is worth
/// `keep`ing.
pub(super) fn field_table<S>(
    program: &Program,
    shape: impl Fn(&Type) -> S,
    keep: impl Fn(&S) -> bool,
) -> FieldTable<S> {
    let mut out = FieldTable::new();
    let mut add = |ty: &str, variant: Option<&str>, fields: Vec<(String, S)>| {
        let held: Vec<_> = fields.into_iter().filter(|(_, s)| keep(s)).collect();
        if !held.is_empty() {
            out.insert((ty.to_string(), variant.map(str::to_string)), held);
        }
    };
    for item in &program.items {
        match item {
            Item::Class(c) if !c.foreign => add(&c.name, None, member_shapes(&c.members, &shape)),
            Item::Trait(t) => add(&t.name, None, member_shapes(&t.members, &shape)),
            Item::Enum(e) => {
                for v in &e.variants {
                    let payload = v.fields.iter();
                    let shapes = payload.map(|p| (p.name.clone(), shape(&p.ty)));
                    add(&e.name, Some(&v.name), shapes.collect());
                }
            }
            _ => {}
        }
    }
    out
}

/// The fields that hold a decimal or a value of a type parameter.
pub(super) fn eq_fields(program: &Program) -> EqFields {
    field_table(program, EqShape::of_type, |s| !s.is_plain())
}

impl Transpiler {
    /// The PHP literal of `s`.
    pub(super) fn eq_shape_php(&self, s: &EqShape) -> String {
        if s.is_plain() {
            return "0".to_string();
        }
        if let Some(i) = s.param {
            return format!("['p' => {i}]");
        }
        let list = |xs: &[EqShape]| {
            let xs: Vec<String> = xs.iter().map(|x| self.eq_shape_php(x)).collect();
            format!("[{}]", xs.join(", "))
        };
        let mut parts = Vec::new();
        if s.dec {
            parts.push("'s' => 1".to_string());
        }
        if let Some(e) = s.elem.as_ref().filter(|e| !e.is_plain()) {
            parts.push(format!("'e' => {}", self.eq_shape_php(e)));
        }
        if !s.tuple.iter().all(EqShape::is_plain) {
            parts.push(format!("'t' => {}", list(&s.tuple)));
        }
        let of = s.of.as_ref();
        let own = of.is_none_or(|n| {
            !self.silent_types.contains(n) && (self.classes.contains(n) || self.enums.contains(n))
        });
        if own && !s.args.iter().all(EqShape::is_plain) {
            parts.push(format!("'g' => {}", list(&s.args)));
        }
        match parts.as_slice() {
            [] => "0".to_string(),
            [one] if s.dec => one.replace("'s' => ", ""),
            _ => format!("[{}]", parts.join(", ")),
        }
    }

    /// The body of `__phorj_eq_fields`: one row per class and variant with a field that can hold a
    /// decimal.
    pub(super) fn eq_fields_php(&self) -> String {
        self.field_rows(&self.eq_fields, |s, owner, class| {
            self.eq_shape_php(&s.renumbered(&self.param_of(owner, class)))
        })
    }

    /// The place in the type parameters of `class` of each of its parent `owner`: the one of its name
    /// (`checker/heir_bounds.rs`), if it and every class between declare it.
    pub(super) fn param_of<'a>(
        &'a self,
        owner: &'a str,
        class: &'a str,
    ) -> impl Fn(usize) -> Option<usize> + 'a {
        let params = |c: &str| self.class_params.get(c).map_or(&[][..], Vec::as_slice);
        let from = params(owner);
        let mut ways = HashMap::new();
        if owner != class && !from.is_empty() {
            self.reaches(class, owner, &mut ways);
        }
        let between: Vec<&str> = ways.iter().filter(|w| *w.1).map(|w| *w.0).collect();
        let place = |p: &String| match between.iter().all(|c| params(c).contains(p)) {
            true => params(class).iter().position(|own| own == p),
            false => None,
        };
        let places: Vec<Option<usize>> = from.iter().map(place).collect();
        move |at| match owner == class {
            true => Some(at),
            false => places.get(at).copied().flatten(),
        }
    }

    /// Whether `class` is `owner` or extends it; `ways` gets the answer for each class on the way up.
    fn reaches<'a>(
        &'a self,
        class: &'a str,
        owner: &str,
        ways: &mut HashMap<&'a str, bool>,
    ) -> bool {
        if class == owner {
            return true;
        }
        if let Some(&known) = ways.get(class) {
            return known;
        }
        ways.insert(class, false); // ends a cycle
        let mut any = false;
        for parent in self.class_parents.get(class).into_iter().flatten() {
            any |= self.reaches(parent, owner, ways);
        }
        ways.insert(class, any);
        any
    }

    /// The name PHP's `get_class` gives an instance of `name`, whose own segment PHP spells `leaf`.
    pub(super) fn runtime_class(&self, name: &str, leaf: String) -> String {
        let ns = &name[..name.len() - last_segment(name).len()];
        let ns = if ns.is_empty() && self.namespaced {
            "Main\\"
        } else {
            ns
        };
        escapes::php_escape(&format!("{ns}{leaf}"))
    }

    /// One PHP array entry per class and variant that `table` has a field of, keyed by the name PHP's
    /// `get_class` gives; `text` writes a shape.
    pub(super) fn field_rows<S>(
        &self,
        table: &FieldTable<S>,
        text: impl Fn(&S, &str, &str) -> String,
    ) -> String {
        let mut rows = Vec::new();
        let mut row = |class: String, fields: BTreeMap<&str, String>| {
            if !fields.is_empty() {
                let fields = fields.iter();
                let cols = fields.map(|(n, s)| format!("'{n}' => {s}"));
                let cols: Vec<String> = cols.collect();
                rows.push(format!("'{class}' => [{}]", cols.join(", ")));
            }
        };
        for class in self.classes.iter().collect::<BTreeSet<_>>() {
            let (mut fields, mut seen, mut todo) = (BTreeMap::new(), HashSet::new(), vec![class]);
            // A class holds its parents' and its traits' fields too; its own come first.
            while let Some(t) = todo.pop() {
                if !seen.insert(t) {
                    continue;
                }
                for (n, s) in table.get(&(t.clone(), None)).into_iter().flatten() {
                    let shape = || text(s, t, class);
                    fields.entry(n.as_str()).or_insert_with(shape);
                }
                let parents = self.class_parents.get(t).into_iter().flatten();
                todo.extend(parents.chain(self.method_supers.get(t).into_iter().flatten()));
            }
            row(
                self.runtime_class(class, names::php_class_decl(class)),
                fields,
            );
        }
        for ((en, variant), fields) in table {
            if let Some(v) = variant {
                let fields = fields.iter().map(|(n, s)| (n.as_str(), text(s, en, en)));
                let fields = fields.collect();
                row(
                    self.runtime_class(en, php_scoped_variant_name(en, v)),
                    fields,
                );
            }
        }
        rows.join(", ")
    }

    /// Whether any value the program can compare holds a decimal the helper has to be told about.
    pub(super) fn eq_knows_decimals(&self) -> bool {
        self.gates.uses_eq_shapes
            || !self.equal_held.is_empty()
            || self
                .eq_fields
                .values()
                .flatten()
                .any(|(_, s)| s.has_decimal())
    }
}

impl EqShape {
    /// The same with each type parameter at the place `to` gives it; one without a place holds no decimal
    /// (the checker refuses the program where it may: DEC-913).
    fn renumbered(&self, to: &dyn Fn(usize) -> Option<usize>) -> EqShape {
        let all = |xs: &[EqShape]| xs.iter().map(|x| x.renumbered(to)).collect();
        EqShape {
            dec: self.dec,
            param: self.param.and_then(to),
            elem: self.elem.as_ref().map(|e| Box::new(e.renumbered(to))),
            tuple: all(&self.tuple),
            args: all(&self.args),
            of: self.of.clone(),
            beside: self.beside,
        }
    }

    pub(super) fn has_decimal(&self) -> bool {
        self.dec
            || self.elem.as_ref().is_some_and(|e| e.has_decimal())
            || self
                .tuple
                .iter()
                .chain(&self.args)
                .any(EqShape::has_decimal)
    }
}
