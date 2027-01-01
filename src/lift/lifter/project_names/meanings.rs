//! What each name of a file means, as PHP finds it: from the root, through a `use`, in the file's own namespace, and for a
//! function without a path the global one last. A draft writes the last word only, so that word must mean one thing.

use super::*;
use std::collections::BTreeMap;

/// Refuse a word that would mean two things in the draft, which has no paths: `Money` beside `\Lib\Money`, or a word the
/// draft takes for PHP's own class or function where PHP finds another (`\Lib\strlen(…)`, or `RuntimeException` without a
/// `use` in a namespace).
pub(in crate::lift::lifter) fn refuse_two_meanings(prog: &php::PhpProgram) -> Result<(), String> {
    let ns = &prog.namespace;
    let of = |home: &[String], name: &str| [home, &[name.to_string()]].concat();
    let same = |a: &[String], b: &[String]| {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.eq_ignore_ascii_case(b))
    };
    let mut known: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for u in prog.uses.iter().filter(|u| u.written) {
        if let Some(local) = u.alias.as_ref().or(u.path.last()) {
            known.insert(local.clone(), u.path.clone());
        }
    }
    let imported = known.clone();
    for item in &prog.items {
        if let Some(name) = php::php_item_name(item) {
            known.insert(name.to_string(), of(ns, name));
        }
    }
    for n in &prog.names {
        let Some(last) = n.segs.last() else {
            continue;
        };
        let function = n.kind == php::PhpNameKind::Function;
        let declared = CURRENT.with(|c| {
            let c = c.borrow();
            let all = if function { &c.php_functions } else { &c.types };
            all.iter()
                .any(|(home, name)| home == ns && name.eq_ignore_ascii_case(last))
        });
        let path = if n.rooted {
            n.segs.clone()
        } else if let Some((_, home)) = imported
            .iter()
            .find(|(local, _)| local.eq_ignore_ascii_case(&n.segs[0]))
            .filter(|_| !function || n.segs.len() > 1)
        {
            [home, &n.segs[1..]].concat()
        } else if function && n.segs.len() == 1 && !declared {
            n.segs.clone() // a function the namespace has not is PHP's own, or a global one
        } else {
            [&ns[..], &n.segs[..]].concat()
        };
        let written = format!("{}{}", if n.rooted { "\\" } else { "" }, n.segs.join("\\"));
        if n.kind == php::PhpNameKind::Constant {
            if path.len() > 1 {
                return Err(format!(
                    "lift: line {}: `{written}` is a constant of a namespace, which has no phorj form",
                    n.line
                ));
            }
            continue;
        }
        let of_php_class = |path: &[String]| {
            !function && path.len() == 1 && crate::php_names::is_php_builtin_class_name(&path[0])
        };
        let used = imported
            .iter()
            .find(|(_, p)| same(p, &path) && !of_php_class(p));
        let local = used.map_or(last, |(local, _)| local);
        let of_php = if function {
            draft_takes(local)
        } else {
            crate::php_names::is_php_builtin_class_name(local)
        };
        if of_php && !same(&path, std::slice::from_ref(local)) {
            return Err(format!(
                "lift: line {}: `{written}` is `{}` here, and a draft takes `{local}` for PHP's own. Write `\\{local}` if \
                 PHP's is meant, else rename it.",
                n.line,
                path.join("\\")
            ));
        }
        // A global name the namespace has too, or an enum's method the draft makes a function of: it would find that one.
        let of_enum = function
            && !declared
            && !draft_takes(last)
            && CURRENT.with(|c| {
                let c = c.borrow();
                c.lowered.iter().any(|name| name.eq_ignore_ascii_case(last))
            });
        let hidden = of_enum || (path.len() == 1 && !ns.is_empty() && declared);
        let other = known.entry(local.clone()).or_insert_with(|| path.clone());
        if hidden || !same(other, &path) {
            return Err(format!(
                "lift: line {}: `{written}` is not what `{local}` means in the rest of this file or its namespace, and a \
                 draft has one meaning for a name. Import it under another name (`use … as Other;`), or rename the \
                 other one.",
                n.line
            ));
        }
    }
    Ok(())
}

