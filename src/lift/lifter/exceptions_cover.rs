//! PHP lifter — what a `catch` clause TAKES. PHP catches by ancestry, and its builtin exceptions form a
//! tree; the phorj types they lift onto (`exceptions.rs`) are flat. So a clause that names a parent
//! class lifts to the union of the types its subclasses lift onto, and `catch (\Exception $e)` to
//! `catch (Error e)`, which takes every error.
//!
//! The flat set is smaller than PHP's, so two PHP classes can land on one phorj type and an error then
//! reaches another clause than it does in PHP. Each `try` is therefore compared for every exception
//! class the program names: where the two languages pick different clauses, or where the clause waits
//! for a fault phorj does not let a program catch, the draft carries a `// CANNOT LIFT:` note.

use super::exceptions::{visit_exception_sites, Site};
use super::mappings::strip_root_ns;
use crate::lift::ast as php;
use crate::native::error_prelude::phorj_error_for_php_exception as mapped;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

/// PHP's builtin exception classes, each with its parent. The root is `Throwable`.
const BUILTINS: &[(&str, &str)] = &[
    ("Exception", "Throwable"),
    ("ErrorException", "Exception"),
    ("JsonException", "Exception"),
    ("LogicException", "Exception"),
    ("BadFunctionCallException", "LogicException"),
    ("BadMethodCallException", "BadFunctionCallException"),
    ("DomainException", "LogicException"),
    ("InvalidArgumentException", "LogicException"),
    ("LengthException", "LogicException"),
    ("OutOfRangeException", "LogicException"),
    ("RuntimeException", "Exception"),
    ("OutOfBoundsException", "RuntimeException"),
    ("OverflowException", "RuntimeException"),
    ("RangeException", "RuntimeException"),
    ("UnderflowException", "RuntimeException"),
    ("UnexpectedValueException", "RuntimeException"),
    ("Error", "Throwable"),
    ("ArithmeticError", "Error"),
    ("DivisionByZeroError", "ArithmeticError"),
    ("AssertionError", "Error"),
    ("TypeError", "Error"),
    ("ArgumentCountError", "TypeError"),
    ("ValueError", "Error"),
    ("UnhandledMatchError", "Error"),
];

/// The most classes one name is read as.
const MAX_LINES: usize = 64;

/// The phorj type that takes every error.
const ANY_ERROR: &str = "Error";

/// The exception classes one program works with.
#[derive(Clone, Debug, Default)]
pub(in crate::lift) struct Exceptions {
    /// Every class the program declares, by leaf name, with the parent as written: several where classes of
    /// two namespaces share the name.
    classes: BTreeMap<String, BTreeSet<Option<String>>>,
    /// The builtin classes the program makes objects of.
    made: BTreeSet<&'static str>,
    /// The builtin classes it extends.
    bases: BTreeSet<&'static str>,
}

