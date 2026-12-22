//! What `Debug.dump` prints, spelled for the PHP leg (DUMP-TYPES-LOST-PHP).
//!
//! PHP holds a `decimal` and `bytes` as strings, the map keys `"7"` and `true` as ints, and an empty
//! map as an empty list, so its renderer cannot tell them by looking. The checker records the type of
//! each dumped value; this pass, run by the transpiler alone, gives the call a [`DumpShape`] of it, as
//! JSON text. The fields of a class or enum have theirs in a table of their own
//! (`transpile/runtime_php_debug.rs`).
//!
//! A value whose type is a type parameter of the user's own function has no shape: its caller knows
//! more, and is not asked (KNOWN_ISSUES).

use super::rewrite_pipe::walk::{visit_exprs_mut, visit_members_pre};
use super::*;
use crate::ast::{ClassMember, Expr, FunctionDecl, Item, Param, StrPart, Type};
use crate::token::INJECTED_SPAN_BASE;
use std::borrow::Cow;

/// The parameter `Debug.dump` and `Debug.dd` take the shape in.
const SHAPE_PARAM: &str = "__phorj_shape";

/// What the checker knows of each dump.
#[derive(Debug, Default, Clone)]
pub struct DumpFacts {
    /// `Span.start` of `Debug.dump` and `Debug.dd`.
    decls: HashSet<usize>,
    /// A call of one of them, and the type it dumps.
    calls: HashMap<usize, Ty>,
}

/// What a PHP string holds.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Text {
    Plain,
    Decimal,
    Bytes,
    /// More than one of them: nothing tells which.
    Any,
}

/// What a value of one type looks like in PHP where the value alone does not say.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct DumpShape {
    string: Option<Text>,
    /// A map, and its keys: `'s'` strings, `'b'` bools, `'i'` ints, `'?'` of a type parameter.
    key: Option<char>,
    list: bool,
    /// Each element of a list or set, each value of a map.
    elem: Option<Box<DumpShape>>,
    tuple: Vec<DumpShape>,
    /// The type arguments of a class or enum.
    args: Vec<DumpShape>,
    /// The owner's type parameter of this index.
    param: Option<usize>,
}

/// The names of the interfaces of `program`: their type arguments are in no order a class repeats.
pub fn interface_names(program: &Program) -> HashSet<&str> {
    program
        .items
        .iter()
        .filter_map(|it| match it {
            Item::Interface(i) => Some(i.name.as_str()),
            _ => None,
        })
        .collect()
}

impl DumpShape {
    fn a_string(t: Text) -> DumpShape {
        DumpShape {
            string: Some(t),
            ..DumpShape::default()
        }
    }

    fn list(elem: DumpShape) -> DumpShape {
        DumpShape {
            list: true,
            elem: Some(Box::new(elem)),
            ..DumpShape::default()
        }
    }

    fn map(key: Option<char>, elem: DumpShape) -> DumpShape {
        DumpShape {
            key,
            elem: Some(Box::new(elem)),
            ..DumpShape::default()
        }
    }

    /// The shape of a value that is one of `members`.
    fn any_of(members: impl Iterator<Item = DumpShape>) -> DumpShape {
        members.reduce(DumpShape::or).unwrap_or_default()
    }

    fn or(mut self, o: DumpShape) -> DumpShape {
        self.string = match (self.string, o.string) {
            (Some(a), Some(b)) if a != b => Some(Text::Any),
            (a, b) => a.or(b),
        };
        self.key = self.key.or(o.key);
        self.list |= o.list;
        self.elem = match (self.elem, o.elem) {
            (Some(a), Some(b)) => Some(Box::new(a.or(*b))),
            (a, b) => a.or(b),
        };
        if self.tuple.is_empty() {
            self.tuple = o.tuple;
        }
        if self.args.is_empty() {
            self.args = o.args;
        }
        self.param = self.param.or(o.param);
        self
    }

