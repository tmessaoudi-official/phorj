//! What a function of a draft can be called with, as far as the PHP says it: how many arguments, and of which types.

use super::*;

/// A function of a draft.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Own {
    pub(super) name: String,
    /// How many arguments a call may give.
    pub(super) least: usize,
    pub(super) most: usize,
    /// What each parameter takes, `None` for anything.
    types: Vec<Option<BTreeSet<Kind>>>,
    /// The enum whose method it was, by its full name.
    pub(super) of_enum: Option<String>,
}

/// One kind of value a parameter takes.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Null,
    /// A number, a string, a bool, an array or a function value: none of them is another.
    Plain(&'static str),
    /// A class, an interface or an enum by its last word, in small letters.
    Named(String),
    /// What an enum's method is called on: no class is above an enum, and no other enum is it.
    Receiver(String),
}

/// The classes and the enums of the project by their last word, in small letters: no enum's value is of one of them
/// but of its own.
#[derive(Clone, Default)]
pub(super) struct Known(BTreeSet<String>);

impl Known {
    pub(super) const fn new() -> Known {
        Known(BTreeSet::new())
    }

    pub(super) fn add(&mut self, name: &str) {
        self.0.insert(name.to_ascii_lowercase());
    }

    pub(super) fn extend(&mut self, other: Known) {
        self.0.extend(other.0);
    }

    fn one_fits(&self, a: &Kind, b: &Kind) -> bool {
        match (a, b) {
            (Kind::Named(_), Kind::Named(_)) => true,
            (Kind::Receiver(e), Kind::Named(n)) | (Kind::Named(n), Kind::Receiver(e)) => {
                e == n || !self.0.contains(n)
            }
            _ => a == b,
        }
    }
}

/// The kinds `ty` takes, `None` for anything. `uses`: what another name of a class stands for.
fn kinds(ty: &php::PhpType, uses: &[php::PhpUse]) -> Option<BTreeSet<Kind>> {
    let one = |kind| Some(BTreeSet::from([kind]));
    match ty {
        php::PhpType::Nullable(t) => {
            let mut of = kinds(t, uses)?;
            of.insert(Kind::Null);
            Some(of)
        }
        php::PhpType::Generic { .. } | php::PhpType::Tuple(..) => one(Kind::Plain("array")),
        php::PhpType::Function { .. } => one(Kind::Plain("function")),
        php::PhpType::Named(n) => match n.to_ascii_lowercase().as_str() {
            "int" | "float" => one(Kind::Plain("number")),
            "string" => one(Kind::Plain("string")),
            "bool" | "true" | "false" => one(Kind::Plain("bool")),
            "array" => one(Kind::Plain("array")),
            "null" => one(Kind::Null),
            "mixed" | "object" | "iterable" | "callable" | "self" | "static" | "parent" => None,
            written => {
                let last = written.rsplit('\\').next().unwrap_or(written);
                let used = uses.iter().find(|u| {
                    let alias = u.alias.as_ref();
                    alias.is_some_and(|a| a.eq_ignore_ascii_case(last))
                });
                let named = used.and_then(|u| u.path.last());
                let named = named.map_or(last.to_string(), |n| n.to_ascii_lowercase());
                one(Kind::Named(named))
            }
        },
    }
}

impl Own {
    pub(super) fn new(name: &str, params: &[php::PhpParam], uses: &[php::PhpUse]) -> Own {
        let types = params.iter().map(|p| kinds(p.ty.as_ref()?, uses));
        Own {
            name: name.to_string(),
            least: params
                .iter()
                .rposition(|p| p.default.is_none())
                .map_or(0, |i| i + 1),
            most: params.len(),
            types: types.collect(),
            of_enum: None,
        }
    }

    pub(super) fn method(
        namespace: &[String],
        e: &php::PhpEnum,
        m: &php::PhpMethod,
        uses: &[php::PhpUse],
    ) -> Own {
        let mut own = Own::new(&m.name, &m.params, uses);
        if !m.is_static {
            let receiver = Kind::Receiver(e.name.to_ascii_lowercase());
            own.types.insert(0, Some(BTreeSet::from([receiver])));
            own.least += 1;
            own.most += 1;
        }
        own.of_enum = Some(class_calls::full_name(namespace, &e.name));
        own
    }

    /// What a `use` brings in, of which the file says the name alone.
    pub(super) fn used(name: &str) -> Own {
        Own {
            most: usize::MAX,
            ..Own::new(name, &[], &[])
        }
    }

    /// Whether it is called on a value of its enum.
    pub(super) fn on_a_value(&self) -> bool {
        let first = self.types.first().and_then(Option::as_ref);
        first.is_some_and(|of| of.iter().any(|k| matches!(k, Kind::Receiver(_))))
    }

    /// Whether some call fits both, by the number of its arguments and by their types.
    pub(super) fn meets(&self, other: &Own, known: &Known) -> bool {
        let fewest = self.least.max(other.least);
        let apart = |(a, b): (&Option<BTreeSet<Kind>>, &Option<BTreeSet<Kind>>)| match (a, b) {
            (Some(a), Some(b)) => !a.iter().any(|a| b.iter().any(|b| known.one_fits(a, b))),
            _ => false,
        };
        let mut both = self.types.iter().zip(&other.types).take(fewest);
        self.name == other.name && fewest <= self.most.min(other.most) && !both.any(apart)
    }
}