thread_local! {
    /// The directory lift's whole tree; empty for a single file.
    static PROJECT: RefCell<Exceptions> = RefCell::default();
    /// The file being lifted, with the project around it.
    static CURRENT: RefCell<Exceptions> = RefCell::default();
    static NOTES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

impl Exceptions {
    pub(in crate::lift) fn extend(&mut self, other: Exceptions) {
        for (name, parents) in other.classes {
            self.classes.entry(name).or_default().extend(parents);
        }
        self.made.extend(other.made);
        self.bases.extend(other.bases);
    }

    /// `class` and its ancestors in PHP, nearest first; a builtin in PHP's own spelling. One line for each
    /// class the name may be.
    fn php_lines(&self, class: &str) -> BTreeSet<Vec<String>> {
        let mut done = BTreeSet::new();
        let mut open = vec![(Vec::new(), Some(class.to_string()))];
        while let Some((mut line, next)) = open.pop() {
            let known = next.as_deref().map(|c| (builtin(c), leaf(c).to_string()));
            match known {
                Some((Some(b), _)) => {
                    line.extend(ancestry(b).map(str::to_string));
                    done.insert(line);
                }
                // `class A extends A`, where the parent is of another namespace or PHP refuses it.
                Some((None, l)) if !line.contains(&l) && open.len() < MAX_LINES => {
                    let parents = self.classes.get(&l).cloned().unwrap_or_default();
                    line.push(l);
                    if parents.is_empty() {
                        done.insert(line);
                    } else {
                        open.extend(parents.into_iter().map(|p| (line.clone(), p)));
                    }
                }
                _ => {
                    done.insert(line);
                }
            }
        }
        done
    }

    /// The phorj types an object of the PHP class with the ancestors `php_line` is caught as, nearest first.
    fn phorj_line(php_line: &[String]) -> Vec<String> {
        let mut line = Vec::new();
        for c in php_line {
            match builtin(c) {
                Some(b) => {
                    line.push(mapped(b).unwrap_or(b).to_string());
                    line.push(ANY_ERROR.to_string());
                    break;
                }
                None => line.push(c.clone()),
            }
        }
        line
    }

    /// The phorj types a clause naming the PHP class `name` takes, the class's own first.
    fn cover(&self, name: &str) -> Vec<String> {
        let Some(b) = builtin(name) else {
            return vec![super::exceptions::phorj_error_name(name)];
        };
        if matches!(b, "Throwable" | "Exception") {
            return vec![ANY_ERROR.to_string()];
        }
        let own = mapped(b).unwrap_or(b);
        let below: BTreeSet<&str> = BUILTINS
            .iter()
            .filter(|(c, _)| is_a(c, b))
            .filter_map(|(c, _)| mapped(c))
            .filter(|t| *t != own)
            // A type only unnamed subclasses lead to is left out when the program makes an exception
            // PHP does NOT catch here and that lifts onto the same type: that one is known to arrive.
            .filter(|t| {
                let onto = |inside: bool| {
                    self.made
                        .union(&self.bases)
                        .any(|m| mapped(m) == Some(*t) && is_a(m, b) == inside)
                };
                onto(true) || !onto(false)
            })
            .collect();
        std::iter::once(own)
            .chain(below)
            .map(str::to_string)
            .collect()
    }

    fn clause(&self, types: &[String]) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for t in types.iter().flat_map(|t| self.cover(t)) {
            if !out.contains(&t) {
                out.push(t);
            }
        }
        if out.iter().any(|t| t == ANY_ERROR) {
            return vec![ANY_ERROR.to_string()];
        }
        out
    }

    /// The notes one `try` needs, in the order of its clauses, then of the class names.
    fn notes(&self, catches: &[php::PhpCatch]) -> Vec<String> {
        let mut out = Vec::new();
        let mut arriving: BTreeSet<String> = self.made.iter().map(|m| m.to_string()).collect();
        arriving.extend(self.classes.keys().cloned());
        for t in catches.iter().flat_map(|c| &c.types) {
            let Some(b) = builtin(t) else { continue };
            if is_a(b, "Error") || b == "Throwable" {
                out.push(format!(
                    "// CANNOT LIFT: `catch ({b})` also takes the faults PHP raises by itself, such as a \
                     division by zero or an argument of the wrong type. Phorj stops the program there and \
                     runs no `catch`.\n"
                ));
            }
            if self.cover(b) != [ANY_ERROR] {
                arriving.insert(b.to_string());
            }
        }
        let covers: Vec<Vec<String>> = catches.iter().map(|c| self.clause(&c.types)).collect();
        let lines = arriving
            .iter()
            .flat_map(|class| self.php_lines(class).into_iter().map(move |l| (class, l)));
        for (class, line) in lines {
            if !line.iter().any(|c| c == "Throwable") {
                continue; // no exception, or one whose ancestry this program does not show
            }
            let in_php = catches
                .iter()
                .position(|c| c.types.iter().any(|t| line.contains(&php_name(t))));
            let phorj_line = Exceptions::phorj_line(&line);
            let in_draft = covers
                .iter()
                .position(|c| c.iter().any(|t| phorj_line.contains(&leaf(t).to_string())));
            if in_php == in_draft {
                continue;
            }
            let clause = |at: Option<usize>| match at {
                Some(i) => {
                    let types: Vec<String> = catches[i].types.iter().map(|t| php_name(t)).collect();
                    format!("`catch ({})`", types.join(" | "))
                }
                None => "no `catch`".to_string(),
            };
            let becomes = phorj_line
                .iter()
                .find(|t| crate::native::error_prelude::is_standard_error(t))
                .map_or("another type", String::as_str);
            out.push(format!(
                "// CANNOT LIFT: a thrown `{class}` reaches {} in PHP and {} in this draft, where it is \
                 caught as `{becomes}`. Give it an error class of its own, or merge the clauses.\n",
                clause(in_php),
                clause(in_draft),
            ));
        }
        out
    }
}

