//! SERVE-COMPUTED-STATICS-UNSET: a `static` whose initializer is computed (not a literal) is set
//! before the web entry runs and before every request, on both serve legs.
//!
//! The CLI path runs the initializers as a prelude to `main` (the tree-walker's `eval_static_inits`,
//! the VM's `SetStatic` prelude). The serve path never runs `main`: it calls the web entry once per
//! worker and the registered handler once per request, each on a fresh machine. Until this fix that
//! machine kept the load-time placeholder, so a handler reading `A.x` answered `x=unit` on both legs.
//!
//! The per-request semantics are the serve design's (statics re-seed per request, captures persist):
//! the initializers run again for each request, so a static object mutated by one request is fresh
//! for the next. Whether they should instead run once per worker is DEC-695 (PENDING).
//!
//! serve has no PHP leg (`Http.serve` is transpile-refused), so the oracle here is the tree-walker:
//! both factories must give the same bytes, and those bytes must be the values the initializers
//! compute.
use std::sync::Arc;

use phorj::serve::HandlerFactory;
use phorj::value::Value;

const IMPORTS: &str = "package Main;\n\
import Core.Http;\n\
import Core.Http.Request;\n\
import Core.Http.Response;\n\
import Core.Http.ServeConfig;\n\
import Core.Runtime.Entry;\n\
import Core.Runtime.EntryKind;\n";

/// A computed int, a literal control, a static object the handler mutates, a lambda-valued static
/// (its body compiles into the VM's lambda block a second time), a static that reads an earlier one,
/// and a trait's computed static, read by the web entry and by the handler.
const BODY: &str = "function seed(): int { return 40; }\n\
class Counter { mutable int n = 0; }\n\
trait Stamped { static int stamp = seed() + 3; }\n\
class A {\n\
\x20   use Stamped;\n\
\x20   static int x = seed();\n\
\x20   static int lit = 7;\n\
\x20   static int next = A.x + 1;\n\
\x20   static Counter c = new Counter();\n\
\x20   static (int) => int add = function(int k): int { return k + seed(); };\n\
}\n\
#[Entry(kind: EntryKind.Web)]\n\
function web(): void {\n\
\x20   int atStart = A.x;\n\
\x20   Http.serve(new ServeConfig(), function(Request req): Response {\n\
\x20       A.c.n = A.c.n + 1;\n\
\x20       var add = A.add;\n\
\x20       return Response.text(200, \"{A.x} {A.lit} {A.next} {A.c.n} {add(2)} {A.stamp} {atStart}\");\n\
\x20   });\n\
}\n";

fn source(body: &str) -> String {
    format!("{IMPORTS}{body}")
}

fn tree_walker(src: &str) -> Result<HandlerFactory, String> {
    let prog = phorj::cli::parse_checked_program(src).expect("serve program type-checks");
    phorj::serve::web_interp_factory(Arc::new(prog)).map_err(|d| d.message)
}

fn vm(src: &str) -> Result<HandlerFactory, String> {
    let (prog, reified) =
        phorj::cli::parse_checked_program_reified(src).expect("serve program type-checks");
    phorj::serve::web_vm_factory(Arc::new(prog), Arc::new(reified)).map_err(|d| d.message)
}

