//! Phorj language server (`phg lsp`) — Item D, `docs/specs/2026-06-28-lsp-design.md` (deleted
//! spec; upstream git history).
//!
//! A minimal LSP over stdio so editors show Phorj diagnostics inline. **Hand-rolled** JSON-RPC in
//! `std`: an LSP server is not a security-critical primitive, so the dependency policy excludes
//! `tower-lsp`/`lsp-server`/`serde`. This module owns a tiny total JSON parser (for inbound request
//! bodies), the `Content-Length` framing, the server loop, and the diagnostic mapping. It is internal
//! tooling — **off the byte-identity spine** (it never touches the three execution backends), so it
//! carries no interp/VM/PHP parity risk. Diagnostics reuse the *exact* checker the CLI runs, so
//! editor squiggles equal `phg check`.
//!
//! Capabilities: `publishDiagnostics` (full sync), hover, go-to-definition, completion, document
//! symbols, references, document-highlight, rename, formatting, signature help, folding ranges,
//! workspace symbols — all front-end-only (query layer in
//! `scope.rs`/`symbols.rs`; `occurrences` is the shared references/highlight/rename engine; formatting
//! reuses `crate::format::format` ≡ `phg format`; hover/def are cross-file over open buffers).
//! Completion (`completion.rs`): import-path (Core + project pkgs), member (module natives + instance/
//! `this` declared-type + inherited), stdlib/prelude class members (S3.3e), open-sibling project
//! symbols. Follow-ups: inference; go-to-definition INTO a prelude declaration (it has no file to
//! open — see KNOWN_ISSUES §LSP-PRELUDE-DEFINITION).

mod catalog;
mod class_member;
mod completion;
mod hover_member;
pub(crate) mod keywords;
mod names;
mod prelude_catalog;
mod references;
mod rpc;
mod scope;
mod signature;
mod symbols;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_class_members;
#[cfg(test)]
mod tests_collection_consts;
#[cfg(test)]
mod tests_ctor_once;
#[cfg(test)]
mod tests_deprecated;
#[cfg(test)]
mod tests_hover_tuples;
#[cfg(test)]
mod tests_if_let_guard;
#[cfg(test)]
mod tests_keyword_members;
#[cfg(test)]
mod tests_nonascii;
#[cfg(test)]
mod tests_signature;
#[cfg(test)]
mod tests_test_mode;
#[cfg(test)]
mod tests_throw_expr;
#[cfg(test)]
mod tests_workspace;
mod workspace;

use crate::diagnostic::Diagnostic;
use crate::json::Json;
use crate::parser::Parser;
use crate::tokenizer::lex;
use std::collections::HashMap;
use std::io::{self, BufRead, Write};

pub(crate) use rpc::uri_to_path;
use rpc::{doc_uri, error_response, escape, num, response};

/// The server state: the open documents (URI → full text) and the shutdown flag.
#[derive(Default)]
pub struct Server {
    docs: HashMap<String, String>,
    /// Set by `shutdown`; `exit` then returns the process code (0 if shutdown was requested).
    shutting_down: bool,
}

/// An outbound LSP message body (a JSON string), produced by [`Server::handle`].
type Out = String;

impl Server {
    /// Handle one decoded inbound message, returning zero or more outbound message bodies
    /// (responses keyed by `id`, and/or `publishDiagnostics` notifications). Pure w.r.t. I/O so the
    /// tests can drive it directly without a real editor.
    pub fn handle(&mut self, msg: &Json) -> Vec<Out> {
        let method = msg.get("method").and_then(Json::as_str).unwrap_or("");
        let id = msg.get("id");
        match method {
            "initialize" => vec![response(id, INITIALIZE_RESULT)],
            // Notifications (no `id`): no response, but `didOpen`/`didChange` recompute diagnostics.
            "initialized" | "$/setTrace" => vec![],
            "textDocument/hover" => vec![response(id, &self.hover(msg))],
            "textDocument/definition" => vec![response(id, &self.definition(msg))],
            "textDocument/completion" => vec![response(id, &self.completion(msg))],
            "textDocument/documentSymbol" => vec![response(id, &self.document_symbols(msg))],
            "textDocument/references" => vec![response(id, &self.references(msg))],
            "textDocument/documentHighlight" => vec![response(id, &self.document_highlight(msg))],
            "textDocument/rename" => vec![response(id, &self.rename(msg))],
            "textDocument/formatting" => vec![response(id, &self.formatting(msg))],
            "textDocument/signatureHelp" => vec![response(id, &self.signature_help(msg))],
            "textDocument/foldingRange" => vec![response(id, &self.folding_ranges(msg))],
            "workspace/symbol" => vec![response(id, &self.workspace_symbols(msg))],
            "textDocument/didOpen" => self.on_open(msg),
            "textDocument/didChange" => self.on_change(msg),
            "textDocument/didClose" => {
                if let Some(uri) = doc_uri(msg) {
                    self.docs.remove(&uri);
                }
                vec![]
            }
            "shutdown" => {
                self.shutting_down = true;
                vec![response(id, "null")]
            }
            // An unknown *request* (has an id) gets a MethodNotFound error; an unknown notification is
            // ignored (the LSP spec requires servers to tolerate unknown notifications).
            _ => {
                if let Some(id) = id {
                    vec![error_response(id, -32601, "method not found")]
                } else {
                    vec![]
                }
            }
        }
    }

