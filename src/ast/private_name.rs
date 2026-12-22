//! The internal name of a private member whose source name another declaration of the same object
//! also uses, and the way back to what the user wrote. `checker::split_private_names` gives the
//! names; every output (messages, traces, `Debug.dump`, reflection) takes them back.

use super::{ClassMember, Item, Program};

const OF: &str = "__phorj_of_";
const IN: &str = "__phorj_in_";

/// `x` of `Q` as `x__phorj_of_Q`. In the holder `_` is written `_1` and `\` `_2`, so two holders
/// never give one name and the holder ends where another `__` starts.
pub fn private_name(name: &str, holder: &str) -> String {
    format!("{name}{OF}{}", escape(holder))
}

/// The copy of a trait that one class uses, when a private name in it is that class's own.
pub fn trait_copy_name(name: &str, user: &str) -> String {
    format!("{name}{IN}{}", escape(user))
}

/// The trait `name` is a copy of, and the class it was copied for.
pub fn trait_copy_source(name: &str) -> Option<(&str, String)> {
    let at = name.find(IN)?;
    Some((&name[..at], unescape(&name[at + IN.len()..]).0))
}

/// The source name and the holder of an internal member name.
pub fn private_source(name: &str) -> Option<(&str, String)> {
    let at = name.find(OF)?;
    Some((&name[..at], unescape(&name[at + OF.len()..]).0))
}

/// `name` as the user wrote it.
pub fn source_name(name: &str) -> &str {
    let (name, _) = super::split_key(name);
    private_source(name).map_or(name, |(n, _)| n)
}

/// `text` with every internal name in it written as in the source.
pub fn source_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((at, mark)) = [OF, IN]
        .into_iter()
        .filter_map(|m| rest.find(m).map(|at| (at, m)))
        .min()
    {
        out.push_str(&rest[..at]);
        let tail = &rest[at + mark.len()..];
        rest = &tail[unescape(tail).1..];
    }
    out.push_str(rest);
    out
}

/// The fields of an object as a dump shows them: `(the stored name, what is printed)`, without the
/// lowering's own ones. Two private fields of one name are told apart by their class (`Q.x`), sorted
/// by name, then class.
pub fn shown_fields<'a>(names: impl Iterator<Item = &'a String>) -> Vec<(&'a str, String)> {
    let mut out: Vec<(&str, String)> = names
        .filter(|n| !super::is_hidden_field(n))
        .map(|n| match private_source(n) {
            Some((source, holder)) => (n.as_str(), format!("{holder}.{source}")),
            None => (n.as_str(), n.clone()),
        })
        .collect();
    if out.iter().any(|(n, label)| n != label) {
        out.sort_by_cached_key(|(n, _)| match private_source(n) {
            Some((source, holder)) => (source.to_string(), holder),
            None => (n.to_string(), String::new()),
        });
    }
    out
}

/// Whether any member or trait of the program has an internal name.
pub fn has_private_names(program: &Program) -> bool {
    program.items.iter().any(|it| {
        let members = match it {
            Item::Class(c) => &c.members,
            Item::Trait(t) if trait_copy_source(&t.name).is_some() => return true,
            Item::Trait(t) => &t.members,
            _ => return false,
        };
        members.iter().any(|m| match m {
            ClassMember::Field { name, .. } => private_source(name).is_some(),
            ClassMember::Method(f) => private_source(&f.name).is_some(),
            ClassMember::Constructor { params, .. } => {
                params.iter().any(|p| private_source(&p.name).is_some())
            }
            ClassMember::Hook { .. } => false,
        })
    })
}

fn escape(holder: &str) -> String {
    holder.replace('_', "_1").replace('\\', "_2")
}

/// The holder at the start of `s`, and how many bytes it takes.
fn unescape(s: &str) -> (String, usize) {
    let mut out = String::new();
    let mut chars = s.char_indices().peekable();
    while let Some(&(i, c)) = chars.peek() {
        if c == '_' {
            match s.as_bytes().get(i + 1) {
                Some(b'1') => out.push('_'),
                Some(b'2') => out.push('\\'),
                _ => return (out, i),
            }
            chars.next();
        } else if c.is_alphanumeric() {
            out.push(c);
        } else {
            return (out, i);
        }
        chars.next();
    }
    (out, s.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_comes_back_with_its_holder() {
        for holder in ["Q", "A_B", "A\\B", "A_2", "App\\My_Type1", "É"] {
            let n = private_name("x_1", holder);
            assert_eq!(private_source(&n), Some(("x_1", holder.to_string())), "{n}");
            assert_eq!(source_name(&n), "x_1");
            assert_eq!(
                source_text(&format!("`{n}__ret_int` of {n}")),
                "`x_1__ret_int` of x_1"
            );
        }
        assert_ne!(private_name("x", "A_B"), private_name("x", "A\\B"));
        let copy = trait_copy_name("V", "K");
        assert_eq!(trait_copy_source(&copy), Some(("V", "K".to_string())));
        assert_eq!(source_text(&copy), "V");
        assert_eq!(source_text("plain x_1"), "plain x_1");
        let names = [private_name("x", "Q"), "b".into(), "x".into(), "xA".into()];
        let shown: Vec<String> = shown_fields(names.iter())
            .into_iter()
            .map(|(_, l)| l)
            .collect();
        assert_eq!(shown, ["b", "x", "Q.x", "xA"]);
    }
}
