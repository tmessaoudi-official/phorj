//! PHP transpiler — function emission: free functions, methods, overload sets.

use super::*;

impl Transpiler {
    pub(super) fn emit_function(
        &mut self,
        f: &FunctionDecl,
        is_method: bool,
    ) -> Result<(), String> {
        self.emit_function_named(f, is_method, None)
    }

    /// Emit a function/method, optionally under an overridden name (M-RT overloading emits each
    /// overload's body under a mangled `<name>__ovl_<signature>` name; the dispatcher takes the original).
    pub(super) fn emit_function_named(
        &mut self,
        f: &FunctionDecl,
        is_method: bool,
        name_override: Option<&str>,
    ) -> Result<(), String> {
        // `#[UncheckedOverflow]` (Core.Runtime.Integer.UncheckedOverflow, §14 LADDER): two's-complement wrapping int arithmetic has NO
        // faithful PHP target — PHP silently promotes an overflowing int to float, which would make the
        // transpiled program behave differently than the VM/interpreter (breaking the byte-identity
        // spine). So an `#[UncheckedOverflow]` function is a HARD transpile error (never a silent checked/float
        // lowering); such a program is quarantined from the PHP oracle, exactly like `spawn`.
        if f.attrs.iter().any(|a| a.is_unchecked_overflow()) {
            return Err(format!(
                "E-TRANSPILE-UNCHECKED: `#[UncheckedOverflow]` function `{}` uses wrapping integer arithmetic, which has no PHP equivalent (PHP overflows int→float) — it runs on the Phorj VM/interpreter only",
                f.name
            ));
        }
        // An overload set's member is never overridden by name, its dispatcher is.
        let owner = self
            .cur_class
            .as_deref()
            .filter(|_| is_method && name_override.is_none());
        let params = self.method_params(owner, f);
        let ret = self.php_method_ret(owner, &f.name, &f.ret);
        // In namespaced mode a top-level function is declared inside its `namespace` block, so emit
        // only its trailing segment (`Acme\Util\compute` ⇒ `compute`). Methods keep their name.
        // DEC-420: a FREE function whose name is a PHP builtin is emitted mangled, in BOTH modes, and
        // every call site routes through the same helper so the two cannot disagree.
        let mangled;
        let disp = match name_override {
            Some(n) => n,
            None if !is_method => {
                let base = if self.namespaced {
                    last_segment(&f.name)
                } else {
                    &f.name
                };
                mangled = php_free_fn_name(base);
                &mangled
            }
            None => &f.name,
        };
        // Batch-1 D: a `static` method must be emitted `static` in PHP, else a class-static entry call
        // (`App::main()`) is a "non-static method called statically" fatal. Safe for every static
        // method: the checker forbids `this` inside one (`E-STATIC-THIS`), and PHP still permits an
        // instance-style call (`$m->staticMethod()`), so the existing `m.square(5)` pattern is unaffected.
        let static_prefix = if is_method && f.modifiers.contains(&Modifier::Static) {
            "static "
        } else {
            ""
        };
        // A method keeps its `private` or `protected` keyword in PHP (`method_vis.rs`); public and
        // unmarked methods stay bare, as they always were.
        let vis_prefix = if is_method {
            self.method_vis_prefix(f)
        } else {
            ""
        };
        // DEC-437: re-emit the declaration's `#[…]` attributes. An OVERLOAD set emits one body per
        // member under a mangled name, so each carries its own attributes — which is faithful: the
        // attributes were written on that declaration.
        let attrs = self.attr_lines(&f.attrs);
        self.out.push_str(&attrs);
        self.line(&format!(
            "{}{}function {}({}){} {{",
            vis_prefix,
            static_prefix,
            disp,
            params.join(", "),
            self.ret_suffix(&ret)
        ));
        self.indent += 1;
        self.push_scope();
        for p in &f.params {
            self.declare(&p.name);
            // T6: a typed param is a known operand kind for native-operator specialization.
            self.declare_kind(&p.name, kind_of_type(&p.ty));
        }
        let outer = self.begin_body(&ret);
        for s in &f.body {
            self.emit_stmt(s)?;
        }
        self.end_body(&ret, &f.body, outer);
        self.pop_scope();
        self.indent -= 1;
        self.line("}");
        Ok(())
    }