    /// `true` once `shutdown` has been received — `exit` after this is a clean (code 0) stop.
    pub fn shutting_down(&self) -> bool {
        self.shutting_down
    }

    fn on_open(&mut self, msg: &Json) -> Vec<Out> {
        let Some(td) = msg.get("params").and_then(|p| p.get("textDocument")) else {
            return vec![];
        };
        let (Some(uri), Some(text)) = (
            td.get("uri").and_then(Json::as_str),
            td.get("text").and_then(Json::as_str),
        ) else {
            return vec![];
        };
        self.docs.insert(uri.to_string(), text.to_string());
        vec![self.publish(uri)]
    }

    fn on_change(&mut self, msg: &Json) -> Vec<Out> {
        let Some(uri) = doc_uri(msg) else {
            return vec![];
        };
        // Full document sync: the last content change carries the whole new text.
        let text = msg
            .get("params")
            .and_then(|p| p.get("contentChanges"))
            .and_then(Json::as_array)
            .and_then(|cs| cs.last())
            .and_then(|c| c.get("text"))
            .and_then(Json::as_str);
        if let Some(text) = text {
            self.docs.insert(uri.clone(), text.to_string());
        }
        vec![self.publish(&uri)]
    }

    /// Resolve a `textDocument/{hover,definition,completion}` request to the buffer text, the cursor's
    /// byte offset, the identifier name under the cursor (if any), and the parsed program. `None` if
    /// the document/position can't be located or the buffer doesn't parse.
    fn symbol_at(
        &self,
        msg: &Json,
    ) -> Option<(String, usize, Option<String>, crate::ast::Program)> {
        let uri = doc_uri(msg)?;
        let text = self.docs.get(&uri)?;
        let pos = msg.get("params")?.get("position")?;
        let line = num(pos.get("line"))?;
        let character = num(pos.get("character"))?;
        let offset = symbols::offset_at(text, line, character)?;
        let name = symbols::ident_at(text, offset);
        let tokens = crate::tokenizer::lex(text).ok()?;
        let program = Parser::new(tokens).parse_program().ok()?;
        Some((text.clone(), offset, name, program))
    }

    /// Cross-file resolution (Item D follow-up): search the *other* open documents for a **top-level**
    /// declaration of `name`, returning the first match's `(uri, decl span, that document's text)`.
    /// Used by go-to-definition and hover when a name resolves to neither a local nor a
    /// same-file top-level symbol — i.e. it lives in another open buffer (a same-package sibling file).
    /// Same-file resolution always wins (the caller only falls back here on a local `None`). Other open
    /// buffers are scanned in sorted-uri order so a name declared in two files resolves deterministically.
    fn cross_file_decl(
        &self,
        exclude_uri: &str,
        name: &str,
    ) -> Option<(String, crate::token::Span, String)> {
        let mut uris: Vec<&String> = self
            .docs
            .keys()
            .filter(|u| u.as_str() != exclude_uri)
            .collect();
        uris.sort();
        for uri in uris {
            let text = &self.docs[uri];
            let Ok(tokens) = crate::tokenizer::lex(text) else {
                continue;
            };
            let Ok(program) = Parser::new(tokens).parse_program() else {
                continue;
            };
            if let Some((_kind, span)) = symbols::definition_of(&program, name) {
                return Some((uri.clone(), span, text.clone()));
            }
        }
        None
    }

