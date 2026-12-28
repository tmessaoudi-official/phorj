//! Directory lift — which composer packages a PHP file depends on.

use super::VendorRef;

/// Collect this file's VENDOR references (and the symbols it declares).
///
/// Deliberately driven by the PHP `use` list and attribute names rather than by type analysis: a `use` IS
/// the file's own statement of what it depends on, so the answer is exact and needs no resolution of
/// expression types. A reference count is accumulated per FQN so the report can rank the worklist.
pub(super) fn scan_vendor(
    src: &str,
    composer: &super::discover::Composer,
    out: &mut Vec<VendorRef>,
    declared: &mut Vec<String>,
) {
    let Ok((toks, docs)) = crate::lift::lexer::lex_php_with_docs(src) else {
        return;
    };
    let uses = match crate::lift::parser::parse_php_with_docs(toks.clone(), docs) {
        Ok(prog) => {
            let ns = prog.namespace.join("\\");
            for item in &prog.items {
                if let Some(name) = crate::lift::ast::php_item_name(item) {
                    declared.push(if ns.is_empty() {
                        name.to_string()
                    } else {
                        format!("{ns}\\{name}")
                    });
                }
            }
            prog.uses.iter().map(|u| u.path.join("\\")).collect()
        }
        // The file is outside the Tier-1 subset — but its DEPENDENCIES are still knowable, and this is the
        // case where knowing them matters most. Read the file-level `use` block off the token stream.
        Err(_) => file_level_uses(&toks),
    };
    for fqn in uses {
        // An app-namespace `use` is a sibling reference — exactly what the directory lift fixes.
        if composer.is_app_namespace(&fqn) {
            continue;
        }
        match out.iter_mut().find(|v| v.fqn == fqn) {
            Some(v) => v.refs += 1,
            None => out.push(VendorRef {
                package: composer.package_of(&fqn).map(str::to_string),
                fqn,
                refs: 1,
            }),
        }
    }
}

/// The `use A\B\C;` paths in a file's FILE-LEVEL import block, read straight off the tokens so a file the
/// parser rejects still reports its dependencies.
///
/// Scanning STOPS at the first `class`/`interface`/`trait`/`enum`/`function` keyword, which is what keeps a
/// class-body `use SomeTrait;` (trait composition — a different meaning of the same keyword) out of the
/// import list. PSR-12 puts every import above the first declaration, so nothing real is missed.
fn file_level_uses(toks: &[crate::lift::lexer::PTokenSpanned]) -> Vec<String> {
    use crate::lift::lexer::PTok;
    let mut out = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        match &toks[i].tok {
            PTok::Ident(k)
                if matches!(
                    k.as_str(),
                    "class" | "interface" | "trait" | "enum" | "function"
                ) =>
            {
                break;
            }
            PTok::Ident(k) if k == "use" => {
                i += 1;
                // `use function f;` / `use const K;` import a symbol, not a type — not a class dependency.
                if matches!(&toks[i].tok, PTok::Ident(k) if k == "function" || k == "const") {
                    while i < toks.len() && !matches!(toks[i].tok, PTok::Semi) {
                        i += 1;
                    }
                    continue;
                }
                let end = (i..toks.len())
                    .find(|&j| matches!(toks[j].tok, PTok::Semi))
                    .unwrap_or(toks.len());
                names_of_use(&toks[i..end], &mut out);
                i = end;
            }
            _ => i += 1,
        }
    }
    out
}

/// The names one `use` statement imports: `A\B, C as D` and `A\{B, C\D}` list several.
fn names_of_use(toks: &[crate::lift::lexer::PTokenSpanned], out: &mut Vec<String>) {
    use crate::lift::lexer::PTok;
    let mut group: Vec<String> = Vec::new(); // what stands before `{`
    let mut segs: Vec<String> = Vec::new();
    let mut alias = false;
    // `use A\{function f, const K}` names no class.
    let mut symbol = false;
    let mut end = |segs: &mut Vec<String>, group: &[String], symbol: bool| {
        if !segs.is_empty() && !symbol {
            out.push([group, segs.as_slice()].concat().join("\\"));
        }
        segs.clear();
    };
    for t in toks {
        match &t.tok {
            PTok::Ident(k) if k == "as" => alias = true,
            PTok::Ident(k) if segs.is_empty() && (k == "function" || k == "const") => symbol = true,
            PTok::Ident(seg) if !alias => segs.push(seg.clone()),
            PTok::LBrace => group = std::mem::take(&mut segs),
            PTok::Comma | PTok::RBrace => {
                end(&mut segs, &group, symbol);
                (alias, symbol) = (false, false);
            }
            _ => {}
        }
    }
    end(&mut segs, &group, symbol);
}