/// The functions of PHP the lifter writes in its own way, beside those a native of phorj's stands for
/// (`native::lift_of`).
const SHAPED: [&str; 14] = [
    "array_filter",
    "array_map",
    "array_merge",
    "array_unshift",
    "array_values",
    "explode",
    "implode",
    "in_array",
    "join",
    "preg_match",
    "preg_match_all",
    "sprintf",
    "str_replace",
    "usort",
];

/// Whether a draft has something of phorj's own for a call of `name`, whoever declares it. Every other function PHP
/// has is copied, so the draft finds the one of the project.
pub(in crate::lift) fn draft_takes(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    SHAPED.contains(&name.as_str()) || crate::native::lift_of(&name).is_some()
}

/// Refuse a name the draft copies as it is, of PHP's own function `name`, where the draft's package has a function of that name
/// that PHP does not see here: a method of an enum becomes one, and the entry's own are in `package Main`.
pub(in crate::lift::lifter) fn refuse_enum_method(name: &str) -> Result<(), String> {
    let taken = CURRENT.with(|c| {
        let c = c.borrow();
        let is = |all: &BTreeSet<String>| all.iter().any(|n| n.eq_ignore_ascii_case(name));
        (is(&c.lowered) || is(&c.php_of_entry)) && !is(&c.declared)
    });
    if taken {
        return Err(format!(
            "lift: `{name}(…)` is PHP's own function, and the draft has another function `{name}` beside it (the method of an \
             enum becomes one, and the entry file lands in `package Main`): the call would find that one. Rename it and \
             re-run."
        ));
    }
    Ok(())
}

/// Refuse a class of the project with the name of a module of phorj's own that this draft imports: `Math` beside
/// `abs(…)`, which is `Core.Math`'s. Where the class is in another file, only when this one names it.
pub(in crate::lift::lifter) fn refuse_named_like_an_import(
    prog: &php::PhpProgram,
    imports: &[Item],
) -> Result<(), String> {
    let named = |name: &str| {
        let own = prog.items.iter().filter_map(php::php_item_name);
        let there = prog
            .names
            .iter()
            .filter(|n| n.kind == php::PhpNameKind::Class);
        own.chain(there.filter_map(|n| Some(n.segs.last()?.as_str())))
            .any(|n| n.eq_ignore_ascii_case(name))
    };
    for i in imports {
        let Item::Import { path, .. } = i else {
            continue;
        };
        let name = path.last().map_or("", String::as_str);
        if name == "Entry" {
            continue; // read in an attribute only, where a class is never meant
        }
        let of_project = CURRENT.with(|c| {
            let mut all = c.borrow().types.clone().into_iter();
            all.any(|(home, n)| home == prog.namespace && n == name)
        });
        let used = prog.uses.iter().any(|u| {
            u.path.len() > 1
                && u.alias
                    .as_ref()
                    .or(u.path.last())
                    .is_some_and(|l| l == name)
        });
        // Neither here nor in a file read with this one, and no class of PHP's: `\Math::abs(…)`.
        let elsewhere = !crate::php_names::is_php_builtin_class_name(name)
            && prog.names.iter().any(|n| {
                n.kind == php::PhpNameKind::Class && n.segs.last().is_some_and(|l| l == name)
            });
        if elsewhere || (of_project || used) && named(name) {
            return Err(one_name_for_two(name, &path.join(".")));
        }
    }
    Ok(())
}

/// The refusal of a draft that imports `import` of phorj's own beside a type `name`.
pub(in crate::lift::lifter) fn one_name_for_two(name: &str, import: &str) -> String {
    format!(
        "lift: this file sees a type `{name}` (its own, one beside it, or one it names), and the draft imports phorj's own \
         `{import}`, so one name would mean both. Rename the type and re-run; one from a `use` can be imported under \
         another name instead (`use … as Other;`)."
    )
}
