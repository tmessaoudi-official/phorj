//! DEC-760 / DEC-769 — the generator behind `Json.decode<T>` and `Json.encode`: one reader and one
//! writer per type the program converts, written as phorj source and parsed like a prelude, so the
//! checker, every engine and the transpiler treat them as code the user could have written. The rules and
//! the refusals are in `checker/json_codec.rs`.
//!
//! A class or enum of a package is named `Acme\Model\Repo` after loading, which is not source syntax:
//! the text says `PhorjType<i>` and the token is renamed after lexing.

use super::*;
use crate::ast::{Expr, Item, Program, Stmt};
use crate::checker::json_codec::{json_codecs_of, json_entry_name, json_label, JsonField};
use crate::types::Ty;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

/// What every generated reader and writer is built from.
const SUPPORT: &str = include_str!("json_codec_support.phg");

/// Add the readers and writers `program` asks for; unchanged when it asks for none.
pub(super) fn expand_json_codecs(program: Program, test_mode: bool) -> Program {
    let Some(codecs) = json_codecs_of(&program, test_mode) else {
        return program;
    };
    let mut g = Gen {
        program: &program,
        classes: &codecs.classes,
        names: Vec::new(),
        src: SUPPORT.to_string(),
        done: BTreeSet::new(),
        defaults: Vec::new(),
    };
    for need in &codecs.needs {
        g.entry(need);
    }
    let (src, names, defaults) = (g.src, g.names, g.defaults);
    let mut items = parse_generated(&src, &names)
        .unwrap_or_else(|e| unreachable!("generated JSON code does not parse: {e}\n{src}"));
    for (function, param, value) in defaults {
        set_default(&mut items, &function, param, value);
    }
    let entries = codecs.needs.iter().map(json_entry_name).collect();
    let used = reached(&items, entries);
    items.retain(|it| match it {
        Item::Function(f) => used.contains(&f.name),
        _ => true,
    });
    let mut program = program;
    program.items.extend(items);
    program
}

/// The functions `entries` call, directly or not: the rest of the support code stays out of the program.
fn reached(items: &[Item], entries: Vec<String>) -> BTreeSet<String> {
    let bodies: BTreeMap<&str, &[Stmt]> = items
        .iter()
        .filter_map(|it| match it {
            Item::Function(f) => Some((f.name.as_str(), f.body.as_slice())),
            _ => None,
        })
        .collect();
    let mut used = BTreeSet::new();
    let mut queue = entries;
    while let Some(name) = queue.pop() {
        let Some(body) = bodies.get(name.as_str()) else {
            continue;
        };
        if !used.insert(name) {
            continue;
        }
        let named = std::cell::RefCell::new(Vec::new());
        crate::ast::any_expr_in_stmts(body, &|e| {
            if let Expr::Ident(n, _) = e {
                named.borrow_mut().push(n.clone());
            }
            false
        });
        queue.extend(named.into_inner());
    }
    used
}

struct Gen<'a> {
    program: &'a Program,
    classes: &'a BTreeMap<String, Vec<JsonField>>,
    /// The type behind each `PhorjType<i>`.
    names: Vec<String>,
    src: String,
    /// Functions already written (or being written: a class may hold itself).
    done: BTreeSet<String>,
    /// `(function, parameter index, default)`: a default is an expression of the user's program, put in
    /// the parsed code as it is.
    defaults: Vec<(String, usize, Expr)>,
}

