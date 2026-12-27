//! PHP lifter — a float and a bool turned into TEXT. PHP writes a float with 14 significant digits
//! (`echo 0.1 + 0.2` is `0.3`) and a bool as `1` or nothing; phorj writes the float in full and the
//! bool as `true` or `false`. So wherever PHP converts to a string (`echo`, `.`, `.=`, a hole of a
//! double-quoted string, `(string)`, `%s`), a value seen to be one of the two is first turned into
//! PHP's text: `sprintf('%.14G', $x)`, and `$b ? '1' : ''`. A value whose type the source does not
//! say is left as it is, and named in a `// verify` note at the head of the draft.
//!
//! This is a rewrite of the PHP tree before it is lifted, so every later stage sees plain PHP. A
//! variable has one kind over its whole function: the one all its assignments agree on.

mod kinds;
mod rewrite;

use crate::lift::ast as php;
use kinds::{leaf, of_builtin, of_type, Kind};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

pub(in crate::lift) use kinds::Declared;

/// The format PHP's own conversion of a float amounts to.
pub(super) const PHP_FLOAT_FORMAT: &str = "%.14G";

thread_local! {
    /// The directory lift's whole tree; empty for a single file.
    static PROJECT: RefCell<Declared> = RefCell::default();
    /// The values the last lift has a doubt about.
    static DOUBTS: RefCell<Doubts> = RefCell::default();
}

/// The values a draft's head names, as the draft spells them.
#[derive(Default)]
pub(super) struct Doubts {
    /// No type is seen.
    unseen: Vec<String>,
    /// [`Kind::Quotient`].
    quotients: Vec<String>,
}

pub(in crate::lift) fn set_project_declared(all: Declared) {
    PROJECT.with(|p| *p.borrow_mut() = all);
}

/// `prog` with each float and bool PHP turns into text turned into PHP's text.
pub(in crate::lift) fn convert(prog: &php::PhpProgram) -> php::PhpProgram {
    let mut declared = PROJECT.with(|p| p.borrow().clone());
    declared.shadowed_by(Declared::of(prog));
    let mut out = prog.clone();
    let mut doubts = Doubts::default();
    rewrite::program(&mut out, &declared, &mut doubts);
    DOUBTS.with(|d| *d.borrow_mut() = doubts);
    out
}

/// The `// verify` notes of the file lifted last, or nothing.
pub(in crate::lift) fn take_note() -> String {
    let doubts = DOUBTS.with(|d| std::mem::take(&mut *d.borrow_mut()));
    let mut out = String::new();
    if let Some(names) = listed(&doubts.unseen) {
        out.push_str(&format!(
            "// verify: PHP prints a float with 14 digits and a bool as `1` or nothing, Phorj prints a \
             float in full and a bool as `true` or `false`. The source does not say the type of {names}.\n"
        ));
    }
    if let Some(names) = listed(&doubts.quotients) {
        out.push_str(&format!(
            "// verify: an int divided by an int is an int in PHP when it comes out whole, and from \
             100000000000000 up PHP then prints every digit, where this draft writes `1.0E+14`: {names}.\n"
        ));
    }
    out
}

fn listed(names: &[String]) -> Option<String> {
    const SHOWN: usize = 8;
    if names.is_empty() {
        return None;
    }
    let mut out = names
        .iter()
        .take(SHOWN)
        .map(|n| format!("`{n}`"))
        .collect::<Vec<_>>()
        .join(", ");
    if names.len() > SHOWN {
        out.push_str(&format!(" and {} more", names.len() - SHOWN));
    }
    Some(out)
}

/// The variables of one function, and what the program declares.
#[derive(Clone)]
pub(super) struct Scope<'a> {
    declared: &'a Declared,
    class: Option<String>,
    vars: Vars,
}

/// What the variables of one function hold. A closure sees those around it too, which are shared, not
/// copied: a function of thousands of closures would copy its variables for each.
#[derive(Clone, Default)]
struct Vars {
    own: Rc<BTreeMap<String, Kind>>,
    around: Option<Rc<Vars>>,
}