    /// The shape of a value the checker typed `ty`.
    fn of_ty(ty: &Ty, interfaces: &HashSet<&str>) -> DumpShape {
        let of = |t: &Ty| Self::of_ty(t, interfaces);
        match ty {
            Ty::Decimal => Self::a_string(Text::Decimal),
            Ty::Bytes => Self::a_string(Text::Bytes),
            Ty::String | Ty::Html | Ty::Attr => Self::a_string(Text::Plain),
            Ty::List(e) | Ty::FixedList(e, _) | Ty::Set(e) => Self::list(of(e)),
            Ty::Map(k, v) => {
                let key = match **k {
                    Ty::String => Some('s'),
                    Ty::Bool => Some('b'),
                    Ty::Int => Some('i'),
                    _ => Some('?'),
                };
                Self::map(key, of(v))
            }
            Ty::Tuple(ts, _) => DumpShape {
                list: true,
                tuple: ts.iter().map(of).collect(),
                ..DumpShape::default()
            },
            Ty::Optional(t) => of(t),
            Ty::Union(ts) | Ty::Intersection(ts) => Self::any_of(ts.iter().map(of)),
            Ty::Named(n, args) if !interfaces.contains(n.as_str()) => DumpShape {
                args: args.iter().map(of).collect(),
                ..DumpShape::default()
            },
            _ => DumpShape::default(),
        }
    }

    /// The shape of a field declared `ty`, its owner's type parameters kept as such.
    pub fn of_type(ty: &Type, interfaces: &HashSet<&str>) -> DumpShape {
        let of = |t: &Type| Self::of_type(t, interfaces);
        match ty {
            Type::Erased(_, param) => DumpShape {
                param: *param,
                ..DumpShape::default()
            },
            Type::Optional { inner, .. } => of(inner),
            Type::Union(ts, _) | Type::Intersection(ts, _) => Self::any_of(ts.iter().map(of)),
            Type::Tuple(ts, ..) => DumpShape {
                list: true,
                tuple: ts.iter().map(of).collect(),
                ..DumpShape::default()
            },
            Type::FixedList { elem, .. } => Self::list(of(elem)),
            Type::Named { name, args, .. } => match (name.as_str(), args.as_slice()) {
                ("decimal", _) => Self::a_string(Text::Decimal),
                ("bytes", _) => Self::a_string(Text::Bytes),
                ("string" | "Html" | "Attribute", []) => Self::a_string(Text::Plain),
                ("List" | "Set", [e]) => Self::list(of(e)),
                ("Map", [k, v]) => {
                    let key = match k {
                        Type::Named { name, .. } => match name.as_str() {
                            "string" => Some('s'),
                            "bool" => Some('b'),
                            "int" => Some('i'),
                            _ => Some('?'),
                        },
                        _ => Some('?'),
                    };
                    Self::map(key, of(v))
                }
                (n, args) if !interfaces.contains(n) => DumpShape {
                    args: args.iter().map(of).collect(),
                    ..DumpShape::default()
                },
                _ => DumpShape::default(),
            },
            Type::Function { .. } | Type::Infer(_) => DumpShape::default(),
        }
    }

    /// The shape as JSON, for the call: `0` where the PHP value says it all, else an object of the parts
    /// that are not. `s`: a string is a decimal (`d`) or bytes (`b`); `m`: a map with string (`s`), bool
    /// (`b`), int (`i`) or other keys; `e`: each element; `t`: a tuple's positions; `g`: type
    /// arguments; `p`: the owner's type argument of this index.
    pub fn json(&self) -> String {
        self.text(['{', '}'], "\"", ":")
    }

    /// The same as a PHP literal, for the table of fields.
    pub fn php(&self) -> String {
        self.text(['[', ']'], "'", " => ")
    }

    fn text(&self, [open, close]: [char; 2], q: &str, to: &str) -> String {
        if let Some(p) = self.param {
            return format!("{open}{q}p{q}{to}{p}{close}");
        }
        let deep = |x: &DumpShape| x.text([open, close], q, to);
        let list = |xs: &[DumpShape]| {
            let xs: Vec<String> = xs.iter().map(deep).collect();
            (xs.iter().any(|x| x != "0")).then(|| format!("[{}]", xs.join(",")))
        };
        let mut parts = Vec::new();
        let mut part = |name: char, value: Option<String>| {
            parts.extend(value.map(|v| format!("{q}{name}{q}{to}{v}")));
        };
        part(
            's',
            match self.string {
                Some(Text::Decimal) => Some(format!("{q}d{q}")),
                Some(Text::Bytes) => Some(format!("{q}b{q}")),
                Some(Text::Plain | Text::Any) | None => None,
            },
        );
        let key = self.key.filter(|_| !self.list);
        part('m', key.map(|k| format!("{q}{k}{q}")));
        part('e', self.elem.as_deref().map(deep).filter(|e| e != "0"));
        part('t', list(&self.tuple));
        part('g', list(&self.args));
        if parts.is_empty() {
            return "0".to_string();
        }
        format!("{open}{}{close}", parts.join(","))
    }
}

