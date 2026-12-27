//! The walk behind [`super::convert`]: over each function first to learn what its variables hold, until
//! nothing new comes out, then once more to rewrite the places where PHP converts to a string. Total
//! over the PHP tree, with no `_` arm, so a new variant is placed here by the compiler.

use super::kinds::{Declared, Kind};
use super::{of_binary, Doubts, Scope, PHP_FLOAT_FORMAT};
use crate::lift::ast as php;
use php::PhpExpr as E;
use std::collections::BTreeMap;
use std::rc::Rc;

/// Enough rounds for a value to pass through eight variables; what still moves then is unknown.
const ROUNDS: usize = 8;

pub(super) fn program(prog: &mut php::PhpProgram, declared: &Declared, doubts: &mut Doubts) {
    let mut top: Vec<&mut php::PhpStmt> = Vec::new();
    for item in &mut prog.items {
        match item {
            php::PhpItem::Function(f) => {
                let scope = Scope::empty(declared).inner(&f.params);
                block(scope, &mut f.body, doubts);
            }
            php::PhpItem::Class(c) => {
                for m in &mut c.members {
                    match m {
                        php::PhpMember::Method(m) => method(&c.name, m, declared, doubts),
                        php::PhpMember::Prop { .. } | php::PhpMember::Const { .. } => {}
                    }
                }
            }
            php::PhpItem::Enum(e) => {
                for m in &mut e.methods {
                    method(&e.name, m, declared, doubts);
                }
            }
            php::PhpItem::Interface(_) => {}
            php::PhpItem::Stmt(s) => top.push(s),
        }
    }
    // The file's top-level statements share one scope.
    let mut body: Vec<php::PhpStmt> = top.iter().map(|s| (**s).clone()).collect();
    block(Scope::empty(declared), &mut body, doubts);
    for (slot, new) in top.into_iter().zip(body) {
        *slot = new;
    }
}

fn method(class: &str, m: &mut php::PhpMethod, declared: &Declared, doubts: &mut Doubts) {
    let mut scope = Scope::empty(declared);
    scope.class = Some(class.to_string());
    if let Some(body) = &mut m.body {
        block(scope.inner(&m.params), body, doubts);
    }
}

/// Learn, then rewrite, one function body.
fn block(scope: Scope, body: &mut [php::PhpStmt], doubts: &mut Doubts) {
    let known = (*scope.vars.own).clone();
    let mut walk = Walk {
        scope,
        learned: Some(known.clone()),
        doubts,
    };
    for round in 0..=ROUNDS {
        walk.stmts(body);
        let mut now = walk.learned.replace(known.clone()).unwrap_or_default();
        if now == *walk.scope.vars.own {
            break;
        }
        if round == ROUNDS {
            for (name, kind) in &mut now {
                if walk.scope.vars.own.get(name) != Some(kind) {
                    *kind = Kind::Unknown;
                }
            }
        }
        walk.scope.vars.own = Rc::new(now);
    }
    walk.learned = None;
    walk.stmts(body);
}

struct Walk<'a, 'n> {
    scope: Scope<'a>,
    /// What this round has seen the variables hold; `None` once the walk rewrites.
    learned: Option<BTreeMap<String, Kind>>,
    doubts: &'n mut Doubts,
}

impl Walk<'_, '_> {
    fn holds(&mut self, var: &str, kind: Kind) {
        if let Some(learned) = &mut self.learned {
            let old = learned.remove(var).or_else(|| {
                // A closure's write to a name it may have taken from around it.
                let around = self.scope.vars.around.as_deref()?;
                around.get(var).cloned()
            });
            let old = old.unwrap_or(Kind::Never);
            learned.insert(var.to_string(), old.join(kind));
        }
    }

