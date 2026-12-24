//! What a PHP expression's text conversion depends on: whether it is a float, a bool or neither, read
//! off the types the program WROTE (parameters, properties, returns, docblocks), its literals and its
//! operators. What none of them say is [`Kind::Unknown`], never a guess.

use crate::lift::ast as php;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub(in crate::lift) enum Kind {
    Float,
    /// What `/` gives over two ints: an int when it comes out whole, a float otherwise.
    Quotient,
    Bool,
    /// An int or a string: phorj writes both as PHP does.
    Same,
    /// A list or a map, by its values.
    Coll(Box<Kind>),
    Tuple(Vec<Kind>, Option<Vec<String>>),
    /// A closure, by what it returns.
    Fn(Box<Kind>),
    Object(String),
    /// `null`, or a variable nothing seen so far assigns: it says nothing about the others.
    Never,
    Unknown,
}

impl Kind {
    /// The kind of a value that is one or the other.
    pub(super) fn join(self, other: Kind) -> Kind {
        match (self, other) {
            (Kind::Never, k) | (k, Kind::Never) => k,
            (Kind::Coll(a), Kind::Coll(b)) => Kind::Coll(Box::new(a.join(*b))),
            (Kind::Quotient, Kind::Float) | (Kind::Float, Kind::Quotient) => Kind::Quotient,
            (a, b) if a == b => a,
            _ => Kind::Unknown,
        }
    }

    /// A value of the collection.
    pub(super) fn element(&self) -> Kind {
        match self {
            Kind::Coll(k) => (**k).clone(),
            Kind::Never => Kind::Never,
            _ => Kind::Unknown,
        }
    }

    /// The value at each position of a destructuring with `n` binders.
    pub(super) fn positions(&self, n: usize) -> Vec<Kind> {
        match self {
            Kind::Tuple(ks, _) if ks.len() == n => ks.clone(),
            other => vec![other.element(); n],
        }
    }
}

/// What one class (or enum) declares.
#[derive(Clone, Debug, Default, PartialEq)]
struct ClassKinds {
    parent: Option<String>,
    /// Properties, static ones and constants included: PHP spells each read its own way.
    values: BTreeMap<String, Kind>,
    methods: BTreeMap<String, Kind>,
}

/// The declared kinds of a file, or of a whole directory lift.
#[derive(Clone, Debug, Default)]
pub(in crate::lift) struct Declared {
    functions: BTreeMap<String, Kind>,
    classes: BTreeMap<String, ClassKinds>,
}

impl Declared {
    /// Add another file of the tree. Two classes or functions of one short name are in two namespaces, and
    /// nothing here tells which one a name means: what they do not agree on is unknown.
    pub(in crate::lift) fn extend(&mut self, other: Declared) {
        for (name, k) in other.functions {
            let known = self.functions.entry(name).or_insert_with(|| k.clone());
            if *known != k {
                *known = Kind::Unknown;
            }
        }
        for (name, c) in other.classes {
            let known = self.classes.entry(name).or_insert_with(|| c.clone());
            if *known != c {
                *known = ClassKinds::default();
            }
        }
    }

    /// What `file` declares itself wins over the tree around it.
    pub(super) fn shadowed_by(&mut self, file: Declared) {
        self.functions.extend(file.functions);
        self.classes.extend(file.classes);
    }

    pub(super) fn function(&self, name: &str) -> Option<Kind> {
        self.functions.get(leaf(name)).cloned()
    }

    fn find(&self, class: &str, of: impl Fn(&ClassKinds) -> Option<Kind>) -> Kind {
        let mut at = Some(leaf(class).to_string());
        for _ in 0..=self.classes.len() {
            let Some(c) = at.and_then(|c| self.classes.get(&c)) else {
                return Kind::Unknown;
            };
            if let Some(k) = of(c) {
                return k;
            }
            at = c.parent.clone();
        }
        Kind::Unknown
    }

    pub(super) fn value(&self, class: &str, name: &str) -> Kind {
        self.find(class, |c| c.values.get(name).cloned())
    }

    pub(super) fn method(&self, class: &str, name: &str) -> Kind {
        self.find(class, |c| c.methods.get(name).cloned())
    }