impl Gen<'_> {
    fn entry(&mut self, need: &crate::checker::json_codec::JsonNeed) {
        let name = json_entry_name(need);
        if !self.done.insert(name.clone()) {
            return;
        }
        let ty = self.type_text(&need.ty);
        let part = self.function(&need.ty, need.decode);
        let text = if need.decode {
            format!(
                "function {name}(string text): Result<{ty}, JsonError> \
                 {{ return phorjJsonDecode(text, {part}); }}\n"
            )
        } else {
            format!(
                "function {name}({ty} value): string \
                 {{ return PhorjJson.stringify({part}(value)); }}\n"
            )
        };
        self.src.push_str(&text);
    }

    /// The type as source, with a placeholder for a class or enum.
    fn type_text(&mut self, ty: &Ty) -> String {
        match ty {
            Ty::Optional(t) => format!("{}?", self.type_text(t)),
            Ty::List(t) => format!("List<{}>", self.type_text(t)),
            Ty::Map(_, t) => format!("Map<string, {}>", self.type_text(t)),
            Ty::Named(n, _) if n != "Json" => {
                let i = self.names.iter().position(|x| x == n).unwrap_or_else(|| {
                    self.names.push(n.clone());
                    self.names.len() - 1
                });
                format!("PhorjType{i}")
            }
            other => other.to_string(),
        }
    }

    /// The name of `ty`'s reader or writer, written first when it is new.
    fn function(&mut self, ty: &Ty, read: bool) -> String {
        let verb = if read { "Read" } else { "Write" };
        let name = format!("phorjJson{verb}{}", json_label(ty));
        let built_in = match ty {
            Ty::Named(n, _) => n == "Json",
            Ty::Optional(_) | Ty::List(_) | Ty::Map(..) => false,
            _ => true,
        };
        if built_in || !self.done.insert(name.clone()) {
            return name;
        }
        let text = self.type_text(ty);
        let body = match ty {
            Ty::Optional(t) => self.wrapper("Optional", t, read),
            Ty::List(t) => self.wrapper("List", t, read),
            Ty::Map(_, t) => self.wrapper("Map", t, read),
            Ty::Named(n, _) => match self.classes.get(n) {
                Some(fields) if read => self.read_class(&name, &text, fields),
                Some(fields) => self.write_class(fields),
                None => self.convert_enum(n, &text, read),
            },
            _ => unreachable!("built in"),
        };
        let head = if read {
            format!("function {name}(Json value, string at): {text} throws JsonError")
        } else {
            format!("function {name}({text} value): Json")
        };
        self.src.push_str(&format!("{head} {{ {body} }}\n"));
        name
    }

    fn wrapper(&mut self, kind: &str, inner: &Ty, read: bool) -> String {
        let part = self.function(inner, read);
        if read {
            format!("return phorjJsonRead{kind}(value, at, {part})?;")
        } else {
            format!("return phorjJsonWrite{kind}(value, {part});")
        }
    }

    fn read_class(&mut self, name: &str, text: &str, fields: &[JsonField]) -> String {
        let mut args = Vec::new();
        for (i, f) in fields.iter().enumerate() {
            let read = self.function(&f.ty, true);
            let key = &f.name;
            // A nullable parameter's absent key is `null`; a default replaces this arm after parsing.
            let absent = match (&f.default, &f.ty) {
                (Some(value), _) => {
                    self.defaults.push((name.to_string(), i, value.clone()));
                    "null".to_string()
                }
                (None, Ty::Optional(_)) => "null".to_string(),
                (None, ty) => format!(
                    "phorjJsonRefuse(phorjJsonAt(at, \"{key}\"), \"{}\", \"nothing\")?",
                    self.wanted(ty)
                ),
            };
            args.push(format!(
                "match (PhorjMap.get(fields, \"{key}\")) {{ null => {absent}, \
                 found => {read}(found, phorjJsonAt(at, \"{key}\"))? }}"
            ));
        }
        format!(
            "Map<string, Json> fields = phorjJsonReadObject(value, at)?; return new {text}({});",
            args.join(", ")
        )
    }

    fn write_class(&mut self, fields: &[JsonField]) -> String {
        let mut out = "mutable Map<string, Json> fields = new Map<string, Json>(); ".to_string();
        for f in fields {
            let write = self.function(&f.ty, false);
            let _ = write!(out, "fields[\"{0}\"] = {write}(value.{0}); ", f.name);
        }
        out + "return new Json.Object(fields);"
    }

    fn convert_enum(&self, name: &str, text: &str, read: bool) -> String {
        let variants = self.variants(name);
        let mut arms = String::new();
        if !read {
            for v in &variants {
                let _ = write!(arms, "{text}.{v}() => \"{v}\", ");
            }
            return format!("return new Json.String(match (value) {{ {arms} }});");
        }
        for v in &variants {
            let _ = write!(arms, "\"{v}\" => new {text}.{v}(), ");
        }
        format!(
            "string name = match (value) {{ Json.String(s) => s, \
             default => phorjJsonRefuse(at, \"{wanted}\", phorjJsonKind(value))? }}; \
             return match (name) {{ {arms} default => \
             phorjJsonRefuse(at, \"{wanted}\", \"\\\"{{name}}\\\"\")? }};",
            wanted = one_of(&variants)
        )
    }

    /// The enum's variant names, in declaration order.
    fn variants(&self, name: &str) -> Vec<String> {
        self.program
            .items
            .iter()
            .find_map(|it| match it {
                Item::Enum(e) if e.name == name => {
                    Some(e.variants.iter().map(|v| v.name.clone()).collect())
                }
                _ => None,
            })
            .unwrap_or_default()
    }

    /// What an absent key's message says was expected.
    fn wanted(&self, ty: &Ty) -> String {
        match ty {
            Ty::List(_) => "list".into(),
            Ty::Map(..) => "object".into(),
            Ty::Named(n, _) if n == "Json" => "a value".into(),
            Ty::Named(n, _) if self.classes.contains_key(n) => "object".into(),
            Ty::Named(n, _) => one_of(&self.variants(n)),
            other => other.to_string(),
        }
    }
}