    fn assign(&mut self, target: &E, kind: Kind) {
        match target {
            E::Var(v) => self.holds(v, kind),
            E::AppendSlot(base) | E::Index { base, .. } => {
                // A write into a declared shape leaves the shape as declared. What the base holds may not
                // be learned yet; the next round knows.
                if !matches!(self.scope.kind(base), Kind::Tuple(..) | Kind::Never) {
                    self.assign(base, Kind::Coll(Box::new(kind)));
                }
            }
            _ => {} // a property has the type its class declares
        }
    }

    fn stmts(&mut self, stmts: &mut [php::PhpStmt]) {
        for s in stmts {
            self.stmt(s);
        }
    }

    fn stmt(&mut self, s: &mut php::PhpStmt) {
        use php::PhpStmt as S;
        match s {
            S::Return(e) => e.iter_mut().for_each(|e| self.expr(e)),
            S::Expr(e) | S::Throw(e) => self.expr(e),
            S::If {
                cond,
                then,
                elifs,
                els,
            } => {
                self.expr(cond);
                self.stmts(then);
                for (c, b) in elifs {
                    self.expr(c);
                    self.stmts(b);
                }
                els.iter_mut().for_each(|b| self.stmts(b));
            }
            S::While { cond, body } => {
                self.expr(cond);
                self.stmts(body);
            }
            S::For {
                init,
                cond,
                step,
                body,
            } => {
                for e in [init, cond, step].into_iter().flatten() {
                    self.expr(e);
                }
                self.stmts(body);
            }
            S::Foreach {
                array,
                key,
                value,
                body,
            } => {
                self.expr(array);
                let element = self.scope.kind(array).element();
                if let Some(k) = key {
                    self.holds(k, Kind::Same);
                }
                match value {
                    php::PhpForeachValue::Var(v) => self.holds(v, element),
                    php::PhpForeachValue::Tuple(vs) => self.unpack(vs, &element),
                }
                self.stmts(body);
            }
            S::Echo(es) => {
                for e in es {
                    self.expr(e);
                    self.text(e);
                }
            }
            S::Break | S::Continue => {}
            S::Block(b) => self.stmts(b),
            S::Try {
                body,
                catches,
                finally_block,
            } => {
                self.stmts(body);
                for c in catches {
                    if let Some(v) = &c.var {
                        self.holds(v, Kind::Object("Throwable".into()));
                    }
                    self.stmts(&mut c.body);
                }
                finally_block.iter_mut().for_each(|b| self.stmts(b));
            }
        }
    }

    fn unpack(&mut self, vars: &[String], from: &Kind) {
        for (v, k) in vars.iter().zip(from.positions(vars.len())) {
            self.holds(v, k);
        }
    }

    fn exprs(&mut self, es: &mut [E]) {
        for e in es {
            self.expr(e);
        }
    }