    pub(super) fn parent(&self, class: &str) -> Option<String> {
        self.classes.get(class)?.parent.clone()
    }

    pub(in crate::lift) fn of(prog: &php::PhpProgram) -> Declared {
        let mut out = Declared::default();
        let methods = |own: &str, ms: &mut dyn Iterator<Item = &php::PhpMethod>| {
            ms.map(|m| (m.name.clone(), of_type(m.ret.as_ref(), own)))
                .collect::<BTreeMap<_, _>>()
        };
        for item in &prog.items {
            match item {
                php::PhpItem::Function(f) => {
                    out.functions
                        .insert(f.name.clone(), of_type(f.ret.as_ref(), ""));
                }
                php::PhpItem::Class(c) => {
                    let mut kinds = ClassKinds {
                        parent: c.extends.as_deref().map(|p| leaf(p).to_string()),
                        methods: methods(
                            &c.name,
                            &mut c.members.iter().filter_map(|m| match m {
                                php::PhpMember::Method(m) => Some(m),
                                php::PhpMember::Prop { .. } | php::PhpMember::Const { .. } => None,
                            }),
                        ),
                        ..ClassKinds::default()
                    };
                    for m in &c.members {
                        match m {
                            php::PhpMember::Prop { ty, name, .. } => {
                                let k = of_type(ty.as_ref(), &c.name);
                                kinds.values.insert(name.clone(), k);
                            }
                            php::PhpMember::Const {
                                ty, name, value, ..
                            } => {
                                // `const array X = […]` says no more than its literal does.
                                let k = match of_type(ty.as_ref(), &c.name) {
                                    Kind::Unknown | Kind::Coll(_) => {
                                        super::Scope::empty(&Declared::default()).kind(value)
                                    }
                                    k => k,
                                };
                                kinds.values.insert(name.clone(), k);
                            }
                            php::PhpMember::Method(m) => {
                                for p in m.params.iter().filter(|p| p.promotion.is_some()) {
                                    let k = of_type(p.ty.as_ref(), &c.name);
                                    kinds.values.insert(p.name.clone(), k);
                                }
                            }
                        }
                    }
                    out.classes.insert(c.name.clone(), kinds);
                }
                php::PhpItem::Enum(e) => {
                    let mut values: BTreeMap<String, Kind> = e
                        .cases
                        .iter()
                        .map(|case| (case.name.clone(), Kind::Object(e.name.clone())))
                        .collect();
                    values.insert("name".into(), Kind::Same);
                    values.insert("value".into(), Kind::Same); // PHP backs an enum by int or string
                    out.classes.insert(
                        e.name.clone(),
                        ClassKinds {
                            parent: None,
                            values,
                            methods: methods(&e.name, &mut e.methods.iter()),
                        },
                    );
                }
                php::PhpItem::Interface(i) => {
                    out.classes.insert(
                        i.name.clone(),
                        ClassKinds {
                            parent: i.extends.first().map(|p| leaf(p).to_string()),
                            values: BTreeMap::new(),
                            methods: methods(&i.name, &mut i.methods.iter()),
                        },
                    );
                }
                php::PhpItem::Stmt(_) => {}
            }
        }
        out
    }
}

pub(super) fn leaf(name: &str) -> &str {
    name.rsplit('\\').next().unwrap_or(name)
}

/// The kind a type declaration names, in the class `own`. `?T` is `T`: `null` prints nothing in PHP
/// and does not check in phorj.
pub(super) fn of_type(ty: Option<&php::PhpType>, own: &str) -> Kind {
    let Some(ty) = ty else { return Kind::Unknown };
    match ty {
        php::PhpType::Nullable(t) => of_type(Some(t), own),
        php::PhpType::Generic { args, .. } => Kind::Coll(Box::new(
            args.last().map_or(Kind::Unknown, |t| of_type(Some(t), own)),
        )),
        php::PhpType::Tuple(ts, names) => Kind::Tuple(
            ts.iter().map(|t| of_type(Some(t), own)).collect(),
            names.clone(),
        ),
        php::PhpType::Function { ret, .. } => Kind::Fn(Box::new(of_type(Some(ret), own))),
        php::PhpType::Named(n) => match n.to_ascii_lowercase().as_str() {
            "float" | "double" => Kind::Float,
            "bool" | "boolean" | "true" | "false" => Kind::Bool,
            "int" | "integer" | "string" => Kind::Same,
            "void" | "null" | "never" => Kind::Never,
            "array" | "iterable" => Kind::Coll(Box::new(Kind::Unknown)),
            "mixed" | "object" | "callable" | "scalar" | "numeric" => Kind::Unknown,
            "self" | "static" => Kind::Object(own.to_string()),
            _ => Kind::Object(leaf(n).to_string()),
        },
    }
}

