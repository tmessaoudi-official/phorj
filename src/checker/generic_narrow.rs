//! The type a value narrows to when a type test names a generic class (`Box b =>`, `x as Box`,
//! `x instanceof Box`). The test carries no type arguments at run time, so they come from the
//! value's static type (GENERIC-NARROW-ERASED-ARGS-UNCHECKED). They are kept only when every member
//! of that type that could hold a `Box` instance is `Box` itself with one and the same argument
//! list: `Box<string> | Other` and `Box<string>?` narrow to `Box<string>`. Any member that could hold
//! a `Box` of other arguments (a second `Box<…>`, a subclass of `Box`, an interface or class that
//! some subclass of `Box` also is, a type parameter, an erased type) keeps them erased to the poison
//! `Ty::Unknown` (DEC-667 (a), built 2026-12-19): a use that needs the type is refused, and binding
//! it with `var` or comparing two such values stays allowed. Printing it is refused too, PENDING DEC-773
//! (the legs disagree on a list or a `#[ToString]` object). A generic interface is no different: with its
//! own `T` left in it, a `T` of the code around took its values.

use super::*;

impl Checker {
    /// `type_name` as a narrowing of a value of static type `from`: the arguments `from` gives it
    /// when that is sound (above), else erased arguments. One that is not generic gets none.
    pub(super) fn narrowed_class_ty(&mut self, type_name: &str, from: &Ty) -> Ty {
        let interface = self.interfaces.get(type_name).map(|i| &i.type_params);
        let class = self.classes.get(type_name).map(|c| &c.type_params);
        let arity = class.or(interface).map_or(0, Vec::len);
        if arity == 0 {
            return Ty::Named(type_name.to_string(), Vec::new());
        }
        let mut found = Found::default();
        self.collect_args(type_name, arity, from, &mut found);
        let args = match found.args.split_first() {
            Some((first, rest)) if !found.erase && rest.iter().all(|a| a == first) => first.clone(),
            _ => {
                self.record_narrowed(type_name);
                vec![Ty::Unknown; arity]
            }
        };
        Ty::Named(type_name.to_string(), args)
    }

    /// Walk `ty`'s members: record each `type_name<args>` and flag every member that could hold an
    /// instance of `type_name` with other arguments.
    fn collect_args(&self, type_name: &str, arity: usize, ty: &Ty, out: &mut Found) {
        match ty {
            Ty::Named(n, args) if n == type_name => {
                if args.len() == arity {
                    out.args.push(args.clone());
                } else {
                    out.erase = true;
                }
            }
            // A class that says what it implements the interface with. A subclass of `type_name`, or a type
            // that some class is besides being a `type_name` (its supertypes included): the arguments of
            // that instance are unknown.
            Ty::Named(n, own) => {
                let said = self.iface_args_of(n, own, type_name);
                if let Some(args) = said.filter(|args| args.len() == arity) {
                    out.args.push(args);
                } else if self
                    .classes
                    .keys()
                    .any(|c| self.is_subtype(c, type_name) && self.is_subtype(c, n))
                {
                    out.erase = true;
                }
            }
            Ty::Union(ms) => {
                for m in ms {
                    self.collect_args(type_name, arity, m, out);
                }
            }
            Ty::Optional(inner) => self.collect_args(type_name, arity, inner, out),
            // Every member of an intersection describes the same value: one that names
            // `type_name` fixes its arguments; otherwise stay erased.
            Ty::Intersection(ms) => {
                let named: Vec<&Vec<Ty>> = ms
                    .iter()
                    .filter_map(|m| match m {
                        Ty::Named(n, args) if n == type_name && args.len() == arity => Some(args),
                        _ => None,
                    })
                    .collect();
                match named.split_first() {
                    Some((first, rest)) if rest.iter().all(|a| a == first) => {
                        out.args.push((*first).clone());
                    }
                    _ => out.erase = true,
                }
            }
            // A type parameter or an erased type can hold any instance.
            Ty::Param(_) | Ty::Error => out.erase = true,
            // Primitives, collections, tuples, functions and `null` never hold a class instance.
            _ => {}
        }
    }
}

#[derive(Default)]
struct Found {
    args: Vec<Vec<Ty>>,
    erase: bool,
}