    fn expr(&mut self, e: &mut E) {
        match e {
            E::Int(_)
            | E::Float(_)
            | E::Str(_)
            | E::Bool(_)
            | E::Null
            | E::Var(_)
            | E::Name(_)
            | E::CallableRef(_)
            | E::EmptyColl(_)
            | E::ClassConst { .. }
            | E::StaticProp { .. } => {}
            E::Interp(parts) => {
                for p in parts {
                    match p {
                        php::PhpStrPart::Lit(_) => {}
                        php::PhpStrPart::Expr(x) => {
                            self.expr(x);
                            self.text(x);
                        }
                    }
                }
            }
            E::Array(elems) => {
                for el in elems {
                    el.key.iter_mut().for_each(|k| self.expr(k));
                    self.expr(&mut el.value);
                }
            }
            E::Destructure { binders, value } => {
                self.expr(value);
                let from = self.scope.kind(value);
                self.unpack(binders, &from);
            }
            E::NamedArg { value, .. }
            | E::Spread(value)
            | E::Unary { expr: value, .. }
            | E::AppendSlot(value)
            | E::InstanceOf { value, .. }
            | E::Declared { value, .. }
            | E::IncDec { target: value, .. }
            | E::Member { recv: value, .. }
            | E::Throw(value) => self.expr(value),
            E::Binary { op, left, right } => {
                self.expr(left);
                self.expr(right);
                if *op == php::PhpBinOp::Concat {
                    self.text(left);
                    self.text(right);
                }
            }
            E::Closure { params, body, .. } => {
                // Its assignments are its own: the function around it learns nothing from them.
                if self.learned.is_none() {
                    let mut walk = Walk {
                        scope: self.scope.inner(params),
                        learned: None,
                        doubts: self.doubts,
                    };
                    walk.expr(body);
                }
            }
            E::BlockClosure { params, body, .. } => {
                if self.learned.is_none() {
                    block(self.scope.inner(params), body, self.doubts);
                }
            }
            E::Cast { ty, value } => {
                self.expr(value);
                if ty == "string" {
                    let as_written = value.clone();
                    self.text(value);
                    // PHP's text is a string already; anything else still needs the cast.
                    if *value != as_written {
                        let text = std::mem::replace(&mut **value, E::Null);
                        *e = text;
                    }
                }
            }
            E::Assign { target, value } => {
                self.expr(target);
                self.expr(value);
                let kind = self.scope.kind(value);
                self.assign(target, kind);
            }
            E::CompoundAssign { target, op, value } => {
                self.expr(target);
                self.expr(value);
                let kind = of_binary(*op, self.scope.kind(target), self.scope.kind(value));
                if *op == php::PhpBinOp::Concat {
                    self.text(value);
                }
                self.assign(target, kind);
            }
            E::Ternary { cond, then, els } => {
                self.expr(cond);
                then.iter_mut().for_each(|t| self.expr(t));
                self.expr(els);
            }
            E::Call { callee, args } => {
                self.expr(callee);
                self.exprs(args);
                if let E::Name(n) = &**callee {
                    let n = n.trim_start_matches('\\');
                    self.captures(n, args);
                    self.call_text(n, args);
                }
            }
            E::MethodCall { recv, args, .. } => {
                self.expr(recv);
                self.exprs(args);
            }
            E::StaticCall { args, .. } | E::New { args, .. } => self.exprs(args),
            E::Index { base, index } => {
                self.expr(base);
                self.expr(index);
            }
            E::Match { subject, arms } => {
                self.expr(subject);
                for a in arms {
                    a.conds.iter_mut().for_each(|cs| self.exprs(cs));
                    self.expr(&mut a.body);
                }
            }
        }
    }

    /// `preg_match($re, $s, $m)` fills `$m` with strings.
    fn captures(&mut self, name: &str, args: &[E]) {
        let strings = Kind::Coll(Box::new(Kind::Same));
        match (name, args) {
            ("preg_match", [_, _, E::Var(m), ..]) => self.holds(m, strings),
            ("preg_match_all", [_, _, E::Var(m), ..]) => {
                self.holds(m, Kind::Coll(Box::new(strings)));
            }
            _ => {}
        }
    }

    /// The builtins that convert their arguments as `.` does.
    fn call_text(&mut self, name: &str, args: &mut [E]) {
        match (name, args) {
            ("sprintf", [E::Str(format), values @ ..]) if format != PHP_FLOAT_FORMAT => {
                for v in values {
                    self.text(v);
                }
            }
            ("implode" | "join", [_, parts]) if self.learned.is_none() => {
                let element = self.scope.kind(parts).element();
                let ty = match element {
                    Kind::Float => "float",
                    Kind::Quotient => {
                        note(&mut self.doubts.quotients, spelled(parts));
                        "float"
                    }
                    Kind::Bool => "bool",
                    _ => return,
                };
                let named = |n: &str| Some(php::PhpType::Named(n.to_string()));
                let mut body = E::Var("part".into());
                as_php_text(&mut body, &element);
                let each = E::Closure {
                    params: vec![php::PhpParam {
                        ty: named(ty),
                        name: "part".into(),
                        default: None,
                        promotion: None,
                        is_readonly: false,
                    }],
                    ret: named("string"),
                    body: Box::new(body),
                };
                let xs = std::mem::replace(parts, E::Null);
                *parts = call("array_map", vec![each, xs]);
            }
            _ => {}
        }
    }

