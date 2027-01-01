//! What `Debug.dump` prints, spelled for the PHP leg (DUMP-TYPES-LOST-PHP).
//!
//! PHP holds a `decimal` and `bytes` as strings, the map keys `"7"` and `true` as ints, and an empty
//! map as an empty list, so its renderer cannot tell them by looking. The checker records a
//! [`DumpShape`] of each type a generic call binds, `dump_witness` hands the call the one it prints, as
//! JSON text, and the fields of a class or enum have theirs in a table of their own
//! (`transpile/runtime_php_debug.rs`).
//!
//! What stays lost is which member of `string | decimal` or `string | bytes` a value is: one PHP string
//! stands for each (KNOWN_ISSUES).

use super::dump_reach::names_of;
use super::dump_witness::{
    is_debug,
    silent::silent_types,
    unclear::{erased, unclear},
    Dumped,
};
use super::key_carry::{carried_by, CarryId};
use super::*;
use crate::ast::{Item, Type};

/// What a PHP string holds.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Text {
    Plain,
    Decimal,
    Bytes,
    /// A decimal or one of the others: nothing tells which.
    Mixed,
    /// The same where values are compared: one that looks like a decimal is read as one (`texts`).
    Either,
    /// Text or bytes: nothing tells which.
    Any,
}

/// What the keys of a map are.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Key {
    Str,
    Bool,
    Int,
    /// The type parameter of this index.
    Param(usize),
    /// Two types, or none that PHP would lose.
    Any,
}

