# JSON values held in place, read in one pass

> Build spec, written 2026-12-30, step 2 of the no-loss plan. For the losing benches `jsonround` (0.269), `jsonopts` (0.461) and
> the narrow `deepjson` (1.278); ratios of the gate run of 2026-12-30 on `44e93f8d`. One thing a program can see changes, a defect fix that brings the engines to what PHP and the spec say (section 2, point 8), so it needs no ruling.
> **Built 2026-12-31, and by the table of section 4 not enough by itself:** `jsonround` got less than 1.15 times faster. So it does not land alone but as the ground of
> [`vm-steps.md`](vm-steps.md), which replaces the native code this file calls "part 2"; together they beat PHP.

## 1. Why it loses

One round of `jsonround` on the engine with the new writer, the one-pass reader and the interned `Result` names (step 0, built): 2,795 ns against 1,019 in the
same run (best of 7, a busy PC, 2026-12-30); 2,065 ns in a quieter one. Where the time goes, from stack samples (inclusive, so they overlap): running the
bytecode 66 % (40 % in the dispatch loop itself), parse 21 % (about 430 ns), write 6 % (125 ns), freeing enum values 6 %, building the answer's map 5 %,
growing vectors 5 %. PHP decodes in about 860 ns, reads in 30 and encodes in 100. So parse and write
are the smaller part of the loss: the values and the bytecode around them are the larger one. `jsonopts` has no bytecode to speak of: 538 ns against 381, all of it in the writer's walk over boxed nodes.

- Every number, text and truth value of a `Json` is an object of its own on the heap: `Value::Enum(Rc<EnumVal>)`, with a type name, a
  variant name and a payload. PHP keeps them inside the array slot, and so do V8 (small integers), simdjson and serde_json (one enum
  whose cases hold the scalar).
- `Json.parse` walks the text once to check it and again for each level that is read.
- A `match` compares names: the variant's text and the enum's text, per arm.

## 2. The value

`src/value/json.rs`:

```rust
pub enum JsonNode {
    Null, Bool(bool), Int(i64), Float(f64), Str(PhStr),
    Array(Links<Vec<Value>>), Object(Links<ValueMap<Value>>), // an `Rc` with a `Drop`: point 6
    Later(Rc<LazyJson>),            // a container that was checked but not read yet
}
```

`Value::Json(JsonNode)` replaces `Value::JsonLazy`, and `LazyJson.cached` holds a `JsonNode`. Only `Later` belongs to the `json` feature: `import Core.Http` brings the `Json` type in without it. `JsonNode` takes 24 bytes (the tag shares a
byte with `PhStr`) and `Value` stays at 32: both asserted in a test.

1. **One form only.** Every value of the `Json` that `import Core.Json` brings is a `Value::Json`, on both engines and from every
   library function. No `Value::Enum` of that declaration exists any more: a debug assertion at the three places where a program makes an enum value, on the declaration (`EnumDesc.json`, the name the
   tree-walker stored) and not on the type's name, which a program's own enum may carry. An enum `Json` that a program
   declares itself stays `Value::Enum`.