    /// Emit one free function, grouping M-RT overloads: a name declared more than once in `items`
    /// becomes a single overload set (emitted once, on first occurrence); a unique name emits
    /// directly. `emitted` guards against re-emitting a set as later overloads are walked.
    pub(super) fn emit_free_fn(
        &mut self,
        items: &[Item],
        f: &FunctionDecl,
        emitted: &mut HashSet<String>,
    ) -> Result<(), String> {
        let group: Vec<&FunctionDecl> = items
            .iter()
            .filter_map(|it| match it {
                Item::Function(g) if g.name == f.name => Some(g),
                _ => None,
            })
            .collect();
        if group.len() > 1 {
            if emitted.insert(f.name.clone()) {
                self.emit_overload_set(&f.name, &group, false)?;
            }
            Ok(())
        } else {
            self.emit_function(f, false)
        }
    }

    /// Emit an overloaded free-function / method set (M-RT dynamic dispatch): each overload's body
    /// under a mangled `<leaf>__ovl_<signature>` name (`overload_names`), then one dispatcher under the original name that
    /// selects on the runtime argument types (`is_int`/`is_string`/`instanceof`), branches ordered
    /// most-specific-first — so the emitted PHP picks the same body the backends' `select_overload`
    /// does for every resolvable call, and an *ambiguous* call faults on every leg. Overloads that erase to the same PHP test — `string`/`bytes`, or `List`/`Map`/`Set`,
    /// all of which become PHP `string`/`array` — likewise cannot be told apart in PHP; KNOWN_ISSUES.)
    pub(super) fn emit_overload_set(
        &mut self,
        name: &str,
        ovls: &[&FunctionDecl],
        is_method: bool,
    ) -> Result<(), String> {
        let leaf = last_segment(name).to_string();
        let owner = if is_method {
            self.cur_class.clone()
        } else {
            None
        };
        let names = super::overload_names::member_names(&leaf, owner.as_deref(), ovls);
        for (f, mangled) in ovls.iter().zip(&names) {
            self.emit_function_named(f, is_method, Some(mangled))?;
        }
        let kinds: Vec<Vec<ParamKind>> = ovls
            .iter()
            .map(|f| {
                f.params
                    .iter()
                    .map(|p| crate::dispatch::param_kind(&p.ty))
                    .collect()
            })
            .collect();
        // OVERLOAD-DISPATCH-ORDER: every overload is tested before the ones it is more specific than.
        // A stable sort over this partial order (incomparable pairs `Equal`) compares neighbours only,
        // so an unrelated `f(X)` between `f(B)` and `f(A)` left `f(B)` first for `A extends B`.
        let n = ovls.len();
        let edges: Vec<(usize, usize)> = (0..n)
            .flat_map(|a| (0..n).map(move |b| (a, b)))
            .filter(|&(a, b)| {
                a != b && crate::dispatch::dominates(&kinds[a], &kinds[b], &self.class_implements)
            })
            .collect();
        let order = super::decl_order::stable_topo_order(n, &edges, |i| i);
        // DEC-420: a free dispatcher is named like any free function (the bodies are `…__ovl_<sig>`).
        let disp = if is_method {
            name.to_string()
        } else if self.namespaced {
            php_free_fn_name(&leaf)
        } else {
            php_free_fn_name(name)
        };
        // Statics-B: a static overload set's dispatcher must itself be `static` (so `Class::m(args)`
        // is not a "non-static method called statically" fatal), and its branches call the mangled
        // bodies through `self::` rather than `$this->`. All overloads agree on static-ness
        // (`E-OVERLOAD-STATIC-MIX`), so the first is representative. Non-method (free) overloads are
        // never static.
        let is_static = is_method && ovls[0].modifiers.contains(&Modifier::Static);
        let static_prefix = if is_static { "static " } else { "" };
        let ret = self.method_ret(owner.as_deref(), ovls[0]);
        // The dispatcher takes the widest keyword of its members (`method_vis.rs`).
        let vis_prefix = if is_method {
            ovls.iter()
                .map(|f| self.method_vis_prefix(f))
                .min_by_key(|p| match *p {
                    "" => 0,
                    "protected " => 1,
                    _ => 2,
                })
                .unwrap_or("")
        } else {
            ""
        };
        self.line(&format!(
            "{vis_prefix}{static_prefix}function {disp}(...$args){ret} {{"
        ));
        self.indent += 1;
        // AMBIGUOUS-OVERLOAD-PHP-RUNS-FIRST: a branch fires only when its overload is the unique
        // most-specific match, the rule `select_overload` applies on the native legs. Overload `i`
        // wins iff it matches and every other matching overload `j` is strictly less specific, so
        // each `j` that `i` does not strictly dominate is excluded with `!test_j` (skipped when the
        // two tests can never both hold). A call that matched some overload but no branch then
        // faults as ambiguous, as the native legs do.
        let tests: Vec<String> = kinds.iter().map(|k| self.overload_branch_test(k)).collect();
        for &i in &order {
            let mut test = tests[i].clone();
            for j in 0..n {
                let strict =
                    crate::dispatch::dominates(&kinds[i], &kinds[j], &self.class_implements);
                if j != i && !strict && !crate::dispatch::php_tests_disjoint(&kinds[i], &kinds[j]) {
                    test = format!("{test} && !({})", tests[j]);
                }
            }
            let mangled = &names[i];
            // PARENT-OVERLOAD-CALL: a method dispatcher calls its OWN class's members through `self::`
            // (non-virtual, `$this` kept). A subclass that redeclares the set has its own dispatcher,
            // so a virtual call still reaches it; `parent::m()` lands in the parent's dispatcher and
            // must run the parent's member, where `$this->m__ovl_…` re-entered the subclass's.
            let target = if is_method {
                format!("self::{mangled}")
            } else {
                mangled.clone()
            };
            // PHP refuses `return <expression>` where the declared type is `void`.
            let run = if ret == ": void" {
                format!("{target}(...$args); return;")
            } else {
                format!("return {target}(...$args);")
            };
            self.line(&format!("if ({test}) {{ {run} }}"));
        }
        let any = tests
            .iter()
            .map(|t| format!("({t})"))
            .collect::<Vec<_>>()
            .join(" || ");
        self.line(&format!(
            "if ({any}) {{ throw new \\Error(\"ambiguous overloaded call to {leaf}\"); }}"
        ));
        self.line(&format!(
            "throw new \\Error(\"no matching overload for {leaf}\");"
        ));
        self.indent -= 1;
        self.line("}");
        Ok(())
    }

