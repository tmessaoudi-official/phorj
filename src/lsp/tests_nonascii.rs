//! Every position-taking request, at every position of files whose text holds the bytes that broke
//! signature help (LSP-SIGHELP-UTF8-PANIC): a UTF-8 tail byte that reads as whitespace in Latin-1
//! (0xA0 in `à`, 0x85 in `Å`, U+2005), one that reads as a letter (`ת`), and an astral char. A
//! byte-wise backward walk stops inside such a character; none may panic the server.

use super::tests::{did_open, req_at};
use super::Server;

const METHODS: [&str; 7] = [
    "hover",
    "definition",
    "completion",
    "references",
    "documentHighlight",
    "rename",
    "signatureHelp",
];

const FILES: [&str; 5] = [
    "package Main;\n/** Voilà, Å\u{2005}ת 😀 */\nfunction helper(int n) -> int { return n; }\nfunction main() -> void {\n    // voilà\n    var x = helper(1);\n    // Å\n    x.\n}\n",
    "package Main;\nclass Box { public int v = 1; }\nfunction main() -> void {\n    var b = new Box(); // à\n    b.v; // ת\n    b.\u{2005}v;\n    😀\n}\n",
    "package Main;\nfunction helper(int n) -> int { return n; } // voilà\nfunction main() -> void {\n    // voilà\n    helper(",
    "package Main;\n// Å\nfunction hé(int né) -> int { return né; }\nfunction main() -> void { hé(1); }\n",
    "package Main;\nfunction main() -> void { var s = \"à\"; var t = s; } // 😀à\n",
];

#[test]
fn no_position_request_panics_on_non_ascii_text() {
    for f in FILES {
        for method in METHODS {
            for (line, l) in f.split('\n').enumerate() {
                for ch in 0..=l.chars().count() as u32 + 1 {
                    let r = std::panic::catch_unwind(|| {
                        let mut s = Server::default();
                        s.handle(&did_open("file:///x.phg", f));
                        s.handle(&req_at(method, line as u32, ch))
                    });
                    assert!(r.is_ok(), "{method} panicked on {f:?} at {line}:{ch}");
                }
            }
        }
    }
}

/// Not only "no panic": after `// voilà` the call still resolves to `helper`'s signature.
#[test]
fn signature_help_after_a_non_ascii_comment_still_answers() {
    let f = FILES[2];
    let last = f.split('\n').count() as u32 - 1;
    let col = f.rsplit('\n').next().unwrap().chars().count() as u32;
    let mut s = Server::default();
    s.handle(&did_open("file:///x.phg", f));
    let out = s.handle(&req_at("signatureHelp", last, col));
    assert!(out[0].contains("helper(int n)"), "{}", out[0]);
}