    /// Resolve the identifier under the cursor to its declaration span: a top-level symbol first, then
    /// a local binding (parameter / `var` / `for` var / `if`-let / `catch` / destructure) of the
    /// enclosing callable. `is_local` distinguishes the two for hover rendering.
    fn resolve_decl(
        offset: usize,
        name: &str,
        program: &crate::ast::Program,
    ) -> Option<(crate::token::Span, bool)> {
        if let Some((_kind, span)) = symbols::definition_of(program, name) {
            return Some((span, false));
        }
        // No top-level match → a local of the enclosing callable (scoped + nearest-preceding).
        scope::local_definition(program, name, offset).map(|sp| (sp, true))
    }

    /// `textDocument/hover` — show the declaration signature of the symbol under the cursor (top-level
    /// or local), or `null`.
    fn hover(&self, msg: &Json) -> String {
        let Some((text, offset, Some(name), program)) = self.symbol_at(msg) else {
            return "null".to_string();
        };
        // A named tuple's FIELD is not a declaration; resolve it against the RECEIVER's type
        // before the declaration lookup, which would otherwise answer with a same-named local.
        if let Some(sig) = hover_member::tuple_field_signature(&text, offset, &name, &program) {
            return Self::hover_markdown(&sig, None);
        }
        // `K.MAX` / `K::twice`: the member of the named class, never a same-named top-level decoy.
        if let Some(span) = class_member::member_span(&text, offset, &name, &program) {
            let doc = crate::doc_comment::doc_markdown_before(&text, span.start);
            return Self::hover_markdown(&symbols::signature_text(&text, span), doc.as_deref());
        }
        match Self::resolve_decl(offset, &name, &program) {
            Some((span, is_local)) => {
                let sig = if is_local {
                    symbols::local_signature_text(&text, span)
                } else {
                    symbols::signature_text(&text, span)
                };
                // A LOCAL has no doc comment: `/** … */` documents a declaration, and a local binding
                // inside a body is not one. Asking anyway would find the enclosing item's doc and
                // misattribute it to the variable.
                let doc = if is_local {
                    None
                } else {
                    crate::doc_comment::doc_markdown_before(&text, span.start)
                };
                Self::hover_markdown(&sig, doc.as_deref())
            }
            // Cross-file: the name is declared in another open document (a same-package sibling).
            None => match self.cross_file_decl(&doc_uri(msg).unwrap_or_default(), &name) {
                Some((_uri, span, other_text)) => {
                    let sig = symbols::signature_text(&other_text, span);
                    // The doc comes from the OTHER file's text, not this buffer's — passing `text` here
                    // would read whatever happens to sit at that offset locally.
                    let doc = crate::doc_comment::doc_markdown_before(&other_text, span.start);
                    Self::hover_markdown(&sig, doc.as_deref())
                }
                None => "null".to_string(),
            },
        }
    }

    /// A hover response: the signature in a `phorj` code fence, with the declaration's doc comment
    /// (DEC-419) rendered as markdown ABOVE it — signature first is deliberate, since that is the part
    /// the reader is usually hovering to check.
    fn hover_markdown(sig: &str, doc: Option<&str>) -> String {
        let body = match doc {
            Some(d) if !d.is_empty() => format!("```phorj\n{sig}\n```\n\n---\n\n{d}"),
            _ => format!("```phorj\n{sig}\n```"),
        };
        format!(
            "{{\"contents\":{{\"kind\":\"markdown\",\"value\":\"{}\"}}}}",
            escape(&body)
        )
    }

    /// `textDocument/definition` — the `Location` of the symbol's declaration (top-level or local), or
    /// `null`. The range spans the declaration's name token (true end-position).
    fn definition(&self, msg: &Json) -> String {
        let Some(uri) = doc_uri(msg) else {
            return "null".to_string();
        };
        let Some((text, offset, Some(name), program)) = self.symbol_at(msg) else {
            return "null".to_string();
        };
        // A tuple field has no declaration site of its own. Falling through would jump to an
        // unrelated local that happens to share the name — a confidently WRONG jump.
        if hover_member::tuple_field_signature(&text, offset, &name, &program).is_some() {
            return "null".to_string();
        }
        let member = class_member::member_span(&text, offset, &name, &program)
            .and_then(|sp| symbols::name_token_span(&text, sp.start, &name));
        match member
            .map(|sp| (sp, false))
            .or_else(|| Self::resolve_decl(offset, &name, &program))
        {
            Some((span, _)) => {
                let (sl, sc) = scope::position_at(&text, span.start);
                let (el, ec) = scope::position_at(&text, span.start + span.len);
                format!(
                    "{{\"uri\":\"{}\",\"range\":{}}}",
                    escape(&uri),
                    range_json(sl, sc, el, ec)
                )
            }
            // Cross-file: jump to a top-level declaration in another open document.
            None => match self.cross_file_decl(&uri, &name) {
                Some((other_uri, span, other_text)) => {
                    let (sl, sc) = scope::position_at(&other_text, span.start);
                    let (el, ec) = scope::position_at(&other_text, span.start + span.len);
                    format!(
                        "{{\"uri\":\"{}\",\"range\":{}}}",
                        escape(&other_uri),
                        range_json(sl, sc, el, ec)
                    )
                }
                None => "null".to_string(),
            },
        }
    }