/// What a value of one type looks like in PHP where the value alone does not say.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct DumpShape {
    string: Option<Text>,
    /// A map, and its keys.
    key: Option<Key>,
    /// A `bool`, which a map's key would lose.
    boolean: bool,
    list: bool,
    /// Each element of a list or set, each value of a map.
    elem: Option<Box<DumpShape>>,
    tuple: Vec<DumpShape>,
    /// The type arguments of a class or enum.
    args: Vec<DumpShape>,
    /// The type parameter of this index: the owner's in the shape of a field, else one of the code
    /// around the call.
    param: Option<usize>,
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

    fn map(key: Key, elem: DumpShape) -> DumpShape {
        DumpShape {
            key: Some(key),
            elem: Some(Box::new(elem)),
            ..DumpShape::default()
        }
    }

    fn a_bool() -> DumpShape {
        DumpShape {
            boolean: true,
            ..DumpShape::default()
        }
    }

    /// The shape of the type parameter of index `at`.
    pub(super) fn param(at: usize) -> DumpShape {
        DumpShape {
            param: Some(at),
            ..DumpShape::default()
        }
    }

    /// What the keys of a map are, `self` being their shape.
    fn as_key(&self) -> Key {
        match (self.string, self.boolean, self.param) {
            (Some(Text::Plain), false, None) => Key::Str,
            (None, true, None) => Key::Bool,
            (None, false, Some(at)) => Key::Param(at),
            _ => Key::Any,
        }
    }

    /// Whether a value of this type, or a map's key, needs it to be printed right. Type parameters in it
    /// say nothing of themselves.
    pub(super) fn tells(&self) -> bool {
        self.boolean
            || self
                .string
                .is_some_and(|t| !matches!(t, Text::Any | Text::Mixed))
            || (self.key.is_some() && !self.list)
            || self.parts().any(DumpShape::tells)
    }

    fn parts(&self) -> impl Iterator<Item = &DumpShape> {
        let elem = self.elem.as_deref().into_iter();
        elem.chain(&self.tuple).chain(&self.args)
    }

    /// Whether a map in it has a type parameter's values as keys.
    pub fn keys_a_param(&self) -> bool {
        matches!(self.key, Some(Key::Param(_))) || self.parts().any(DumpShape::keys_a_param)
    }

    /// Whether a map in it may have the values of the type parameter `at` as keys: one here, or with
    /// `args` one in a class or enum it is a type argument of.
    pub(super) fn may_key(&self, at: usize, args: bool) -> bool {
        fn names(s: &DumpShape, at: usize) -> bool {
            s.param == Some(at) || s.parts().any(|s| names(s, at))
        }
        matches!(self.key, Some(Key::Param(p)) if p == at)
            || (args && self.args.iter().any(|a| names(a, at)))
            || self.parts().any(|s| s.may_key(at, args))
    }

    /// The shape without what only a map's key would lose. `args`: a class or an enum may have a map with
    /// its type argument's values as keys, so those keep it.
    pub(super) fn without_keys(&self, args: bool) -> DumpShape {
        let all = |xs: &[DumpShape]| xs.iter().map(|s| s.without_keys(args)).collect();
        DumpShape {
            string: self.string.filter(|t| *t != Text::Plain),
            key: self.key,
            boolean: false,
            list: self.list,
            elem: self.elem.as_ref().map(|e| Box::new(e.without_keys(args))),
            tuple: all(&self.tuple),
            args: match args {
                true => self.args.clone(),
                false => all(&self.args),
            },
            param: self.param,
        }
    }

    /// What two values of this type are compared by: which PHP strings in it are decimals and which are
    /// bytes. Plain text says nothing.
    pub(super) fn texts(&self) -> DumpShape {
        let all = |xs: &[DumpShape]| xs.iter().map(DumpShape::texts).collect();
        DumpShape {
            string: self.string.and_then(|t| match t {
                Text::Plain | Text::Any => None,
                Text::Mixed => Some(Text::Either),
                Text::Decimal | Text::Bytes | Text::Either => Some(t),
            }),
            elem: self.elem.as_ref().map(|e| Box::new(e.texts())),
            tuple: all(&self.tuple),
            args: all(&self.args),
            param: self.param,
            ..DumpShape::default()
        }
    }

    /// The shape of a value that is one of `members`: classes, interfaces and primitives. Two that differ in
    /// what they say of one PHP value say nothing.
    fn any_of(members: impl Iterator<Item = DumpShape>) -> DumpShape {
        let mut all = DumpShape::default();
        let mut args = Vec::new();
        for is in members {
            all.boolean |= is.boolean;
            all.string = match (all.string, is.string) {
                (Some(a), Some(b)) if a != b => Some(match (a, b) {
                    (Text::Decimal | Text::Mixed, _) | (_, Text::Decimal | Text::Mixed) => {
                        Text::Mixed
                    }
                    _ => Text::Any,
                }),
                (a, b) => a.or(b),
            };
            if !is.args.is_empty() && !args.contains(&is.args) {
                args.push(is.args);
            }
        }
        if let [args] = args.as_mut_slice() {
            all.args = std::mem::take(args);
        }
        all
    }

    /// The shape of a value the checker typed `ty`. A type parameter in it stands by its index in
    /// `params`, which gets the ones it does not have.
    fn of_ty(ty: &Ty, silent: &dyn Fn(&str) -> bool, params: &mut Vec<String>) -> DumpShape {
        let mut of = |t: &Ty| Self::of_ty(t, silent, params);
        match ty {
            Ty::Decimal => Self::a_string(Text::Decimal),
            Ty::Bytes => Self::a_string(Text::Bytes),
            Ty::String | Ty::Html | Ty::Attr => Self::a_string(Text::Plain),
            Ty::Bool => Self::a_bool(),
            Ty::Param(p) => {
                let at = params.iter().position(|q| q == p);
                Self::param(at.unwrap_or_else(|| {
                    params.push(p.clone());
                    params.len() - 1
                }))
            }
            Ty::List(e) | Ty::FixedList(e, _) | Ty::Set(e) => Self::list(of(e)),
            Ty::Map(k, v) => {
                let key = match **k {
                    Ty::Int => Key::Int,
                    _ => of(k).as_key(),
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
            Ty::Named(n, args) if !silent(n) => DumpShape {
                args: args.iter().map(of).collect(),
                ..DumpShape::default()
            },
            _ => DumpShape::default(),
        }
    }

    /// The shape of a field declared `ty`, its owner's type parameters kept as such. `silent`: the types
    /// whose arguments say nothing (`silent_types`).
    pub fn of_type(ty: &Type, silent: &HashSet<String>) -> DumpShape {
        let of = |t: &Type| Self::of_type(t, silent);
        match ty {
            Type::Erased(_, param) => param.map(Self::param).unwrap_or_default(),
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
                ("bool", []) => Self::a_bool(),
                ("List" | "Set", [e]) => Self::list(of(e)),
                ("Map", [k, v]) => {
                    let key = match k {
                        Type::Named { name, .. } if name == "int" => Key::Int,
                        _ => of(k).as_key(),
                    };
                    Self::map(key, of(v))
                }
                (n, args) if !silent.contains(n) => DumpShape {
                    args: args.iter().map(of).collect(),
                    ..DumpShape::default()
                },
                _ => DumpShape::default(),
            },
            Type::Function { .. } | Type::Infer(_) => DumpShape::default(),
        }
    }

    /// The shape as JSON, for the call: `0` where the PHP value says it all, else an object of the parts
    /// that are not. `s`: a string is a decimal (`d`), bytes (`b`) or may be a decimal (`a`); `m`: a map with string (`s`), bool
    /// (`b`), int (`i`) or other keys, or a type parameter's; `e`: each element; `t`: a tuple's
    /// positions; `g`: type arguments; `p`: the type parameter of this index. `k`, in what stands for a
    /// type parameter: as a map's key it is a string or a bool.
    pub fn json(&self) -> String {
        self.text(&JSON, true)
    }

    /// The same as a PHP literal, for the table of fields.
    pub fn php(&self) -> String {
        self.text(&PHP, false)
    }

    /// The shape with each type parameter's index replaced: `None` where nothing says what it is.
    pub fn renumbered(&self, to: &dyn Fn(usize) -> Option<usize>) -> DumpShape {
        let all = |xs: &[DumpShape]| xs.iter().map(|x| x.renumbered(to)).collect();
        DumpShape {
            string: self.string,
            key: self.key.map(|k| match k {
                Key::Param(at) => to(at).map_or(Key::Any, Key::Param),
                Key::Str | Key::Bool | Key::Int | Key::Any => k,
            }),
            boolean: self.boolean,
            list: self.list,
            elem: self.elem.as_ref().map(|e| Box::new(e.renumbered(to))),
            tuple: all(&self.tuple),
            args: all(&self.args),
            param: self.param.and_then(to),
        }
    }

    /// `bound`: it stands for a type parameter.
    fn text(&self, as_: &Spelled, bound: bool) -> String {
        let Spelled { open, close, q, to } = as_;
        let list = |xs: &[DumpShape], bound: bool| {
            let xs: Vec<String> = xs.iter().map(|x| x.text(as_, bound)).collect();
            (xs.iter().any(|x| x != "0")).then(|| format!("[{}]", xs.join(",")))
        };
        let quoted = |c: char| format!("{q}{c}{q}");
        let string = match self.string {
            Some(Text::Decimal) => Some(quoted('d')),
            Some(Text::Bytes) => Some(quoted('b')),
            Some(Text::Either) => Some(quoted('a')),
            Some(Text::Plain | Text::Mixed | Text::Any) | None => None,
        };
        let as_key = match self.as_key() {
            Key::Str if bound => Some(quoted('s')),
            Key::Bool if bound => Some(quoted('b')),
            Key::Str | Key::Bool | Key::Int | Key::Param(_) | Key::Any => None,
        };
        let keys = self.key.filter(|_| !self.list).map(|key| match key {
            Key::Str => quoted('s'),
            Key::Bool => quoted('b'),
            Key::Int => quoted('i'),
            Key::Any => quoted('?'),
            Key::Param(at) => format!("{open}{q}p{q}{to}{at}{close}"),
        });
        let elem = self.elem.as_deref().map(|e| e.text(as_, false));
        let parts: Vec<String> = [
            ('p', self.param.map(|at| at.to_string())),
            ('s', string),
            ('k', as_key),
            ('m', keys),
            ('e', elem.filter(|e| e != "0")),
            ('t', list(&self.tuple, false)),
            ('g', list(&self.args, true)),
        ]
        .into_iter()
        .filter_map(|(name, value)| Some(format!("{q}{name}{q}{to}{}", value?)))
        .collect();
        if parts.is_empty() {
            return "0".to_string();
        }
        format!("{open}{}{close}", parts.join(","))
    }
}