2. **Which enum is it.** The three conditions the compiler has today (`injected`, the name, the exact shape: `compiler/program.rs`, "stamp
   canonical_json") move to one function on the declaration in `src/ast`. The compiler stores the case in `EnumDesc.json: Option<JsonCase>`;
   the tree-walker keeps one flag, since the library's enum is always named `Json`.
3. **Making one.** `JsonNode::made(case, payload) -> Result<JsonNode, String>` for `Op::MakeEnum` and the two constructions of the
   tree-walker. A payload of another type is an internal error, as it is in the writer today.
4. **Taking it apart.** `opened(&self) -> Result<&JsonNode, String>` reads one level of a `Later` and lends what its shared cache holds, so nothing is copied and no value has to be changed in place. `case()` is the tag and `payload()` a copy of what it holds.
   - `MatchTag`: a `Value::Json` compares `case()` with `EnumDesc.json`. A `Later` knows whether its first byte is `[` or `{`, so a wrong arm costs nothing. The right arm
     reads the level there and then: the fault of a level that does not fit comes at the match, as in the tree-walker, not at the first use of what the arm binds.
   - `MatchTagName`, `GetEnumField`, the tree-walker's `Pattern::Variant`, `Reflect`, `Debug.dump`, `inspect`, `type_name` ("enum"),
     `dispatch` (a parameter typed `Json`), equality: same answers as now.
5. **Equality** stays: same case, then the payloads, by the rules lists, maps, integers and floats have today (`Json.Int(1)` is not
   `Json.Float(1.0)`). `holds_values` is true for the three containers only.
6. **Freeing.** A chain of containers of any length is freed without a stack frame per link, as `EnumVal` does it today. The two containers are
   held through `Links<T>`, an `Rc<T>` with a `Drop`: the last holder (`Rc::get_mut`) hands each element to `free_from` (`src/value/free.rs`), which counts the depth. `ValueMap` gets a
   mutable iterator for it. The five cases without elements run no code of ours when dropped. A `Later` that was read frees what it read the same way. `holds_more` is false for the five
   cases that hold nothing.
7. **Memory.** A node is charged where it lands (the slot of a list or map). `alloc::note(ENUM)` goes for `Value::Json`, since nothing is allocated.

8. **The one visible change.** `Reflection.className` of a container that was parsed and not read yet gives `null` on both engines today, and `Array` or `Object` in
   PHP and once it was read. It gives the case's name everywhere now: a defect of its own in the queue, with a differential case.

The caches of small integers, null, true and false in `ext/json/natives.rs` go: they saved allocations that no longer happen.

## 3. The reader

`Json.parse(text)` builds the outermost level while it checks the text. A container inside it is walked by the `skip_*` functions, which check without
building, and becomes a `Later` that knows where it starts. Reading a `Later` does the same one level deeper. So a flat document is walked once, not twice.

- What is accepted stays exactly the same: `skip_*` against the builders (`lazy_matches_eager_on_corpus`), and `json_fault` finds a fault in exactly the texts that are refused.
- A refusal after the first members were built frees them and reports the same position and reason.
- The memory for the outermost level is asked for in `parse` and no longer in the first `match`; a text that does not fit ends in the same fault, one call earlier. A
  program that only asks whether a text is valid pays for that level too. A malformed text stays a `Failure`, however little memory there is (built and tested: `parse_level`).
- The depth limit, the last value of a repeated key at its first position, and an integer over 64 bits as a float stay.
- `parseLines` keeps the builder that reads everything.
- **Only if the measurement asks for it:** the first walk writes down where each inner container ends, so that reading the list of
  `deepjson` does not walk its 12 records again.

## 4. Order of the work, each step green on its own

1. Tests first (section 5), on the engine as it is: they pass before and after, except the size test and the counts of allocations.
2. The type, and `Value::JsonLazy` replaced everywhere (`rustc` names the places; the `_` arms are listed in section 6).
3. The reader.
4. Measure against a copy of the engine before the change (`ab.sh`, interleaved, one core): the three benches, `dbwork`, `coalesce`, two enum benches that have no JSON. Those last
   ones must not lose more than 2 %.

What the measurement decides, fixed before it is taken:

| Result against step 0 | Then |
|---|---|
| `jsonround` less than 1.15 times or `jsonopts` less than 1.2 times faster | the design is wrong about the cause: not landed, back to the profile |
| `deepjson`, `dbwork`, `coalesce` or an enum bench without JSON more than 2 % slower | not landed until the cause is found and gone |
| neither of these, `jsonopts` 1.42 times faster or more | it beats PHP: its loss is closed by part 1 |
| neither of these, `jsonopts` still behind PHP | landed; the rest is looked for in the writer, before part 2 |
| neither of these, `jsonround` 1.3 times faster or more | as expected; part 2 has to bring the other 2.1 times. Between 1.15 and 1.3: landed, and part 2's target is worked out again |

A difference counts when it is there in both of two interleaved runs.

## 5. Tests

- Size: `JsonNode` 24 bytes, `Value` 32.
- (No test counts allocations: the speed gate judges what they were to stand for.)
- On all legs (`tests/json_values.rs`, with the expected output written out): each case built, matched, dumped, reflected, compared with each other case, used as a map value,
  a list element, a field, a default, captured by a lambda, passed to an overload that also takes `string`; a match with a wildcard, a binding of the whole value, a nested pattern;
  `Json.Null` against `null` in `??`.
- A program with its own `enum Json` of the same shape, and a package with one, next to the library's in another package.
- Chains of 200,000 links freed on a thread with a 2 MB stack: arrays, objects, both mixed, with an object of a class or a closure between them, and one of `Later` nodes that were
  all read. A shared one is freed once.
- `inspect` (`--dump-on-fault`, the debugger): a nested document is drawn, and cut at the same depth, as an enum with the same payload is.
- Without the `json` feature: `cargo clippy --no-default-features`, and the playground's build.
- `parse` in a memory limit: the fault, and no abort (`tests/native_memory.rs`).
- Texts with a fault after members: the same message, position and reason as today for every prefix and every one-byte change of a small corpus, compared with the outputs of the old engine.

## 6. Places that would swallow the new form silently

A `_` arm or an `if let` that knows `Value::Enum` only: `inspect.rs`, `native/reflect.rs` (three), `interpreter/kernels.rs` (`Pattern::Variant`),
`interpreter/expr.rs` (`.value`, `?`), `vm/exec.rs` (`EnumValue`, `MatchTag`, `MatchTagName`, `GetEnumField`, `GetField` "value"), `vm/runtime_class.rs`, `value/equality.rs`,
`value/free.rs`, `value/core_impl.rs` (`type_name`, `storage_id`), `dispatch.rs`, `ext/debug/natives.rs` (the cycle check), `ext/json/*`, `native/http.rs`,
the JSON helpers of the JIT (deleted, nothing called them), `tests/native_memory.rs`.

## 7. What could make this wrong

- **`GetEnumField` twice on the same `Later`** must not read the level twice: the cache stays in the shared node, never in the document (that would be a cycle that is never freed).
- **It is not enough.** `jsonround` needs 2.75 times after step 0. Part 1 is not expected to reach that: two fifths of the time is the dispatch of bytecode, which only part 2 (native code) removes.