    /// `textDocument/completion` — **parse-tolerant** (engine in `completion.rs`). Resolves the cursor
    /// to a byte offset from the raw buffer, parses best-effort (never required — completion is invoked
    /// mid-edit, when the buffer rarely parses), and delegates to the completion engine, which infers
    /// import-path / `Qualifier.`-member / general context from the text before the cursor. Returns `[]`
    /// only when the document or position can't be located at all. (Before 2026-07-20 this bailed to
    /// `[]` the moment the buffer didn't parse — i.e. exactly while typing a member access.)
    fn completion(&self, msg: &Json) -> String {
        const EMPTY: &str = "{\"isIncomplete\":false,\"items\":[]}";
        let Some(uri) = doc_uri(msg) else {
            return EMPTY.to_string();
        };
        let Some(text) = self.docs.get(&uri) else {
            return EMPTY.to_string();
        };
        let Some(pos) = msg.get("params").and_then(|p| p.get("position")) else {
            return EMPTY.to_string();
        };
        let (Some(line), Some(character)) = (num(pos.get("line")), num(pos.get("character")))
        else {
            return EMPTY.to_string();
        };
        let Some(offset) = symbols::offset_at(text, line, character) else {
            return EMPTY.to_string();
        };
        // Best-effort parse — completion must work on the incomplete buffers it is invoked on.
        let program = lex(text)
            .ok()
            .and_then(|tokens| Parser::new(tokens).parse_program().ok());
        completion::complete(
            text,
            offset,
            program.as_ref(),
            Some(uri.as_str()),
            &self.docs,
        )
    }

    /// Every occurrence of the identifier under the cursor that resolves to the **same declaration**
    /// (scope-accurate: a shadowing local with the same name elsewhere is excluded). The shared engine
    /// behind references / document-highlight / rename. Returns the matching spans in source order.
    fn occurrences(&self, msg: &Json) -> Option<(String, Vec<crate::token::Span>)> {
        let uri = doc_uri(msg)?;
        let (text, offset, Some(name), program) = self.symbol_at(msg)? else {
            return None;
        };
        let target = Self::resolve_decl(offset, &name, &program)?.0;
        let spans: Vec<crate::token::Span> = symbols::all_ident_spans(&text, &name)
            .into_iter()
            .filter(|sp| {
                Self::resolve_decl(sp.start, &name, &program).map(|(d, _)| d) == Some(target)
            })
            .collect();
        Some((uri, spans))
    }

    /// `textDocument/references` — every use of the symbol under the cursor (declaration included),
    /// as `Location[]`. PROJECT-WIDE for a top-level symbol (DEC-327): the open buffer's
    /// scope-accurate occurrences PLUS a per-request scan of every project `.phg` file (the loader's
    /// discovery roots; open-buffer content wins over disk). Precision note (recorded): cross-file
    /// matching is name-based with per-file local-shadow exclusion — a same-named top-level symbol
    /// in an unrelated package also matches (find-usages is a navigation aid; the checker owns
    /// resolution truth). A LOCAL symbol stays single-buffer, as do rename/highlight.
    fn references(&self, msg: &Json) -> String {
        let Some((uri, spans)) = self.occurrences(msg) else {
            return "[]".to_string();
        };
        let text = self.docs.get(&uri).map(String::as_str).unwrap_or("");
        let mut locs: Vec<String> = spans
            .iter()
            .map(|sp| {
                let (sl, sc) = scope::position_at(text, sp.start);
                let (el, ec) = scope::position_at(text, sp.start + sp.len);
                format!(
                    "{{\"uri\":\"{}\",\"range\":{}}}",
                    escape(&uri),
                    range_json(sl, sc, el, ec)
                )
            })
            .collect();
        // Cross-file leg: only when the cursor symbol is a TOP-LEVEL decl (locals cannot escape
        // their file).
        if let Some((_, offset, Some(name), program)) = self.symbol_at(msg) {
            if matches!(
                Self::resolve_decl(offset, &name, &program),
                Some((_, false))
            ) {
                locs.extend(self.cross_file_references(&uri, &name));
            }
        }
        format!("[{}]", locs.join(","))
    }