/// The builtin class `name` names, in PHP's spelling (PHP class names ignore letter case).
fn builtin(name: &str) -> Option<&'static str> {
    let name = strip_root_ns(name);
    if name.eq_ignore_ascii_case("Throwable") {
        return Some("Throwable");
    }
    BUILTINS
        .iter()
        .map(|(c, _)| *c)
        .find(|c| c.eq_ignore_ascii_case(name))
}

/// `class` and its ancestors, up to `Throwable`.
fn ancestry(class: &'static str) -> impl Iterator<Item = &'static str> {
    std::iter::successors(Some(class), |c| {
        BUILTINS.iter().find(|(b, _)| b == c).map(|(_, p)| *p)
    })
}

pub(super) fn is_builtin(class: &str) -> bool {
    builtin(class).is_some()
}

fn is_a(class: &str, ancestor: &str) -> bool {
    builtin(class).is_some_and(|c| ancestry(c).any(|a| a == ancestor))
}

fn leaf(name: &str) -> &str {
    name.rsplit('\\').next().unwrap_or(name)
}

/// A class name as [`Exceptions::php_line`] spells it.
fn php_name(name: &str) -> String {
    builtin(name).unwrap_or_else(|| leaf(name)).to_string()
}

/// What one parsed PHP file declares and makes.
pub(in crate::lift) fn exceptions_of(prog: &php::PhpProgram) -> Exceptions {
    let mut out = Exceptions::default();
    for item in &prog.items {
        if let php::PhpItem::Class(c) = item {
            let parent = BTreeSet::from([c.extends.clone()]);
            out.classes.insert(c.name.clone(), parent);
        }
    }
    visit_exception_sites(prog, &mut |class, site| {
        let Some(b) = builtin(class) else { return };
        match site {
            Site::Made => out.made.insert(b),
            Site::Base => out.bases.insert(b),
            Site::Caught => false,
        };
    });
    out
}

/// The directory lift's whole-tree seed; an empty one clears it.
pub(in crate::lift) fn set_project_exceptions(all: Exceptions) {
    PROJECT.with(|p| *p.borrow_mut() = all);
}

/// Start one file's lift: what it holds, and the project around it.
pub(in crate::lift) fn begin_file(prog: &php::PhpProgram) {
    let mut all = PROJECT.with(|p| p.borrow().clone());
    let own = exceptions_of(prog);
    // A name the file declares is that class here, whatever another namespace calls so.
    all.classes
        .retain(|name, _| !own.classes.contains_key(name));
    all.extend(own);
    CURRENT.with(|c| *c.borrow_mut() = all);
    NOTES.with(|n| n.borrow_mut().clear());
}

/// The phorj types a clause with these PHP types lifts to.
pub(in crate::lift) fn clause_types(types: &[String]) -> Vec<String> {
    CURRENT.with(|c| c.borrow().clause(types))
}

/// Keep what one `try` cannot say in phorj, for the head of the draft.
pub(in crate::lift) fn note_try(catches: &[php::PhpCatch]) {
    let new = CURRENT.with(|c| c.borrow().notes(catches));
    NOTES.with(|n| {
        let mut n = n.borrow_mut();
        for note in new {
            if !n.contains(&note) {
                n.push(note);
            }
        }
    });
}

/// The function `name` throws an error it caught as `Error`, which phorj's `throws` cannot say.
pub(in crate::lift) fn note_rethrown(name: &str) {
    let note = format!(
        "// CANNOT LIFT: `{name}` throws a caught `Error` on, and its `try` calls a method whose errors \
         the PHP source does not say. Name them in the `throws` of `{name}`.\n"
    );
    NOTES.with(|n| {
        let mut n = n.borrow_mut();
        if !n.contains(&note) {
            n.push(note);
        }
    });
}

/// The notes of the file lifted last.
pub(in crate::lift) fn take_notes() -> String {
    NOTES.with(|n| std::mem::take(&mut *n.borrow_mut()).concat())
}

#[cfg(test)]
#[path = "exceptions_cover_tests.rs"]
mod tests;