/// The methods of the injected `Debug` class that take the value to print.
fn printers(program: &Program) -> impl Iterator<Item = &FunctionDecl> {
    program
        .items
        .iter()
        .filter_map(|it| match it {
            Item::Class(c) if is_debug(&c.name, c.span) => Some(&c.members),
            _ => None,
        })
        .flatten()
        .filter_map(|m| match m {
            ClassMember::Method(f) if matches!(f.name.as_str(), "dump" | "dd") => Some(f),
            _ => None,
        })
}

fn is_debug(name: &str, span: Span) -> bool {
    span.start >= INJECTED_SPAN_BASE && name.rsplit('\\').next() == Some("Debug")
}

impl Checker {
    pub(super) fn collect_dump_facts(&mut self, program: &Program) {
        self.reified_operands.dumps.decls = printers(program).map(|f| f.span.start).collect();
    }

    /// Record the call at `span` of the declaration at `decl`, which binds its `T` to `ty`.
    pub(super) fn record_dump(&mut self, decl: usize, ty: Option<&Ty>, span: Span) {
        let dumps = &mut self.reified_operands.dumps;
        let (Some(ty), true) = (ty, dumps.decls.contains(&decl)) else {
            return;
        };
        let known = dumps.calls.entry(span.start).or_insert_with(|| ty.clone());
        if known != ty {
            *known = Ty::Error; // checked twice with two types
        }
    }
}

/// `program` with the shape of each dumped value written at its call.
pub fn thread_dump_shapes<'a>(program: Cow<'a, Program>, facts: &DumpFacts) -> Cow<'a, Program> {
    if facts.decls.is_empty() {
        return program;
    }
    let made = Span {
        start: usize::MAX,
        len: 0,
        line: 0,
        col: 0,
    };
    let mut out = program.into_owned();
    // The printers hand on what they were given.
    let mut inside: HashSet<usize> = HashSet::new();
    for item in &mut out.items {
        let Item::Class(c) = item else { continue };
        if !is_debug(&c.name, c.span) {
            continue;
        }
        visit_members_pre(&mut c.members, &mut |e| {
            if let Expr::Call {
                callee, args, span, ..
            } = e
            {
                if matches!(&**callee, Expr::Member { name, .. } if name == "render" || name == "dump")
                {
                    inside.insert(span.start);
                    args.push(Expr::Ident(SHAPE_PARAM.into(), made));
                }
            }
        });
        for m in &mut c.members {
            if let ClassMember::Method(f) = m {
                if facts.decls.contains(&f.span.start) {
                    f.params.push(Param {
                        ty: Type::Erased(made, None),
                        name: SHAPE_PARAM.into(),
                        default: None,
                        variadic: false,
                        span: made,
                    });
                }
            }
        }
    }
    let shapes: HashMap<usize, String> = {
        let interfaces = interface_names(&out);
        let shape = |ty: &Ty| DumpShape::of_ty(ty, &interfaces).json();
        let calls = facts.calls.iter();
        calls.map(|(at, ty)| (*at, shape(ty))).collect()
    };
    visit_exprs_mut(&mut out, &mut |e| {
        if let Expr::Call { args, span, .. } = e {
            if let (Some(shape), false) = (shapes.get(&span.start), inside.contains(&span.start)) {
                args.push(match shape.as_str() {
                    "0" => Expr::Int(0, made),
                    _ => Expr::Str(vec![StrPart::Literal(shape.clone())], made),
                });
            }
        }
    });
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn json(ty: &Ty) -> String {
        DumpShape::of_ty(ty, &HashSet::from(["Shape"])).json()
    }

    #[test]
    fn a_shape_says_only_what_php_lost() {
        let map = |k, v| Ty::Map(Box::new(k), Box::new(v));
        let list = |t| Ty::List(Box::new(t));
        assert_eq!(json(&list(Ty::Int)), "0");
        assert_eq!(json(&list(Ty::Decimal)), r#"{"e":{"s":"d"}}"#);
        assert_eq!(
            json(&map(Ty::Bool, Ty::Bytes)),
            r#"{"m":"b","e":{"s":"b"}}"#
        );
        assert_eq!(json(&Ty::Union(vec![Ty::Decimal, Ty::String])), "0");
        assert_eq!(json(&Ty::Union(vec![Ty::Decimal, Ty::Int])), r#"{"s":"d"}"#);
        let of = |name: &str| Ty::Named(name.into(), vec![Ty::Int, Ty::Decimal]);
        assert_eq!(json(&of("Pair")), r#"{"g":[0,{"s":"d"}]}"#);
        assert_eq!(json(&of("Shape")), "0", "an interface's arguments");
    }
}