    /// `textDocument/documentHighlight` — the same occurrences as references, as `DocumentHighlight[]`
    /// (kind 1 = Text), used by editors to highlight every use when the cursor rests on a symbol.
    fn document_highlight(&self, msg: &Json) -> String {
        let Some((uri, spans)) = self.occurrences(msg) else {
            return "[]".to_string();
        };
        let text = self.docs.get(&uri).map(String::as_str).unwrap_or("");
        let hs: Vec<String> = spans
            .iter()
            .map(|sp| {
                let (sl, sc) = scope::position_at(text, sp.start);
                let (el, ec) = scope::position_at(text, sp.start + sp.len);
                format!("{{\"range\":{},\"kind\":1}}", range_json(sl, sc, el, ec))
            })
            .collect();
        format!("[{}]", hs.join(","))
    }

    /// `textDocument/rename` — a `WorkspaceEdit` replacing every occurrence (declaration + uses) of the
    /// symbol under the cursor with `newName`. Scope-accurate via [`Self::occurrences`].
    fn rename(&self, msg: &Json) -> String {
        let new_name = msg
            .get("params")
            .and_then(|p| p.get("newName"))
            .and_then(Json::as_str)
            .unwrap_or("");
        let Some((uri, spans)) = self.occurrences(msg) else {
            return "null".to_string();
        };
        if new_name.is_empty() || spans.is_empty() {
            return "null".to_string();
        }
        let text = self.docs.get(&uri).map(String::as_str).unwrap_or("");
        let edits: Vec<String> = spans
            .iter()
            .map(|sp| {
                let (sl, sc) = scope::position_at(text, sp.start);
                let (el, ec) = scope::position_at(text, sp.start + sp.len);
                format!(
                    "{{\"range\":{},\"newText\":\"{}\"}}",
                    range_json(sl, sc, el, ec),
                    escape(new_name)
                )
            })
            .collect();
        format!(
            "{{\"changes\":{{\"{}\":[{}]}}}}",
            escape(&uri),
            edits.join(",")
        )
    }

    /// `textDocument/formatting` — run `phg format`'s formatter on the buffer and return a single
    /// whole-document `TextEdit[]`. Reuses [`crate::format::format`] (comment-preserving, meaning-
    /// preserving), so editor-format equals `phg format`. Returns `[]` (no edit) if the buffer doesn't
    /// parse — never corrupts an in-progress file.
    fn formatting(&self, msg: &Json) -> String {
        let Some(uri) = doc_uri(msg) else {
            return "[]".to_string();
        };
        let Some(text) = self.docs.get(&uri) else {
            return "[]".to_string();
        };
        let Ok(formatted) = crate::format::format(text) else {
            return "[]".to_string();
        };
        if formatted == *text {
            return "[]".to_string();
        }
        // One edit replacing the whole document: range [0:0, end-of-buffer).
        let (el, ec) = scope::position_at(text, text.len());
        format!(
            "[{{\"range\":{},\"newText\":\"{}\"}}]",
            range_json(0, 0, el, ec),
            escape(&formatted)
        )
    }

    /// `textDocument/documentSymbol` — a hierarchical outline of the buffer: every top-level item, with
    /// classes/enums/interfaces/traits carrying their members/variants as children.
    fn document_symbols(&self, msg: &Json) -> String {
        let Some(uri) = doc_uri(msg) else {
            return "[]".to_string();
        };
        let Some(text) = self.docs.get(&uri) else {
            return "[]".to_string();
        };
        let Ok(tokens) = crate::tokenizer::lex(text) else {
            return "[]".to_string();
        };
        let Ok(program) = Parser::new(tokens).parse_program() else {
            return "[]".to_string();
        };
        symbols::document_symbols_json(text, &program)
    }