/// The kind of a PHP builtin's result, from its arguments' where it follows them.
pub(super) fn of_builtin(name: &str, args: &[Kind]) -> Kind {
    let name = leaf(name);
    let first = || args.first().cloned().unwrap_or(Kind::Unknown);
    // The native table names one overload, `int`; PHP's result follows the arguments.
    match name {
        "abs" => return first(),
        "array_sum" | "array_product" => return first().element(),
        "min" | "max" => {
            return match args {
                [xs] => xs.element(),
                _ => args.iter().cloned().fold(Kind::Never, Kind::join),
            }
        }
        _ => {}
    }
    if let Some(k) = crate::native::lift_of(name).map(|n| of_ty(&n.ret)) {
        if k != Kind::Unknown {
            return k;
        }
    }
    match name {
        "in_array" | "array_key_exists" | "is_int" | "is_string" | "is_float" | "is_bool"
        | "is_array" | "is_null" | "is_numeric" | "is_object" | "is_callable" | "isset"
        | "empty" | "str_contains" | "str_starts_with" | "str_ends_with" | "boolval"
        | "file_exists" | "is_file" | "is_dir" | "is_nan" | "is_finite" | "is_infinite"
        | "array_is_list" => Kind::Bool,
        "round" | "floor" | "ceil" | "sqrt" | "sin" | "cos" | "tan" | "asin" | "acos" | "atan"
        | "atan2" | "exp" | "log" | "log10" | "pi" | "fdiv" | "fmod" | "floatval" | "hypot"
        | "microtime" => Kind::Float,
        "count" | "sizeof" | "strlen" | "mb_strlen" | "implode" | "join" | "sprintf"
        | "number_format" | "substr" | "mb_substr" | "trim" | "ltrim" | "rtrim" | "str_repeat"
        | "str_pad" | "strtolower" | "strtoupper" | "mb_strtolower" | "mb_strtoupper"
        | "ucfirst" | "lcfirst" | "ucwords" | "htmlspecialchars" | "json_encode" | "date"
        | "intdiv" | "intval" | "strval" | "chr" | "ord" | "time" | "random_int"
        | "str_replace" | "strtr" | "preg_replace" | "preg_match" | "substr_count" | "strrev"
        | "nl2br" | "gettype" | "bin2hex" | "md5" | "sha1" | "hash" | "strspn" | "strcspn"
        | "get_class" | "uniqid" => Kind::Same,
        "array_pop" | "array_shift" | "end" | "reset" | "current" => first().element(),
        "array_values" | "array_reverse" | "array_slice" | "array_filter" | "array_unique"
        | "array_merge" => match first() {
            Kind::Coll(k) => Kind::Coll(k),
            _ => Kind::Coll(Box::new(Kind::Unknown)),
        },
        "array_map" => match first() {
            Kind::Fn(ret) => Kind::Coll(ret),
            _ => Kind::Coll(Box::new(Kind::Unknown)),
        },
        "explode" | "str_split" | "mb_str_split" | "array_keys" => Kind::Coll(Box::new(Kind::Same)),
        _ => Kind::Unknown,
    }
}

fn of_ty(ty: &crate::types::Ty) -> Kind {
    use crate::types::Ty;
    match ty {
        Ty::Float => Kind::Float,
        Ty::Bool => Kind::Bool,
        Ty::Int | Ty::String => Kind::Same,
        Ty::Optional(t) => of_ty(t),
        Ty::List(t) => Kind::Coll(Box::new(of_ty(t))),
        Ty::Map(_, v) => Kind::Coll(Box::new(of_ty(v))),
        // No PHP builtin the registry inverts returns one of the others as a value to print.
        _ => Kind::Unknown,
    }
}