/// How the text of a shape is spelled.
struct Spelled {
    open: char,
    close: char,
    q: char,
    to: &'static str,
}

const JSON: Spelled = Spelled {
    open: '{',
    close: '}',
    q: '"',
    to: ":",
};

const PHP: Spelled = Spelled {
    open: '[',
    close: ']',
    q: '\'',
    to: " => ",
};

impl Checker {
    pub(super) fn collect_dump_facts(&mut self, program: &Program) {
        let dumps = &mut self.reified_operands.dumps;
        let debug = |it: &Item| matches!(it, Item::Class(c) if is_debug(&c.name, c.span));
        dumps.on = program.items.iter().any(debug);
        dumps.silent = silent_types(program);
    }

    pub(super) fn dumped(&self, ty: Option<&Ty>) -> Dumped {
        let silent = |n: &str| self.reified_operands.dumps.silent.contains(n);
        let mut params = Vec::new();
        let shape = ty.map(|ty| DumpShape::of_ty(ty, &silent, &mut params));
        let unknown = matches!(ty, None | Some(Ty::Error | Ty::Never | Ty::Unknown));
        let mut is = Dumped::new(shape.unwrap_or_default(), params, unknown);
        if let Some(ty) = ty {
            names_of(ty, &mut is.names, &mut is.beside);
            is.unclear = unclear(ty);
            is.erased = erased(ty, &|n| self.enums.contains_key(n));
        }
        is
    }