    /// Build a `textDocument/publishDiagnostics` notification for `uri` from the current buffer.
    fn publish(&self, uri: &str) -> Out {
        let text = self.docs.get(uri).map(String::as_str).unwrap_or("");
        let diags = diagnostics_for_uri(uri, text);
        let items: Vec<String> = diags.iter().map(|d| lsp_diagnostic_json(d, text)).collect();
        format!(
            "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/publishDiagnostics\",\"params\":{{\"uri\":\"{}\",\"diagnostics\":[{}]}}}}",
            escape(uri),
            items.join(",")
        )
    }
}

/// The advertised server capabilities: full-text sync (`1`) — the client sends the whole document on
/// each change — push diagnostics, hover, go-to-definition, completion, document symbols (v2), and
/// signature help, which fires on `(` and `,` so the hint appears as the call is typed.
const INITIALIZE_RESULT: &str =
    "{\"capabilities\":{\"textDocumentSync\":1,\"hoverProvider\":true,\"definitionProvider\":true,\"completionProvider\":{\"triggerCharacters\":[\".\",\"[\"]},\"documentSymbolProvider\":true,\"referencesProvider\":true,\"documentHighlightProvider\":true,\"renameProvider\":true,\"documentFormattingProvider\":true,\"signatureHelpProvider\":{\"triggerCharacters\":[\"(\",\",\"]},\"foldingRangeProvider\":true,\"workspaceSymbolProvider\":true},\"serverInfo\":{\"name\":\"phorj-lsp\"}}";

/// Compute the diagnostics for a document buffer — the **same** pipeline `phg check` runs (lex →
/// parse → `check`), so editor diagnostics equal the CLI's. A lex or parse error is a single
/// diagnostic at its span; otherwise the checker's errors (or, when clean, its non-fatal warnings).
/// DEC-282/252/525 — an on-disk file with user imports OR in a non-`Main` package runs the SAME loader
/// `phg check` does (this buffer, siblings from disk), so neither an import nor a package-mate
/// squiggles. A `Main` file with only `Core.*` imports keeps the fast text-only path.
fn diagnostics_for_uri(uri: &str, text: &str) -> Vec<Diagnostic> {
    let mut found = program_diagnostics(uri, text);
    // An invisible character is a warning about the text (DEC-684), as `phg check` prints it.
    found.extend(crate::tokenizer::invisible_warnings(text));
    found
}

fn program_diagnostics(uri: &str, text: &str) -> Vec<Diagnostic> {
    let needs_loader = {
        let Ok(tokens) = lex(text) else {
            return diagnostics_for(text); // lex error → the plain path reports it
        };
        let Ok(program) = Parser::new(tokens).parse_program() else {
            return diagnostics_for(text);
        };
        (!program.package.is_empty() && program.package != ["Main"])
            || program.items.iter().any(|it| {
                matches!(it, crate::ast::Item::Import { path, .. }
                if path.first().map(String::as_str) != Some("Core"))
            })
    };
    let path = uri.strip_prefix("file://").unwrap_or(uri);
    if !needs_loader || !std::path::Path::new(path).is_file() {
        return diagnostics_for(text);
    }
    match crate::loader::load_with_buffer(std::path::Path::new(path), text) {
        Ok(unit) => crate::cli::front_end_diagnostics(&unit.program),
        // Loader-level errors (module-not-found, import hygiene, folder=package) surface as one
        // position-less diagnostic — same message text the CLI prints.
        Err(msg) => vec![Diagnostic::new(crate::diagnostic::Stage::Type, msg, 1, 1)],
    }
}

fn diagnostics_for(text: &str) -> Vec<Diagnostic> {
    let tokens = match lex(text) {
        Ok(t) => t,
        Err(d) => return vec![d],
    };
    let program = match Parser::new(tokens).parse_program() {
        Ok(p) => p,
        Err(d) => return vec![d],
    };
    // DEC-252 (check ≡ LSP): route through the SAME front-end pipeline `phg check` uses — prelude
    // injection (`Core.Secret`/`Core.Database`/…), intrinsic/variant-import resolution, DI/Db desugar — so an
    // injected-type program is diagnosed against the injected world, not the raw one (the old direct
    // `checker::check` call produced a wall of spurious `E-UNKNOWN-IDENT`s on injected types).
    crate::cli::front_end_diagnostics(&program)
}

