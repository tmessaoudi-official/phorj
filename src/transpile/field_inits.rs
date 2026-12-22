//! PHP transpiler — where each class's expression field initializers land in PHP (plan row 4c item 4).
//! The SET is `ast::field_inits`, shared with both native backends; this file decides only which
//! `__construct` carries it, because PHP has no field-initializer expressions and no auto-chaining.

use super::*;

/// The precomputed tables (the member emitter has no `program`).
#[derive(Default)]
pub(super) struct Composition {
    /// `(class, static field) → owning class` (row 4c item 2): `C.f` emits the one slot `Owner::$f`
    /// (for a multi-parent child, `M::$f` would be M's own copy of a decomposed parent's trait static).
    pub(super) static_owners: std::collections::BTreeMap<(String, String), String>,
    /// Each class's initializer set (its traits' then its own) and each trait's own, for the
    /// `__construct` prelude a class or a trait constructor emits (`ast::field_inits`).
    pub(super) init_sets: HashMap<String, Vec<(String, Expr)>>,
    /// Which constants are property defaults instead (DEC-834).
    pub(super) plan: crate::ast::FieldInitPlan,
    /// The user traits: a trait never synthesizes an init-only `__construct` (its user carries them).
    pub(super) trait_names: HashSet<String>,
    /// Every class with no constructor of its own that takes a trait constructor: it never
    /// synthesizes a zero-arg `__construct`, which would override that constructor (routed or not).
    pub(super) trait_ctor_users: HashSet<String>,
    /// The user traits a decomposed or multi-parent class composes: their hooks lower to methods
    /// (`hook_methods.rs`), since PHP refuses one hooked property reached through two traits.
    pub(super) hook_traits: HashSet<String>,
    /// A decomposed class's fields some descendant hooks: declared by composers, not `T<name>`.
    pub(super) hooked_over: HashMap<String, Vec<(String, Type)>>,
    /// `(class, hook)`: a multi-parent class's own get-only hook over such a field (emitted backed).
    pub(super) backed_hooks: HashSet<(String, String)>,
    /// Set while a trait body in that set (or a decomposed `T<name>`) is emitted.
    pub(super) hooks_as_methods: bool,
}

impl Transpiler {
    /// Precompute the initializer sets and the trait-constructor route before any class is emitted
    /// (the member emitter has no `program`).
    pub(super) fn seed_init_sets(&mut self, program: &Program) {
        let plan = crate::ast::FieldInitPlan::new(program);
        for it in &program.items {
            match it {
                Item::Class(c) => {
                    let set = crate::ast::computed_initializers(program, &plan, c);
                    let has_ctor = c
                        .members
                        .iter()
                        .any(|m| matches!(m, ClassMember::Constructor { .. }));
                    // A class with no constructor of its own that takes a trait constructor never
                    // synthesizes a zero-arg `__construct` (it would override that constructor).
                    if !has_ctor && crate::ast::uses_trait_ctor(program, c) {
                        self.composition.trait_ctor_users.insert(c.name.clone());
                    }
                    self.composition.init_sets.insert(c.name.clone(), set);
                }
                Item::Trait(t) => {
                    self.composition.trait_names.insert(t.name.clone());
                    self.composition.init_sets.insert(
                        t.name.clone(),
                        crate::ast::computed_trait_initializers(&plan, t),
                    );
                }
                _ => {}
            }
        }
        self.composition.plan = plan;
        self.seed_init_chain(program); // DEC-575/585/586 (`init_chain.rs`)
    }

    /// The initializer set a class's (or a user trait's real) constructor prelude runs.
    pub(super) fn init_set(&self, c: &ClassDecl) -> Vec<(String, Expr)> {
        self.composition
            .init_sets
            .get(&c.name)
            .cloned()
            .unwrap_or_default()
    }

    /// ` = <constant>` of a property whose initializer applies before any constructor, else nothing.
    pub(super) fn field_default(
        &mut self,
        owner: &str,
        name: &str,
        init: &Option<Expr>,
    ) -> Result<String, String> {
        match init {
            Some(e) if self.composition.plan.is_early(owner, name, e) => {
                Ok(format!(" = {}", self.emit_expr(e)?))
            }
            _ => Ok(String::new()),
        }
    }
}

/// True when the static `cls.field` (declared on the class or a trait it uses) is not publicly
/// writable, so `__phorj_init_statics` must set it from the class's scope (row 4c close panel, safety
/// F6: `C::$c = …` from a global function is a PHP error for a `protected`/`private` static).
pub(super) fn static_is_restricted(program: &Program, cls: &str, field: &str) -> bool {
    let restricted = |members: &[ClassMember]| {
        members.iter().any(|m| {
            matches!(m, ClassMember::Field { name, modifiers, .. }
                if name == field
                    && modifiers.iter().any(|md| matches!(
                        md,
                        Modifier::Private | Modifier::Protected | Modifier::PrivateSet | Modifier::ProtectedSet
                    )))
        })
    };
    program.items.iter().any(|it| match it {
        Item::Class(c) if c.name == cls => {
            restricted(&c.members)
                || c.uses.iter().any(|u| {
                    program.items.iter().any(
                |t| matches!(t, Item::Trait(td) if td.name == u.name && restricted(&td.members)),
            )
                })
        }
        _ => false,
    })
}
