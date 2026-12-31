//! Every pure library function asks for the memory it uses (DEC-778).
//!
//! Each one is called with one large argument at a time while this file's allocator counts, first with
//! plenty of memory, then on machines that have less. A function that holds more than its machine has did
//! not ask for it and would end the whole process; one that is refused where its result fits asks for
//! too much. Every row of the registry is measured, so a new library function is covered the day it is
//! added.

use phorj::native::{registry, NativeEval, NativeFn};
use phorj::types::Ty;
use phorj::value::faults::FAULT_OUT_OF_MEMORY;
use phorj::value::{alloc, ClassLayout, ClosureData, EnumVal, HKey, Instance, Payload};
use phorj::value::{build_set, Value, ValueMap};
#[cfg(feature = "json")]
use phorj::value::{JsonNode, LazyJson};
use std::alloc::{GlobalAlloc, Layout, System};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

struct Counting;
static NOW: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

/// What the system's allocator takes for each block besides its bytes.
const BLOCK: usize = 16;

fn grew(by: usize) {
    PEAK.fetch_max(NOW.fetch_add(by, Relaxed) + by, Relaxed);
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        grew(l.size() + BLOCK);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        NOW.fetch_sub(l.size() + BLOCK, Relaxed);
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, size: usize) -> *mut u8 {
        // As a large block grows on Linux: its pages move, they are not held twice.
        if size > l.size() {
            grew(size - l.size());
        } else {
            NOW.fetch_sub(l.size() - size, Relaxed);
        }
        unsafe { System.realloc(p, l, size) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// The bytes of a large text; a large list has a sixteenth as many elements.
const BIG: usize = 1 << 18;
/// What a function may use without asking, and ask for without using: the fixed-size part.
const SLACK: usize = 24 << 10;

fn text(s: &str) -> Value {
    Value::Str(s.into())
}

/// Texts of `BIG` bytes that take a function down different paths.
fn large_texts() -> Vec<Value> {
    let units = [
        "a",
        "é",
        "ab ",
        "a,b\n",
        "\"<&'",
        " ",
        "7",
        "%41",
        "Aß",
        "a=b&",
        "a: b\r\n",
        "a; b=\"c\", ",
        "<p>a</p>",
        "a/../",
        "\\n$1",
    ];
    // Many keys below one long name.
    let section = format!("[{}]\n", "name".repeat(1 << 10));
    let below: String = (0..1 << 10).map(|i| format!("{i}=\n")).collect();
    units
        .iter()
        .map(|unit| text(&unit.repeat(BIG / unit.len())))
        .chain([text(&(section + &below))])
        .chain(small_nodes().iter().map(|doc| text(doc)))
        .collect()
}

/// Patterns that take much more than their text: to read, to compile, or both.
const PATTERNS: [&str; 16] = [
    r"\w",
    r"\W",
    r"\PL",
    r"(?i)\pL",
    r"(?i:k)",
    "()",
    "a?",
    ".",
    "[^a]",
    r"\w{20}",
    r"\w{200}",
    r"\w{1000}",
    ".{5000}",
    "(?:ab|cd){10000}",
    r"(?=x)\w",
    r"(?:(?=x)\w{100}y){9}",
];

/// JSON documents whose values take more memory than the places they stand in.
fn small_nodes() -> [String; 2] {
    let members: String = (0..BIG / 16).map(|i| format!("\"{i}\":[],")).collect();
    [
        format!("[{}1]", "[],".repeat(BIG / 3)),
        format!("{{{members}\"last\":[]}}"),
    ]
}

/// Functions that ask for one bound before they know what they need: how many times the size of their
/// input it may be.
const BOUNDS: [(&str, usize); 5] = [
    ("Core.Cryptography.verifyPassword", 1),
    ("Core.Native.Uri.", 17),
    ("Core.Native.Http.parseMultipart", 2),
    ("Core.Native.Http.parseRequest", 4),
    ("Core.Regex.compile", 1000),
];

fn variant(ty: &str, name: &str, payload: Payload) -> Value {
    Value::Enum(Rc::new(EnumVal {
        ty: ty.into(),
        variant: name.into(),
        payload,
    }))
}

/// What the library function `name` gives for `arg`; a `Result` is unwrapped. It has all the memory it
/// wants, whatever the last check left.
fn made_by(name: &str, arg: Value) -> Value {
    alloc::on_machine(|| 1 << 50);
    let of_name = |nf: &&NativeFn| format!("{}.{}", nf.module, nf.name) == name;
    let nf = registry().iter().find(of_name).expect(name);
    let NativeEval::Pure(f) = nf.eval else {
        panic!("{name}")
    };
    match f(&[arg], &mut String::new()).unwrap() {
        Value::Enum(e) => match &e.payload {
            Payload::One(v) if &*e.variant == "Success" => v.clone(),
            _ => panic!("{name} gave {}", e.variant),
        },
        v => v,
    }
}

const CHARSETS: [&str; 3] = ["Latin1", "Utf8", "Utf16Le"];

thread_local! {
    /// The one of [`CHARSETS`] that [`named`] gives.
    static CHARSET: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A small value of a class or enum of the library.
fn named(ty: &str, of: &[Ty]) -> Option<Value> {
    Some(match ty {
        "Option" => variant(ty, "Some", Payload::One(small(of.first()?)?)),
        "Result" => variant(ty, "Success", Payload::One(small(of.first()?)?)),
        "RoundingMode" => variant(ty, "HalfUp", Payload::Zero),
        "Charset" => variant(ty, CHARSETS[CHARSET.get()], Payload::Zero),
        "Json" => made_by("Core.Json.parse", text("[1]")),
        "Regex" => made_by("Core.Regex.compile", text("b|a")),
        "JsonOptions" => {
            let flags = ["escapeSlashes", "escapeUnicode"];
            let options = Instance::new(ty.into(), ClassLayout::from_sorted_names(&flags));
            for flag in flags {
                options.set_field(flag, Value::Bool(true));
            }
            Value::Instance(Rc::new(options))
        }
        _ => return None,
    })
}

/// Large JSON documents of different shapes.
fn large_json() -> Vec<Value> {
    let list = |unit: &str| format!("[{}1]", unit.repeat(BIG / unit.len()));
    let members: String = (0..BIG / 16).map(|i| format!("\"key {i}\":{i},")).collect();
    [
        list("1,"),
        list("\"é/\","),
        list("[{\"a\":1.5}],"),
        format!("{{{members}\"last\":null}}"),
        format!("\"{}\"", "é/a".repeat(BIG / 4)),
    ]
    .into_iter()
    .map(|doc| made_by("Core.Json.parse", text(&doc)))
    .collect()
}

fn small(ty: &Ty) -> Option<Value> {
    Some(match ty {
        Ty::Int => Value::Int(3),
        Ty::Float => Value::Float(1.5),
        Ty::Bool => Value::Bool(true),
        Ty::String | Ty::Html | Ty::Attr | Ty::Param(_) => text("b"),
        Ty::Bytes => Value::Bytes(Rc::new(vec![b'b'])),
        Ty::Decimal => Value::Decimal {
            unscaled: 15,
            scale: 1,
        },
        Ty::List(of) => Value::List(Rc::new(vec![small(of)?; 2])),
        Ty::Tuple(of, _) => Value::List(Rc::new(of.iter().map(small).collect::<Option<_>>()?)),
        Ty::Map(k, v) => {
            let entry = (HKey::from_value(&small(k)?)?, small(v)?);
            Value::Map(Rc::new(vec![entry].into()))
        }
        Ty::Set(k) => Value::Set(Rc::new(build_set(vec![small(k)?]).ok()?)),
        Ty::Optional(of) => small(of)?,
        Ty::Named(name, of) => named(name, of)?,
        Ty::Function(..) => Value::Closure(Rc::new(ClosureData::Named("f".into()))),
        _ => return None,
    })
}

/// The `i`th of many different values of a type.
fn nth(ty: &Ty, i: usize) -> Option<Value> {
    Some(match ty {
        Ty::Int => Value::Int(i as i64),
        Ty::String | Ty::Html | Ty::Attr | Ty::Param(_) => text(&format!("key {i}")),
        other => small(other)?,
    })
}

fn large(ty: &Ty) -> Vec<Value> {
    let n = BIG / 16;
    let one = |v: Option<Value>| v.into_iter().collect::<Vec<_>>();
    match ty {
        Ty::String | Ty::Html | Ty::Attr => large_texts(),
        Ty::Bytes => vec![
            Value::Bytes(Rc::new(vec![b'b'; BIG])),
            Value::Bytes(Rc::new(vec![0xff; BIG])),
        ],
        Ty::List(of) => {
            let mut out = one((0..n)
                .map(|i| nth(of, i))
                .collect::<Option<Vec<_>>>()
                .map(|v| Value::List(Rc::new(v))));
            if matches!(**of, Ty::Param(_)) {
                out.push(Value::List(Rc::new(
                    (0..n as i64).map(Value::Int).collect(),
                )));
            }
            if matches!(**of, Ty::String | Ty::Html | Ty::Attr) {
                out.push(Value::List(Rc::new(vec![large_texts().remove(0); 4])));
            }
            out
        }
        Ty::Map(k, v) => one((0..n)
            .map(|i| Some((HKey::from_value(&nth(k, i)?)?, nth(v, i)?)))
            .collect::<Option<Vec<_>>>()
            .map(|e| Value::Map(Rc::new(ValueMap::from(e))))),
        Ty::Set(k) => one((0..n)
            .map(|i| nth(k, i))
            .collect::<Option<Vec<_>>>()
            .and_then(|of| build_set(of).ok())
            .map(|s| Value::Set(Rc::new(s)))),
        Ty::Param(_) => vec![large_texts().remove(0)],
        Ty::Optional(of) => large(of),
        Ty::Named(name, _) if name == "Json" => large_json(),
        Ty::Named(name, of) if name == "Option" || name == "Result" => {
            let (some, one) = if name == "Option" {
                ("Some", of.first())
            } else {
                ("Success", of.first())
            };
            let inner = one.map(large).unwrap_or_default();
            inner
                .into_iter()
                .map(|v| variant(name, some, Payload::One(v)))
                .collect()
        }
        _ => vec![],
    }
}

/// What the machine of [`on_machine_with`] has, and what was in use when it was set up.
static HAS: AtomicUsize = AtomicUsize::new(0);
static BEFORE: AtomicUsize = AtomicUsize::new(0);

/// Run `f` where `has` bytes are free: the most it held at once.
fn on_machine_with<T>(has: usize, f: impl FnOnce() -> T) -> (T, usize) {
    let before = NOW.load(Relaxed);
    BEFORE.store(before, Relaxed);
    HAS.store(has, Relaxed);
    PEAK.store(before, Relaxed);
    alloc::on_machine(|| {
        let used = NOW.load(Relaxed).saturating_sub(BEFORE.load(Relaxed));
        HAS.load(Relaxed).saturating_sub(used)
    });
    let out = f();
    (out, PEAK.load(Relaxed).saturating_sub(before))
}

fn call(nf: &NativeFn, args: &mut [Value], answer: &Value) -> Option<Result<Value, String>> {
    let mut sink = String::new();
    Some(match nf.eval {
        NativeEval::Pure(f) => f(args, &mut sink),
        NativeEval::Update(f) => f(args),
        NativeEval::HigherOrder(f) => f(args, &mut |_, _| Ok(answer.clone())),
        NativeEval::Reflective(_) | NativeEval::Capturing(_) => return None,
    })
}

/// What is wrong with `run`, a call of `name`.
fn fault_in(name: &str, mut run: impl FnMut() -> Option<Result<Value, String>>) -> Option<String> {
    let full = |out: &Option<Result<Value, String>>| {
        let refused = |e: &String| e == FAULT_OUT_OF_MEMORY;
        out.as_ref().is_some_and(|r| r.as_ref().is_err_and(refused))
    };
    const PLENTY: usize = 1 << 50;
    let used = on_machine_with(PLENTY, &mut run).1;
    for part in [1, 2, 3] {
        let has = used / 4 * part;
        let held = on_machine_with(has, &mut run).1;
        if held > has + SLACK {
            return Some(format!("held {held} bytes where {has} were free"));
        }
    }
    let bound = BOUNDS.iter().find(|(of, _)| name.starts_with(of));
    let enough = used + used / 2 + SLACK + bound.map_or(0, |(_, times)| BIG * times);
    let out = on_machine_with(enough, &mut run).0;
    full(&out).then(|| format!("was refused where {enough} bytes were free, and takes {used}"))
}

/// Call `nf` with one large argument at a time and note what is wrong; whether it could be called.
fn check(nf: &NativeFn, wrong: &mut Vec<String>) -> bool {
    let name = format!("{}.{}", nf.module, nf.name);
    let Some(small_args) = nf.params.iter().map(small).collect::<Option<Vec<Value>>>() else {
        return false;
    };
    let answer = nf.params.iter().find_map(|t| match t {
        Ty::Function(_, ret, _) => small(ret),
        _ => None,
    });
    let answer = answer.unwrap_or(Value::Null);
    for (at, ty) in nf.params.iter().enumerate() {
        for (form, big) in large(ty).into_iter().enumerate() {
            let mut args = small_args.clone();
            args[at] = big;
            let mut callable = true;
            let fault = fault_in(&name, || {
                let out = call(nf, &mut args.clone(), &answer);
                callable = out.is_some();
                out
            });
            if !callable {
                return false;
            }
            if let Some(fault) = fault {
                wrong.push(format!("{name} argument {at} form {form}: {fault}"));
            }
        }
    }
    true
}

/// A piece of the heap taken while a large value grows keeps that value's memory from going back to the
/// machine once it is freed. After the first look, which notes the files to read, a look takes none.
fn looking_takes_no_memory() {
    let first = phorj::mem::available_bytes();
    let before = NOW.load(Relaxed);
    PEAK.store(before, Relaxed);
    assert_eq!(phorj::mem::available_bytes().is_some(), first.is_some());
    assert_eq!(PEAK.load(Relaxed), before);
}

#[test]
fn every_pure_library_function_asks_for_the_memory_it_uses() {
    // `File.write` is one of them, and writes where it is called.
    let dir = std::env::temp_dir().join(format!("phorj-native-memory-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_current_dir(&dir).unwrap();
    looking_takes_no_memory();
    let (mut wrong, mut skipped, mut called) = (Vec::new(), Vec::new(), 0);
    for nf in registry().iter().filter(|nf| nf.pure) {
        let takes_charset = nf
            .params
            .iter()
            .any(|t| matches!(t, Ty::Named(of, _) if of == "Charset"));
        for charset in 0..if takes_charset { CHARSETS.len() } else { 1 } {
            CHARSET.set(charset);
            if check(nf, &mut wrong) {
                called += 1;
            } else {
                skipped.push(format!("{}.{}", nf.module, nf.name));
            }
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
    // A parsed document is a text until a program opens it, one level at a time.
    // Another pattern each time: one that was compiled before is kept.
    let mut tried = 0;
    for name in ["compile", "compileBacktracking"] {
        let of_name = |nf: &&NativeFn| nf.module == "Core.Regex" && nf.name == name;
        let nf = registry().iter().find(of_name).expect(name);
        for (unit, times) in PATTERNS.iter().flat_map(|p| [(p, 1), (p, 60)]) {
            let mut others = Vec::new();
            for _ in 0..5 {
                tried += 1;
                others.push(text(&format!("{}{tried}", unit.repeat(times))));
            }
            let fault = fault_in(&format!("Core.Regex.{name}"), || {
                let pattern = others.pop().expect("five calls");
                call(nf, &mut [pattern], &Value::Null)
            });
            wrong.extend(fault.map(|fault| format!("{name} of {times} times {unit}: {fault}")));
        }
    }
    #[cfg(feature = "json")]
    for doc in small_nodes() {
        let parse = registry()
            .iter()
            .find(|nf| (nf.module, nf.name) == ("Core.Json", "parse"));
        let parse = parse.expect("Core.Json.parse");
        let read = fault_in("parse", || call(parse, &mut [text(&doc)], &Value::Null));
        wrong.extend(read.map(|fault| format!("reading {}: {fault}", &doc[..20])));
        let outer = made_by("Core.Json.parse", text(&format!("[{doc}]")));
        let Value::Json(JsonNode::Array(inner)) = outer else {
            panic!("the outermost level is read at once");
        };
        let Value::Json(JsonNode::Later(closed)) = &inner[0] else {
            panic!("an inner container is opened when it is read");
        };
        // A copy each time: a level is kept once it was read.
        let opened = fault_in("open", || {
            let unread = JsonNode::Later(Rc::new(LazyJson {
                src: closed.src.clone(),
                start: closed.start,
                held: closed.held,
                cached: Default::default(),
            }));
            Some(unread.payload().map(|held| held.unwrap_or(Value::Null)))
        });
        wrong.extend(opened.map(|fault| format!("opening {}: {fault}", &doc[..20])));
    }
    eprintln!("called {called}, not: {skipped:?}");
    assert!(called > 300, "only {called} functions were called");
    assert!(
        wrong.is_empty(),
        "{} findings:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
