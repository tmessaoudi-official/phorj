//! The overridden side of `variance.rs`: a method whose written return gives way to an override's.

use super::variance::Method;
use super::variance_types::names_of;
use super::*;

impl Transpiler {
    /// The return type the method `name` of the type being emitted (`cur_class`, or an interface)
    /// carries in PHP.
    pub(super) fn php_method_ret(
        &self,
        owner: Option<&str>,
        name: &str,
        ret: &Option<Type>,
    ) -> Option<Type> {
        let Some(owner) = owner else {
            return ret.clone();
        };
        if !self.variance.settled.replace(true) {
            self.settle_rets();
        }
        let key = (owner.to_string(), name.to_string());
        // Another method of an overload set than the one recorded is worked out by itself.
        let recorded = self.variance.sigs.get(&key).is_some_and(|(r, _)| r == ret);
        match self.variance.rets.borrow().get(&key) {
            Some(said) if recorded => said.clone(),
            _ => self.fitting_ret(owner, name, ret),
        }
    }

    fn fitting_ret(&self, owner: &str, name: &str, ret: &Option<Type>) -> Option<Type> {
        self.wide_enough(owner, name, self.checked_ret(owner, name, ret))
    }

    /// Work out what every method returns in PHP. One gives way to those above and below it, so the
    /// ones that name a later type are gone over, up and down in turn, until none changes.
    fn settle_rets(&self) {
        self.variance.rets.borrow_mut().clear();
        let mut all: Vec<&Method> = self.variance.sigs.keys().collect();
        *self.variance.beside.borrow_mut() = all
            .iter()
            .flat_map(|m| {
                let at = self.variance.pos.get(&m.0).copied();
                let pairs = self.checked_pairs(&m.0, &m.1).into_iter();
                pairs.filter_map(move |(site, up)| (at != Some(site)).then_some(up))
            })
            .collect();
        all.sort_by_key(|m| (self.variance.pos.get(&m.0), *m));
        let settle = |m: &Method| {
            let said = self.fitting_ret(&m.0, &m.1, &self.variance.sigs[m].0);
            let before = self
                .variance
                .rets
                .borrow_mut()
                .insert(m.clone(), said.clone());
            before != Some(said)
        };
        all.iter().for_each(|m| {
            settle(m);
        });
        all.retain(|m| {
            let ret = &self.variance.sigs[*m].0;
            let later = |t: &Type| self.names_later(&m.0, t);
            ret.as_ref().is_some_and(later) || self.variance.beside.borrow().contains(*m)
        });
        // Each round only widens, so it ends; the bound is for a set of types that say otherwise.
        for _ in 0..=all.len() {
            all.reverse();
            if all.iter().filter(|m| settle(m)).count() == 0 {
                break;
            }
        }
    }

    /// Whether `t` names a type emitted after `owner`.
    fn names_later(&self, owner: &str, t: &Type) -> bool {
        let at = self.variance.pos.get(owner);
        at.is_some_and(|&at| names_of(t).iter().any(|n| self.is_later(n, at)))
    }

    /// `ret`, what `owner.name` returns in PHP, widened where an override could not be checked against it.
    /// `B::n(): D` over `A::n(): A` and `I::n(): D`, with `D` below `B`: PHP has no `D` yet to compare
    /// with `A`, so `B` says `A` (`checked_ret`), which fits `I` only when `I` says `A` too.
    pub(super) fn wide_enough(&self, owner: &str, name: &str, ret: Option<Type>) -> Option<Type> {
        let at = self.variance.pos.get(owner).copied();
        let later =
            |t: &Type| at.is_some_and(|at| names_of(t).iter().any(|n| self.is_later(n, at)));
        let own = (owner.to_string(), name.to_string());
        let beside = self.variance.beside.borrow().contains(&own);
        let Some(ty) = ret.clone().filter(|t| later(t) || beside) else {
            return ret;
        };
        let seen = |t: &Type| self.emit_type(t) != "mixed";
        let mut wider: Vec<Type> = Vec::new();
        for (class, called) in self.overriders(&own) {
            let pairs = self.checked_pairs(&class, &called);
            if !pairs.iter().any(|(_, up)| *up == own) {
                continue;
            }
            for (site, up) in pairs.iter().filter(|(_, up)| *up != own) {
                let beside = self.said_ret(up).filter(seen);
                wider.extend(beside.filter(|t| self.check_needs_later_type(&ty, t, *site)));
            }
            wider.extend(self.said_ret(&(class, called)).filter(seen));
        }
        wider.retain(|t| self.type_fits(&ty, t) && !self.type_fits(t, &ty));
        if wider.is_empty() {
            return ret;
        }
        self.narrowest(&ty, &wider).or(ret)
    }

    /// What `method` returns in PHP, as far as it is worked out.
    pub(super) fn said_ret(&self, method: &Method) -> Option<Type> {
        if let Some(said) = self.variance.rets.borrow().get(method) {
            return said.clone();
        }
        self.variance.sigs.get(method).and_then(|(r, _)| r.clone())
    }

    /// The methods the types below `own`'s run under its name, the nearest on every way down.
    fn overriders(&self, own: &Method) -> Vec<Method> {
        let mut out: Vec<Method> = Vec::new();
        let mut seen: HashSet<&String> = HashSet::new();
        let below = |t: &String| self.variance.users.get(t).into_iter().flatten();
        let mut stack: Vec<&String> = below(&own.0).collect();
        while let Some(t) = stack.pop() {
            if !seen.insert(t) {
                continue;
            }
            let key = (t.clone(), own.1.clone());
            let origin = self.origins.get().and_then(|o| o.get(&key));
            let runs = match self.variance.renamed.get(&key).or(origin) {
                Some(m) => Some(m.clone()),
                None => self.declares_method(t, &own.1).then(|| key.clone()),
            };
            let is_new = |m: &Method| m != own && !out.contains(m);
            out.extend(runs.filter(is_new));
            if !self.declares_method(t, &own.1) {
                stack.extend(below(t));
            }
        }
        out
    }

    /// The narrowest of `wider`, the types `own` has to fit, or what unrelated ones have in common.
    pub(super) fn narrowest(&self, own: &Type, wider: &[Type]) -> Option<Type> {
        let covered = |i: usize| {
            wider.iter().enumerate().any(|(j, u)| {
                let t = &wider[i];
                i != j && self.type_fits(u, t) && (!self.type_fits(t, u) || j < i)
            })
        };
        let mut least: Vec<Type> = (0..wider.len())
            .filter(|&i| !covered(i))
            .map(|i| wider[i].clone())
            .collect();
        if least.len() == 1 {
            return least.pop();
        }
        self.meet(own, &least)
    }
}