    /// The PHP boolean test that an argument tuple matches one overload's parameter kinds (M-RT).
    pub(super) fn overload_branch_test(&self, kinds: &[ParamKind]) -> String {
        let mut conds = vec![format!("count($args) === {}", kinds.len())];
        for (k, kind) in kinds.iter().enumerate() {
            conds.push(self.kind_test(kind, &format!("$args[{k}]")));
        }
        conds.join(" && ")
    }

    /// The PHP test that one argument `a` matches one parameter kind.
    fn kind_test(&self, kind: &ParamKind, a: &str) -> String {
        match kind {
            ParamKind::Int => format!("is_int({a})"),
            ParamKind::Float => format!("is_float({a})"),
            ParamKind::Bool => format!("is_bool({a})"),
            // `bytes` and `decimal` erase to a PHP string, so they share `string`'s test
            // (indistinguishable; `E-OVERLOAD-ERASE` keeps any two of them out of one set).
            ParamKind::Str | ParamKind::Bytes | ParamKind::Decimal => format!("is_string({a})"),
            // `List` and `Map` both erase to a PHP array (indistinguishable); a `Set` is a class.
            ParamKind::List | ParamKind::Map => format!("is_array({a})"),
            ParamKind::Set => format!("({a} instanceof \\__PhorjSet)"),
            ParamKind::Fn => format!("({a} instanceof \\Closure)"),
            ParamKind::Named(n) if n == "empty" => {
                format!("({a} instanceof {})", self.empty_type_php())
            }
            ParamKind::Named(n) => {
                // The same PHP type every other type position names: `Error` is `\Throwable`, a class
                // decomposed for multiple inheritance is its companion interface.
                let ty = self.type_pos_ref(n);
                format!("({a} instanceof {ty})")
            }
            ParamKind::Null => format!("is_null({a})"),
            ParamKind::OneOf(ks) => {
                let ts: Vec<String> = ks.iter().map(|k| self.kind_test(k, a)).collect();
                format!("({})", ts.join(" || "))
            }
            ParamKind::Any => "true".to_string(),
        }
    }
}