    /// `e` stands where PHP converts it to a string.
    fn text(&mut self, e: &mut E) {
        if self.learned.is_some() {
            return;
        }
        match e {
            E::Bool(true) => *e = E::Str("1".into()),
            E::Bool(false) | E::Null => *e = E::Str(String::new()),
            E::Throw(_) => {}
            E::Float(f) if prints_alike(*f) => {}
            _ => match self.scope.kind(e) {
                Kind::Quotient => {
                    note(&mut self.doubts.quotients, spelled(e));
                    as_php_text(e, &Kind::Float);
                }
                kind @ (Kind::Float | Kind::Bool) => as_php_text(e, &kind),
                Kind::Same | Kind::Coll(_) | Kind::Tuple(..) | Kind::Fn(_) | Kind::Object(_) => {}
                Kind::Unknown | Kind::Never => self.text_of_unseen(e),
            },
        }
    }

    /// Branches of different kinds are converted one by one; anything else is named in the note.
    fn text_of_unseen(&mut self, e: &mut E) {
        match e {
            E::Ternary {
                then: Some(then),
                els,
                ..
            } => {
                self.text(then);
                self.text(els);
            }
            E::Match { arms, .. } => {
                for a in arms {
                    self.text(&mut a.body);
                }
            }
            _ => {
                let name = spelled(e);
                note(&mut self.doubts.unseen, name);
            }
        }
    }
}

fn note(names: &mut Vec<String>, name: String) {
    if !names.contains(&name) {
        names.push(name);
    }
}

/// Wrap a float or a bool in what gives PHP's text of it.
fn as_php_text(e: &mut E, kind: &Kind) {
    let value = std::mem::replace(e, E::Null);
    *e = if matches!(kind, Kind::Float | Kind::Quotient) {
        call("sprintf", vec![E::Str(PHP_FLOAT_FORMAT.into()), value])
    } else {
        E::Ternary {
            cond: Box::new(value),
            then: Some(Box::new(E::Str("1".into()))),
            els: Box::new(E::Str(String::new())),
        }
    };
}

fn call(name: &str, args: Vec<E>) -> E {
    E::Call {
        callee: Box::new(E::Name(name.into())),
        args,
    }
}

/// Whether PHP and phorj write the float literal `f` the same way: no more than 14 digits, and no
/// exponent.
fn prints_alike(f: f64) -> bool {
    let digits = format!("{f:e}")
        .chars()
        .take_while(|c| *c != 'e')
        .filter(char::is_ascii_digit)
        .count();
    f == 0.0 || (digits <= 14 && (1e-4..1e14).contains(&f.abs()))
}

/// `e` as the draft spells it, near enough to find it.
fn spelled(e: &E) -> String {
    match e {
        E::Var(v) => v.clone(),
        E::Name(n) => n.clone(),
        E::Member { recv, name, .. } => format!("{}.{name}", spelled(recv)),
        E::Index { base, .. } => format!("{}[…]", spelled(base)),
        E::MethodCall { recv, name, .. } => format!("{}.{name}()", spelled(recv)),
        E::StaticCall { class, name, .. } => format!("{class}.{name}()"),
        E::StaticProp { class, name } | E::ClassConst { class, name } => format!("{class}.{name}"),
        E::Call { callee, .. } => format!("{}()", spelled(callee)),
        E::Binary { left, .. } => format!("{} …", spelled(left).trim_end_matches(" …")),
        E::Ternary { cond, .. } => format!("if ({}) …", spelled(cond)),
        _ => "(…)".into(),
    }
}
