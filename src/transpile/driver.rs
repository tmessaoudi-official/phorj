//! Transpiler driver: the public [`emit`] entry point + the `decomposed_classes` pre-pass it seeds
//! the `Transpiler` with. Split out of `transpile/mod.rs` (M-Decomp) to keep the root under the
//! file-size cap; the `Transpiler` struct + `Transpiler::new` and the emit methods live in sibling
//! modules and are reached here via `use super::*`. Pure code movement — no emit-logic change.

use super::*;

/// Transpile a parsed program to PHP source, or a `transpile error: …` for an unsupported construct.
///
/// Carries no doc comments — see [`emit_with_source`] for the doc-bearing form. Kept so callers that
/// hold only a `Program` (the benchmark path) are unchanged.
pub fn emit(program: &Program, reified: &crate::checker::Reified) -> Result<String, String> {
    emit_with_source(program, None, reified)
}

/// [`emit`] plus the ORIGINAL phorj source, which lets `/** … */` doc comments be re-emitted as PHP
/// docblocks (DEC-419). Comments are not AST nodes, so the source text is the only channel; passing
/// `None` is exactly [`emit`]. `reified` is the checker's side-table for the SAME program
/// (`cli::check_and_expand_reified`): the operand types it proved (GENERIC-NARROW-PHP-CHECKED-ARITH).
pub fn emit_with_source(
    program: &Program,
    src: Option<&str>,
    reified: &crate::checker::Reified,
) -> Result<String, String> {
    let program = &*threaded(program, reified)?;
    let mut t = seeded(program, reified);
    t.src = src.map(str::to_string);
    t.emit_program(program)?;
    Ok(t.out)
}

/// `program` with the witnesses the checker found threaded into it.
pub(super) fn threaded<'a>(
    program: &'a Program,
    reified: &crate::checker::Reified,
) -> Result<std::borrow::Cow<'a, Program>, String> {
    collisions::check_variant_collisions(program)?;
    let ordered = crate::checker::thread_order_witnesses(program, &reified.order, &reified.heirs)?;
    let keyed = crate::checker::thread_key_witnesses(ordered, &reified.keys, &reified.heirs)?;
    let dumps = &reified.dumps;
    let fields = match dumps.on {
        true => runtime_php_debug::dump_fields(program, &dumps.silent),
        false => Default::default(),
    };
    let fields = fields.into_iter();
    let fields =
        fields.flat_map(|((of, _), all)| all.into_iter().map(move |(_, s)| (of.clone(), s)));
    let fields: Vec<_> = fields.collect();
    let (keys, heirs) = (&reified.keys, &reified.heirs);
    let dumped =
        crate::checker::thread_dump_shapes(keyed, (dumps, &reified.equal), keys, heirs, &fields)?;
    crate::checker::equal::thread_equal_shapes(dumped, &reified.equal, dumps, keys, heirs)
}

/// A transpiler that knows `program`, whether it writes one file or several.
pub(super) fn seeded(program: &Program, reified: &crate::checker::Reified) -> Transpiler {
    let mut t = Transpiler::new();
    t.gates.uses_dec_cmp = reified.order.orders_a_decimal();
    t.reified_kinds = kinds_reified::reified_kinds(reified);
    t.held_empties = empty_value::held_empties(reified);
    t.safe_voids.clone_from(&reified.safe_voids);
    t.void_callbacks.clone_from(&reified.void_callbacks);
    t.seed_dumps(program, reified);
    t.seed_equal(program, reified);
    t.class_implements = crate::ast::instanceof_table(program);
    t.class_tables = crate::native::ClassTables::from_program(program);
    t.library_http = program.has_library_class("Http");
    t.seed_consts(program);
    t.composition.static_owners = crate::ast::static_field_owners(program);
    t.seed_init_sets(program);
    t.decomposed = decomposed_classes(program);
    t.type_leaves = names::type_leaves(program);
    t.seed_hook_traits(program);
    t.seed_wide_params(program);
    t.collect(program);
    t.collect_keyed_calls(program);
    t
}

/// The set of classes that must lower to the interface+trait decomposition (M-RT S6b): every
/// transitive ancestor of any multi-parent (`extends A, B`) class. A multi-parent class itself is
/// emitted as a class that `implements`+`use`s (see [`Transpiler::emit_multi_class`]) and is *not*
/// in this set, unless it is also an ancestor of another multi-parent class.
pub(super) fn decomposed_classes(program: &Program) -> BTreeSet<String> {
    let parents: HashMap<&str, &[String]> = program
        .items
        .iter()
        .filter_map(|it| match it {
            Item::Class(c) => Some((c.name.as_str(), c.extends.as_slice())),
            _ => None,
        })
        .collect();
    let mut out: BTreeSet<String> = BTreeSet::new();
    // Seed: the direct parents of every multi-parent class; then close upward over `extends`.
    let mut queue: Vec<String> = Vec::new();
    for it in &program.items {
        if let Item::Class(c) = it {
            if c.extends.len() >= 2 {
                queue.extend(c.extends.iter().cloned());
            }
        }
    }
    while let Some(name) = queue.pop() {
        if !out.insert(name.clone()) {
            continue;
        }
        if let Some(ps) = parents.get(name.as_str()) {
            queue.extend(ps.iter().cloned());
        }
    }
    out
}