    /// Record what the call at `span` binds the type parameters among `bounds` to.
    pub(super) fn record_dump_call(
        &mut self,
        bounds: &[(String, String)],
        theta: &HashMap<String, Ty>,
        span: Span,
    ) {
        let binds: Vec<(CarryId, Dumped)> = bounds
            .iter()
            .filter_map(|(p, b)| Some(((carried_by(b)?, p.clone()), self.dumped(theta.get(p)))))
            .collect();
        if binds.is_empty() {
            return;
        }
        let site = self.reified_operands.dumps.calls.entry(span.start);
        let site = site.or_default();
        let same = site.len() == binds.len() && site.iter().zip(&binds).all(|(a, b)| a.0 == b.0);
        if !same {
            *site = binds; // the first visit
            return;
        }
        for (old, (_, new)) in site.iter_mut().zip(binds) {
            old.1.merge(new);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn json(ty: &Ty) -> String {
        DumpShape::of_ty(ty, &|n| n == "Shape", &mut Vec::new()).json()
    }

    #[test]
    fn a_shape_says_only_what_php_lost() {
        let map = |k, v| Ty::Map(Box::new(k), Box::new(v));
        let list = |t| Ty::List(Box::new(t));
        assert_eq!(json(&list(Ty::Int)), "0");
        assert_eq!(json(&list(Ty::String)), "0");
        assert_eq!(json(&Ty::String), r#"{"k":"s"}"#);
        assert_eq!(json(&list(Ty::Decimal)), r#"{"e":{"s":"d"}}"#);
        assert_eq!(
            json(&map(Ty::Bool, Ty::Bytes)),
            r#"{"m":"b","e":{"s":"b"}}"#
        );
        assert_eq!(json(&Ty::Union(vec![Ty::Decimal, Ty::String])), "0");
        assert_eq!(json(&Ty::Union(vec![Ty::Decimal, Ty::Int])), r#"{"s":"d"}"#);
        let of = |name: &str| Ty::Named(name.into(), vec![Ty::Int, Ty::Decimal, Ty::Bool]);
        assert_eq!(json(&of("Pair")), r#"{"g":[0,{"s":"d"},{"k":"b"}]}"#);
        assert_eq!(json(&of("Shape")), "0", "an interface's arguments");
    }

    #[test]
    fn a_type_parameter_stands_by_its_index() {
        let param = |p: &str| Ty::Param(p.into());
        let mut params = Vec::new();
        let ty = Ty::Map(
            Box::new(param("K")),
            Box::new(Ty::Tuple(vec![param("V"), param("K")], Default::default())),
        );
        let shape = DumpShape::of_ty(&ty, &|_| false, &mut params);
        assert_eq!(shape.json(), r#"{"m":{"p":0},"e":{"t":[{"p":1},{"p":0}]}}"#);
        assert_eq!(params, ["K", "V"]);
    }
}
