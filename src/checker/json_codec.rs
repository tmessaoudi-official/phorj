//! DEC-760 / DEC-769 — `Json.decode<T>(text)` and `Json.encode(value)`: the checker's half.
//!
//! Both are compile-time expansions: the reader and the writer of a type are ordinary phorj functions
//! generated from its public constructor parameters (`cli::json_codec`), so every engine and the PHP
//! output see plain code and no runtime reflection exists. This file types the two calls, refuses a type
//! that has no JSON form (`E-JSON-TYPE`), records what must be generated ([`Checker::json_codecs`]) and,
//! once the functions are in the program, points the call at them.
//!
//! The rules (lenient on shape, strict on type): the key is the parameter's name; an absent key takes the
//! parameter's default, else `null` when it is nullable, else it is an error; an unknown key is ignored;
//! a value of another type is an error naming the field. Classes, enums, lists and string-keyed maps
//! nest.

use super::*;
use crate::ast::Expr;
use crate::token::{Span, INJECTED_SPAN_BASE};
use crate::types::Ty;

/// A type some call reads from JSON (`decode`) or writes to it.
#[derive(Clone)]
pub(crate) struct JsonNeed {
    pub decode: bool,
    pub ty: Ty,
}

/// One constructor parameter of a class with a JSON form.
#[derive(Clone)]
pub(crate) struct JsonField {
    pub name: String,
    pub ty: Ty,
    pub default: Option<Expr>,
}

/// What the generator needs: the calls' types and the fields of every class reached from them.
#[derive(Default)]
pub(crate) struct JsonCodecs {
    pub needs: Vec<JsonNeed>,
    pub classes: std::collections::BTreeMap<String, Vec<JsonField>>,
    /// Classes and enums of the `Core` modules: they have no JSON form of their own.
    injected: std::collections::HashSet<String>,
}

/// The part of a generated function's name that stands for a type: `ListOfTypeRepo`, `OptionalOfInt`. The
/// `Type` before a class or enum keeps one named `List` or `Object` off the support functions' names, and a
/// name from a package (`Acme\Model\Repo`) carries each segment's length, so two packages cannot meet on one.
pub(crate) fn json_label(ty: &Ty) -> String {
    match ty {
        Ty::Int => "Int".into(),
        Ty::Float => "Float".into(),
        Ty::Bool => "Bool".into(),
        Ty::String => "String".into(),
        Ty::Optional(t) => format!("OptionalOf{}", json_label(t)),
        Ty::List(t) => format!("ListOf{}", json_label(t)),
        Ty::Map(_, t) => format!("MapOf{}", json_label(t)),
        Ty::Named(n, _) if n.contains('\\') => {
            n.split('\\').map(|s| format!("N{}{s}", s.len())).collect()
        }
        Ty::Named(n, _) if n == "Json" => n.clone(),
        Ty::Named(n, _) => format!("Type{n}"),
        other => unreachable!("no JSON form for {other:?}: refused by json_reach"),
    }
}

/// The generated function a call becomes.
pub(crate) fn json_entry_name(need: &JsonNeed) -> String {
    let verb = if need.decode { "Decode" } else { "Encode" };
    format!("phorjJson{verb}{}", json_label(&need.ty))
}

impl JsonCodecs {
    pub(super) fn note_injected(&mut self, program: &Program) {
        for it in &program.items {
            let (name, span) = match it {
                crate::ast::Item::Class(c) => (&c.name, c.span),
                crate::ast::Item::Enum(e) => (&e.name, e.span),
                _ => continue,
            };
            if span.start >= INJECTED_SPAN_BASE {
                self.injected.insert(name.clone());
            }
        }
    }
}

impl Checker {
    pub(super) fn is_json_codec(name: &str) -> bool {
        name == "decode" || name == "encode"
    }

    /// Type `Json.decode<T>(text)` / `Json.encode(value)`, whatever route reached it.
    pub(super) fn check_json_codec(
        &mut self,
        name: &str,
        args: &[Expr],
        tf: &[Ty],
        span: Span,
    ) -> Ty {
        let decode = name == "decode";
        let ret = |t: Ty| {
            if decode {
                Ty::Named(
                    "Result".into(),
                    vec![t, Ty::Named("JsonError".into(), vec![])],
                )
            } else {
                Ty::String
            }
        };
        let arg_tys: Vec<Ty> = args.iter().map(|a| self.check_expr(a)).collect();
        let [arg_ty] = arg_tys.as_slice() else {
            self.err(
                span,
                format!("`Json.{name}` expects 1 argument, got {}", args.len()),
            );
            return Ty::Error;
        };
        let ty = if decode {
            if !matches!(arg_ty, Ty::Error) && !self.ty_assignable(arg_ty, &Ty::String) {
                self.err(
                    span,
                    format!("`Json.decode` reads a `string`, found `{arg_ty}`"),
                );
            }
            let [ty] = tf else {
                self.err_coded(
                    span,
                    "`Json.decode` needs the type to read, exactly one, in angle brackets",
                    "E-JSON-DECODE-NO-TYPE",
                    Some("write `Json.decode<Repo>(text)`".into()),
                );
                return Ty::Error;
            };
            ty.clone()
        } else {
            self.reject_turbofish(tf, "encode", span);
            arg_ty.clone()
        };
        if matches!(ty, Ty::Error) {
            return ret(Ty::Error);
        }
        if let Err(why) = self.json_reach(&ty, "") {
            self.err_coded(
                span,
                format!("`Json.{name}`: {why}"),
                "E-JSON-TYPE",
                Some(
                    "a JSON form exists for `int`, `float`, `bool`, `string`, `Json`, an enum whose \
                     variants hold nothing, a class whose constructor parameters are all public and \
                     have one, and their lists, string-keyed maps and nullable forms; convert the \
                     rest by hand with `Json.parse` and `Json.stringify`"
                        .into(),
                ),
            );
            return ret(ty);
        }
        let need = JsonNeed {
            decode,
            ty: ty.clone(),
        };
        let entry = json_entry_name(&need);
        // Absent only in the run that finds out what to generate.
        if self.funcs.contains_key(&entry) {
            self.ufcs_resolutions.insert(
                span.start,
                Expr::Call {
                    callee: Box::new(Expr::Ident(entry, span)),
                    args: args.to_vec(),
                    type_args: Vec::new(),
                    span,
                },
            );
        }
        self.json_codecs.needs.push(need);
        ret(ty)
    }