fn one_of(variants: &[String]) -> String {
    match variants {
        [only] => only.clone(),
        _ => format!("one of {}", variants.join(", ")),
    }
}

/// Lex and parse the generated text, its offsets out of every source file's and prelude's range (the
/// checker keys its rewrites by offset, see `lex_parse_injected`).
fn parse_generated(src: &str, names: &[String]) -> Result<Vec<Item>, String> {
    let mut tokens = lex(src).map_err(|e| e.render(src))?;
    for t in &mut tokens {
        t.shift_start(super::prelude_spans::GENERATED_SPAN_BASE);
        if let crate::token::TokenKind::Ident(name) = &mut t.kind {
            // The names of the module qualifiers no user code can spell (DEC-459).
            if name == "PhorjJson" || name == "PhorjMap" || name == "PhorjList" {
                name.push_str(super::prelude_spans::PRELUDE_ALIAS_SUFFIX);
            } else if let Some(real) = name
                .strip_prefix("PhorjType")
                .and_then(|i| i.parse::<usize>().ok())
                .and_then(|i| names.get(i))
            {
                *name = real.clone();
            }
        }
    }
    let program = Parser::new(tokens)
        .parse_program()
        .map_err(|e| e.render(src))?;
    Ok(program.items)
}

/// Put a parameter's default in the `null` arm [`Gen::read_class`] wrote for it.
fn set_default(items: &mut [Item], function: &str, param: usize, value: Expr) {
    let body = items.iter_mut().find_map(|it| match it {
        Item::Function(f) if f.name == function => Some(&mut f.body),
        _ => None,
    });
    let call = body.and_then(|b| match b.last_mut() {
        Some(Stmt::Return {
            value: Some(Expr::New(inner, _)),
            ..
        }) => Some(&mut **inner),
        _ => None,
    });
    let written = match call {
        Some(Expr::Call { args, .. }) => args.get_mut(param),
        _ => None,
    };
    let arm = match written {
        Some(Expr::Match { arms, .. }) => arms.first_mut(),
        _ => None,
    };
    match arm {
        Some(arm) => arm.body = value,
        None => unreachable!("the reader `{function}` has no arm for parameter {param}"),
    }
}
