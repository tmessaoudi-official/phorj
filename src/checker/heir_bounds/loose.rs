//! Members reached where nothing says what a parent's type parameter is, and no call can say it.
//!
//! `interface Some extends Put {}` drops the `T` of `Put<T>`, so `some.put(1.5d)` passes a value of a type
//! the method behind it is not told (DEC-914). So does a call through a class that dropped it, where a method
//! that takes any type stands in. Both engines look at the value; PHP has one string for a `decimal`, `bytes`
//! and text, and one int for the map keys `"7"` and `7`. A program with such a member, such values, and a
//! comparison or a dump that may meet them is no PHP program.

use super::{written, HeirFacts};
use crate::checker::dropped_params::{declared_name, dropped_in};
use crate::checker::dump_witness::Dumped;
use crate::checker::*;

/// The method that is so, and whether the program has values PHP holds as others.
#[derive(Debug, Default, Clone)]
pub struct Loose {
    method: Option<String>,
    lossy: bool,
}

impl Checker {
    /// Note that `owner`'s `method` is reached so, where its signature there is of `types`.
    pub(in crate::checker) fn note_loose<'t>(
        &mut self,
        owner: &str,
        method: &str,
        mut types: impl Iterator<Item = &'t Ty>,
    ) {
        if types.any(|t| dropped_in(t).is_some()) {
            let name = format!("{owner}.{method}");
            let known = &mut self.reified_operands.heirs.loose.method;
            if known.as_ref().is_none_or(|old| name < *old) {
                *known = Some(name);
            }
        }
    }

    /// Note that the program has a value of type `ty`.
    pub(in crate::checker) fn note_lossy(&mut self, ty: &Ty) {
        let loose = &mut self.reified_operands.heirs.loose;
        if loose.method.is_some() && !loose.lossy {
            loose.lossy = ty.any(&|t| matches!(t, Ty::Decimal | Ty::Bytes | Ty::Map(..)));
        }
    }

    /// What a parameter of type `have` takes for the type parameter `p` where it is given a `want`.
    pub(in crate::checker) fn given_to(&self, p: &str, have: &Ty, want: &Ty) -> Option<Ty> {
        let mut theta = HashMap::new();
        self.unify(have, want, &mut theta);
        theta.remove(p)
    }

    /// The first interface on the way from `iface` up that does not declare the type parameter its method `m`
    /// is written with.
    pub(in crate::checker) fn dropping_iface(&self, iface: &str, m: &str) -> Option<String> {
        let dropped = |i: &str| {
            let methods = self.iface_flat_methods(i).into_iter();
            let mut of = methods.filter(|(name, _)| name == m);
            of.any(|(_, (params, ret))| {
                params.iter().chain([&ret]).any(|t| dropped_in(t).is_some())
            })
        };
        if !dropped(iface) {
            return None;
        }
        let mut at = iface.to_string();
        let mut seen = HashSet::new();
        while seen.insert(at.clone()) {
            let above = self.interfaces.get(&at).into_iter();
            let Some(up) = above.flat_map(|i| &i.extends).find(|up| dropped(up)) else {
                break;
            };
            at.clone_from(up);
        }
        Some(at)
    }

    /// Refuse `class`'s `method`, one of `have`, for what `iface` declares with the parameters `want`, where
    /// those drop a type parameter and the method asks a bound of it: a call through the interface checks none.
    pub(in crate::checker) fn check_loose_bounds(
        &mut self,
        class: &str,
        method: &str,
        have: &FnSig,
        (iface, want): (&str, &[Ty]),
        span: Span,
    ) {
        let heirs = self.heir_bounds(class, method);
        let bounds = have.type_param_bounds.iter().chain(&heirs);
        let pairs = || have.params.iter().zip(want);
        let asked = bounds.filter(|(_, b)| !key_carry::is_carried(written(b)));
        let mut asked = asked.filter(|(p, _)| {
            pairs().any(|(h, w)| {
                let given = self.given_to(p, h, w);
                given.is_some_and(|t| dropped_in(&t).is_some())
            })
        });
        let Some((p, bound)) = asked.next().cloned() else {
            return;
        };
        let (p, bound) = (declared_name(&p), written(&bound));
        let at = self.dropping_iface(iface, method);
        let at = at.unwrap_or_else(|| iface.to_string());
        self.err_coded(
            span,
            format!(
                "class `{class}` method `{method}` asks `{p}: {bound}`, and a call through interface `{iface}` \
                 passes any type"
            ),
            "E-IFACE-SIG",
            Some(format!(
                "`{at}` does not declare the type parameter of its parent: declare it there and on the way down, and \
                 give it in `implements`"
            )),
        );
    }
}

/// Refuse the program where one of `met`, what a comparison or a dump is given, may be such a value.
pub(in crate::checker) fn refuse_loose<'a>(
    heirs: &HeirFacts,
    mut met: impl Iterator<Item = &'a Dumped>,
    (lost, code): (&str, &str),
) -> Result<(), String> {
    match &heirs.loose.method {
        Some(method) if heirs.loose.lossy && met.any(Dumped::may_be_anything) => Err(format!(
            "transpile error: {lost}: `{method}` is written with a type parameter of its parent that is not declared \
             there, so PHP is not told what a call passes or gets: declare it on the way down (the program still \
             runs with `phg run`) [{code}]"
        )),
        _ => Ok(()),
    }
}