/// Map a Phorj `Diagnostic` to an LSP `Diagnostic` JSON object. Phorj `line`/`col` are 1-based; LSP
/// positions are 0-based. v2 spans the offending **token** (the `Diagnostic` struct is span-less, so
/// the end is re-derived from `text`: the token starting at the caret gives its `Span.len`; absent
/// that, a 1-char caret). `code` carries the stable `E-…`/`W-…` code (resolvable via `phg explain`); a
/// `hint` is appended to the message.
fn lsp_diagnostic_json(d: &Diagnostic, text: &str) -> String {
    let line = d.line.saturating_sub(1);
    let col = d.col.saturating_sub(1);
    // True end-range: the token at the caret widens the highlight to the whole identifier/keyword.
    let (end_line, end_col) = symbols::offset_at(text, line, col)
        .and_then(|off| symbols::token_span_at(text, off))
        .map_or((line, col + 1), |sp| {
            scope::position_at(text, sp.start + sp.len)
        });
    // Warnings are stage-independent; the checker returns them via `Ok`, errors via `Err`. Here we
    // only know per-diagnostic intent through its code prefix (`W-` ⇒ warning), falling back to error.
    let severity = match d.code {
        Some(c) if c.starts_with("W-") => 2,
        _ => 1,
    };
    let message = match &d.hint {
        Some(h) => format!("{}\n\nhint: {h}", d.message),
        None => d.message.clone(),
    };
    let code = d
        .code
        .map_or_else(|| String::from("null"), |c| format!("\"{}\"", escape(c)));
    // DEC-417: LSP `DiagnosticTag` — `Deprecated` = 2. This is what makes an editor STRIKE THROUGH the
    // use of a deprecated symbol rather than just underlining it, which is the visible half of the
    // ruling ("show anything using a deprecated thing as deprecated too"). `Unnecessary` = 1 is
    // deliberately NOT applied to the `W-UNUSED-*` family here — that would grey those out, and it is a
    // separate call the developer has not made.
    let tags = match d.code {
        Some("W-DEPRECATED") => ",\"tags\":[2]",
        _ => "",
    };
    format!(
        "{{\"range\":{},\"severity\":{severity},\"code\":{code},\"source\":\"phorj\"{tags},\"message\":\"{}\"}}",
        range_json(line, col, end_line, end_col),
        escape(&message)
    )
}

/// An LSP `Range` JSON object from 0-based start/end `(line, character)` pairs.
fn range_json(sl: u32, sc: u32, el: u32, ec: u32) -> String {
    format!(
        "{{\"start\":{{\"line\":{sl},\"character\":{sc}}},\"end\":{{\"line\":{el},\"character\":{ec}}}}}"
    )
}

/// Run the stdio JSON-RPC loop: read `Content-Length`-framed messages from stdin, dispatch each, write
/// framed responses/notifications to stdout. Returns the process exit code (`exit` notification).
pub fn run() -> io::Result<i32> {
    let stdin = io::stdin();
    let mut reader = stdin.lock();
    let stdout = io::stdout();
    let mut server = Server::default();
    loop {
        let Some(body) = read_message(&mut reader)? else {
            // EOF without `exit` — treat as a (non-clean) stop.
            return Ok(1);
        };
        // `exit` ends the loop: code 0 iff `shutdown` preceded it (LSP spec).
        if let Some(msg) = Json::parse(&body) {
            if msg.get("method").and_then(Json::as_str) == Some("exit") {
                return Ok(i32::from(!server.shutting_down()));
            }
            for out in server.handle(&msg) {
                write_message(&stdout, &out)?;
            }
        }
        // A body that fails to parse is ignored (a robust server tolerates garbage frames).
    }
}

/// Read one `Content-Length`-framed message body, or `None` at EOF.
fn read_message(reader: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut length: Option<usize> = None;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Ok(None); // EOF
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break; // end of headers
        }
        if let Some(v) = trimmed.strip_prefix("Content-Length:") {
            length = v.trim().parse::<usize>().ok();
        }
    }
    let Some(len) = length else {
        return Ok(Some(String::new())); // no length ⇒ empty body, ignored upstream
    };
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf)?;
    Ok(Some(String::from_utf8_lossy(&buf).into_owned()))
}

/// Write one `Content-Length`-framed message body to stdout, flushing.
fn write_message(stdout: &io::Stdout, body: &str) -> io::Result<()> {
    let mut w = stdout.lock();
    write!(w, "Content-Length: {}\r\n\r\n{}", body.len(), body)?;
    w.flush()
}