impl Vars {
    fn get(&self, name: &str) -> Option<&Kind> {
        let mut at = self;
        loop {
            if let Some(kind) = at.own.get(name) {
                return Some(kind);
            }
            at = at.around.as_deref()?;
        }
    }
}

impl<'a> Scope<'a> {
    fn empty(declared: &'a Declared) -> Scope<'a> {
        Scope {
            declared,
            class: None,
            vars: Vars::default(),
        }
    }

    /// `self`, `static` and `parent` → the class they name here.
    fn class_of(&self, class: &str) -> Option<String> {
        match class {
            "self" | "static" => self.class.clone(),
            "parent" => self.declared.parent(self.class.as_deref()?),
            other => Some(leaf(other).to_string()),
        }
    }

    fn all(&self, es: &[php::PhpExpr]) -> Vec<Kind> {
        es.iter().map(|e| self.kind(e)).collect()
    }

    fn kind(&self, e: &php::PhpExpr) -> Kind {
        use php::PhpExpr as E;
        match e {
            E::Int(_) | E::Str(_) | E::Interp(_) => Kind::Same,
            E::Float(_) => Kind::Float,
            E::Bool(_) | E::InstanceOf { .. } => Kind::Bool,
            E::Null | E::Throw(_) => Kind::Never,
            E::Var(v) if v == "this" => self.class.clone().map_or(Kind::Unknown, Kind::Object),
            E::Var(v) => self.vars.get(v).cloned().unwrap_or(Kind::Never),
            E::Name(n) => match n.trim_start_matches('\\') {
                "NAN" | "INF" => Kind::Float,
                n if n.starts_with("M_") => Kind::Float,
                n if n.starts_with("PHP_FLOAT_") && n != "PHP_FLOAT_DIG" => Kind::Float,
                n if n.starts_with("PHP_") || n == "DIRECTORY_SEPARATOR" => Kind::Same,
                _ => Kind::Unknown,
            },
            E::Array(elems) => Kind::Coll(Box::new(
                elems
                    .iter()
                    .map(|el| match &el.value {
                        E::Spread(xs) => self.kind(xs).element(),
                        v => self.kind(v),
                    })
                    .fold(Kind::Never, Kind::join),
            )),
            E::EmptyColl(ty) | E::Declared { ty, .. } => {
                of_type(Some(ty), self.class.as_deref().unwrap_or(""))
            }
            E::Destructure { value, .. }
            | E::NamedArg { value, .. }
            | E::Assign { value, .. }
            | E::Spread(value) => self.kind(value),
            E::AppendSlot(_) => Kind::Unknown,
            E::Unary { op, expr } => match op {
                php::PhpUnOp::Not => Kind::Bool,
                php::PhpUnOp::Neg => self.kind(expr),
                php::PhpUnOp::BitNot => Kind::Same,
            },
            E::Binary { op, left, right } => of_binary(*op, self.kind(left), self.kind(right)),
            E::CompoundAssign { target, op, value } => {
                of_binary(*op, self.kind(target), self.kind(value))
            }
            E::IncDec { target, .. } => self.kind(target),
            E::Closure { params, ret, body } => {
                let own = self.class.as_deref().unwrap_or("");
                Kind::Fn(Box::new(match ret {
                    Some(_) => of_type(ret.as_ref(), own),
                    None => self.inner(params).kind(body),
                }))
            }
            E::BlockClosure { ret, .. } => Kind::Fn(Box::new(of_type(
                ret.as_ref(),
                self.class.as_deref().unwrap_or(""),
            ))),
            E::CallableRef(name) => Kind::Fn(Box::new(self.of_call(name, &[]))),
            E::Cast { ty, .. } => match ty.as_str() {
                "float" => Kind::Float,
                "bool" => Kind::Bool,
                "int" | "string" => Kind::Same,
                _ => Kind::Unknown,
            },
            E::Ternary { cond, then, els } => {
                let then = then.as_deref().unwrap_or(cond);
                self.kind(then).join(self.kind(els))
            }
            E::Match { arms, .. } => arms
                .iter()
                .map(|a| self.kind(&a.body))
                .fold(Kind::Never, Kind::join),
            E::Call { callee, args } => match &**callee {
                E::Name(n) => self.of_call(n, args),
                other => match self.kind(other) {
                    Kind::Fn(ret) => *ret,
                    Kind::Never => Kind::Never, // not seen yet, as in `of_binary`
                    _ => Kind::Unknown,
                },
            },
            E::MethodCall { recv, name, .. } => match self.kind(recv) {
                Kind::Object(c) => match self.declared.method(&c, name) {
                    Kind::Unknown => of_exception_method(name),
                    k => k,
                },
                Kind::Never if of_exception_method(name) == Kind::Unknown => Kind::Never,
                _ => of_exception_method(name),
            },
            E::StaticCall { class, name, .. } => self
                .class_of(class)
                .map_or(Kind::Unknown, |c| self.declared.method(&c, name)),
            E::Member { recv, name, .. } => match self.kind(recv) {
                Kind::Object(c) => self.declared.value(&c, name),
                Kind::Never => Kind::Never,
                _ => Kind::Unknown,
            },
            E::ClassConst { name, .. } if name == "class" => Kind::Same,
            E::ClassConst { class, name } | E::StaticProp { class, name } => self
                .class_of(class)
                .map_or(Kind::Unknown, |c| self.declared.value(&c, name)),
            E::Index { base, index } => match (self.kind(base), &**index) {
                (Kind::Same, _) => Kind::Same, // one byte of a string
                (Kind::Tuple(ks, Some(names)), E::Str(s)) => names
                    .iter()
                    .position(|n| n == s)
                    .map_or(Kind::Unknown, |i| ks[i].clone()),
                (Kind::Tuple(ks, None), E::Int(i)) => usize::try_from(*i)
                    .ok()
                    .and_then(|i| ks.get(i).cloned())
                    .unwrap_or(Kind::Unknown),
                (base, _) => base.element(),
            },
            E::New { class, .. } => self.class_of(class).map_or(Kind::Unknown, Kind::Object),
        }
    }

    fn of_call(&self, name: &str, args: &[php::PhpExpr]) -> Kind {
        self.declared
            .function(name)
            .unwrap_or_else(|| of_builtin(name, &self.all(args)))
    }

    /// The scope inside a closure: what is around it, by value, and its parameters.
    fn inner(&self, params: &[php::PhpParam]) -> Scope<'a> {
        let class = self.class.as_deref().unwrap_or("");
        let own = params
            .iter()
            .map(|p| (p.name.clone(), of_type(p.ty.as_ref(), class)))
            .collect();
        Scope {
            declared: self.declared,
            class: self.class.clone(),
            vars: Vars {
                own: Rc::new(own),
                around: Some(Rc::new(self.vars.clone())),
            },
        }
    }
}