/// The response bodies of `n` requests through one worker's handler.
fn bodies(factory: &HandlerFactory, n: usize) -> Vec<String> {
    let mut handler = factory();
    (0..n)
        .map(|_| {
            let (v, _) = handler(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n").expect("handler answers");
            let Value::Bytes(b) = v else {
                panic!("the handler returned {}, expected bytes", v.type_name())
            };
            let text = String::from_utf8(b.to_vec()).expect("utf-8 response");
            text.split("\r\n\r\n").nth(1).expect("a body").to_string()
        })
        .collect()
}

#[test]
fn a_handler_reads_computed_statics_on_both_legs() {
    let src = source(BODY);
    let expected = vec!["40 7 41 1 42 43 40".to_string(); 2];
    let tw = bodies(&tree_walker(&src).expect("registers"), 2);
    let v = bodies(&vm(&src).expect("registers"), 2);
    assert_eq!(tw, expected, "tree-walker serve");
    assert_eq!(v, expected, "VM serve");
}

#[test]
fn a_faulting_initializer_refuses_to_start_alike_on_both_legs() {
    let src = source(
        "function pick(): int { List<int> xs = [1]; return xs[5]; }\n\
         class A { static int z = pick(); }\n\
         #[Entry(kind: EntryKind.Web)]\n\
         function web(): void {\n\
         \x20   Http.serve(new ServeConfig(), function(Request req): Response {\n\
         \x20       return Response.text(200, \"{A.z}\");\n\
         \x20   });\n\
         }\n",
    );
    let tw = tree_walker(&src)
        .err()
        .expect("tree-walker refuses to start");
    let v = vm(&src).err().expect("VM refuses to start");
    assert_eq!(tw, v, "the same fault on both legs");
    assert!(tw.contains("index"), "an index fault, got: {tw}");
}

/// An initializer that prints does so before the web entry and before each request, and both legs
/// hand the serve loop the same per-request output.
/// STATIC-INIT-INDIRECT-READ under serve: an initializer reading a static not set yet through a call
/// faults at startup on both legs alike (it read `unit` before), so the server refuses to start.
#[test]
fn an_indirect_early_static_read_refuses_to_start_alike_on_both_legs() {
    let src = source(
        "function seed(): int { return 40; }\n\
         function rd(): int { return A.x; }\n\
         class B { static int y = rd(); }\n\
         class A { static int x = seed(); }\n\
         #[Entry(kind: EntryKind.Web)]\n\
         function web(): void {\n\
         \x20   Http.serve(new ServeConfig(), function(Request req): Response {\n\
         \x20       return Response.text(200, \"{B.y}\");\n\
         \x20   });\n\
         }\n",
    );
    let tw = tree_walker(&src)
        .err()
        .expect("tree-walker refuses to start");
    let v = vm(&src).err().expect("VM refuses to start");
    assert_eq!(tw, v, "the same fault on both legs");
    assert!(
        tw.contains(&phorj::value::faults::static_unset("A", "x")),
        "a static-read-before-set fault, got: {tw}"
    );
}

#[test]
fn an_initializer_prints_once_per_request_alike_on_both_legs() {
    let src = source(
        "import Core.Output;\n\
         function seed(): int { Output.printLine(\"init\"); return 40; }\n\
         class A { static int x = seed(); }\n\
         #[Entry(kind: EntryKind.Web)]\n\
         function web(): void {\n\
         \x20   Http.serve(new ServeConfig(), function(Request req): Response {\n\
         \x20       return Response.text(200, \"{A.x}\");\n\
         \x20   });\n\
         }\n",
    );
    let outputs = |factory: HandlerFactory| -> Vec<String> {
        let mut handler = factory();
        (0..2)
            .map(|_| {
                handler(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n")
                    .expect("answers")
                    .1
            })
            .collect()
    };
    let tw = outputs(tree_walker(&src).expect("registers"));
    let v = outputs(vm(&src).expect("registers"));
    assert_eq!(tw, ["init\n", "init\n"], "tree-walker");
    assert_eq!(v, tw, "the VM prints what the tree-walker prints");
}

#[test]
fn a_program_with_only_literal_statics_is_unchanged() {
    let src = source(
        "class A { static int lit = 7; }\n\
         #[Entry(kind: EntryKind.Web)]\n\
         function web(): void {\n\
         \x20   Http.serve(new ServeConfig(), function(Request req): Response {\n\
         \x20       return Response.text(200, \"{A.lit}\");\n\
         \x20   });\n\
         }\n",
    );
    assert_eq!(bodies(&tree_walker(&src).expect("registers"), 1), ["7"]);
    assert_eq!(bodies(&vm(&src).expect("registers"), 1), ["7"]);
}