    /// Whether `ty` and everything it holds has a JSON form, recording the classes on the way. `at` is
    /// the parameter it came from (`Repo.price`), empty for the call's own type.
    fn json_reach(&mut self, ty: &Ty, at: &str) -> Result<(), String> {
        let refuse = |why: &str| {
            Err(if at.is_empty() {
                format!("`{ty}` has no JSON form: {why}")
            } else {
                format!("`{at}` is a `{ty}`, which has no JSON form: {why}")
            })
        };
        match ty {
            Ty::Int | Ty::Float | Ty::Bool | Ty::String => Ok(()),
            Ty::Optional(t) if matches!(**t, Ty::Optional(_)) => refuse("it is nullable twice"),
            Ty::Optional(t) | Ty::List(t) => self.json_reach(t, at),
            Ty::Map(k, t) if matches!(**k, Ty::String) => self.json_reach(t, at),
            Ty::Map(..) => refuse("a JSON object's keys are strings"),
            Ty::Named(n, _) if n == "Json" && self.json_codecs.injected.contains(n) => Ok(()),
            Ty::Named(n, _) if self.json_codecs.injected.contains(n) => {
                refuse("it is a library type, and how to write it is not settled")
            }
            Ty::Named(_, args) if !args.is_empty() => refuse("it is generic"),
            Ty::Named(n, _) => {
                if let Some(e) = self.enums.get(n) {
                    return if e.backing.is_some() {
                        refuse("an enum with values could be written by name or by value")
                    } else if e.variants.values().any(|f| !f.is_empty()) {
                        refuse("a variant holds a value")
                    } else {
                        Ok(())
                    };
                }
                if self.json_codecs.classes.contains_key(n) {
                    return Ok(());
                }
                let Some(c) = self.classes.get(n) else {
                    return refuse("only a class can be built");
                };
                if c.is_abstract {
                    return refuse("it is abstract");
                }
                if !matches!(c.ctor_vis, MemberVis::Public) {
                    return refuse("its constructor is not public");
                }
                if !c.ctor_throws.is_empty() {
                    return refuse("its constructor throws");
                }
                if c.ctor.is_empty() {
                    return refuse("its constructor has no parameter");
                }
                let mut fields = Vec::new();
                for (i, t) in c.ctor.iter().enumerate() {
                    let Some(name) = c.ctor_param_names.get(i) else {
                        return refuse("its constructor's parameter names are not known");
                    };
                    let public = matches!(c.field_vis.get(name), Some((MemberVis::Public, _)));
                    if !public || c.fields.get(name) != Some(t) {
                        return refuse(&format!(
                            "its constructor parameter `{name}` is not a public field"
                        ));
                    }
                    fields.push(JsonField {
                        name: name.clone(),
                        ty: t.clone(),
                        default: c.ctor_defaults.get(i).cloned().flatten(),
                    });
                }
                // Recorded before its fields are walked: a class may hold itself.
                self.json_codecs.classes.insert(n.clone(), fields.clone());
                for f in &fields {
                    let at = format!("{}.{}", n.rsplit('\\').next().unwrap_or(n), f.name);
                    self.json_reach(&f.ty, &at)?;
                }
                Ok(())
            }
            Ty::Decimal => refuse("how to write a decimal is not settled"),
            Ty::Bytes => refuse("JSON holds text, not bytes"),
            Ty::Union(_) | Ty::Intersection(_) => refuse("nothing in the document tells which one"),
            Ty::Param(_) => refuse("the type is not known here"),
            Ty::Set(_) | Ty::FixedList(..) | Ty::Tuple(..) => refuse("use a `List`"),
            Ty::Html
            | Ty::Attr
            | Ty::Void
            | Ty::Empty
            | Ty::Never
            | Ty::Null
            | Ty::Error
            | Ty::Unknown
            | Ty::Function(..) => refuse("it is not data"),
        }
    }
}

/// The codecs a program asks for, or `None` when it asks for none or does not check (the caller's own
/// check reports that).
pub(crate) fn json_codecs_of(program: &Program, test_mode: bool) -> Option<JsonCodecs> {
    let asks = |e: &Expr| match e {
        Expr::Call { callee, .. } => match &**callee {
            Expr::Member { name, .. } => Checker::is_json_codec(name),
            _ => false,
        },
        _ => false,
    };
    let imports = |f: &dyn Fn(&[String]) -> bool| {
        program.items.iter().any(|it| {
            matches!(it, crate::ast::Item::Import { path, .. }
                if path.len() >= 2 && path[0] == "Core" && path[1] == "Json" && f(&path[2..]))
        })
    };
    // `import Core.Json.encode as toJson;` lets the call have any name.
    let by_function = || imports(&|rest| matches!(rest, [f] if Checker::is_json_codec(f)));
    if !by_function() && !(imports(&|_| true) && crate::ast::any_expr(program, &asks)) {
        return None;
    }
    let c = run_checker_mode(program, test_mode);
    (c.errors.is_empty() && !c.json_codecs.needs.is_empty()).then_some(c.json_codecs)
}