/// The kind of `a op b`.
fn of_binary(op: php::PhpBinOp, a: Kind, b: Kind) -> Kind {
    use php::PhpBinOp as B;
    match op {
        B::Div if a == Kind::Float || b == Kind::Float => Kind::Float,
        // Not seen yet: the next round knows more, and a kind given now could not be taken back.
        B::Div if a == Kind::Never || b == Kind::Never => Kind::Never,
        B::Div => Kind::Quotient,
        B::Add | B::Sub | B::Mul => match (a, b) {
            (Kind::Float, _) | (_, Kind::Float) => Kind::Float,
            (Kind::Quotient, Kind::Same | Kind::Quotient) | (Kind::Same, Kind::Quotient) => {
                Kind::Quotient
            }
            (Kind::Never, _) | (_, Kind::Never) => Kind::Never,
            (a, b) => a.join(b),
        },
        B::Rem | B::Concat | B::Spaceship => Kind::Same,
        B::BitAnd | B::BitOr | B::BitXor | B::Shl | B::Shr => Kind::Same,
        B::Eq | B::Identical | B::NotEq | B::NotIdentical => Kind::Bool,
        B::Lt | B::Le | B::Gt | B::Ge | B::And | B::Or => Kind::Bool,
        B::Coalesce => a.join(b),
    }
}

/// The getters of PHP's own exceptions, which no file declares.
fn of_exception_method(name: &str) -> Kind {
    match name {
        "getMessage" | "getCode" | "getFile" | "getLine" | "getTraceAsString" => Kind::Same,
        _ => Kind::Unknown,
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
