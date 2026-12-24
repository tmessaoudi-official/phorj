//! Natives and joins that took their whole function off the JIT, or built a temporary per pass:
//! PERF-LOSS-STRAPPEND, PERF-LOSS-MAPUNION, PERF-LOSS-TRIMASCII. Each test needs the function to
//! COMPILE (a decline is silent and only slow) and compares with the VM without the JIT.

use super::*;

/// What `main` prints for `work(n)`, the same with the JIT and without it; `work` must run natively.
fn same_as_vm(imports: &str, body: &str, n: i64) -> String {
    let program = compile_source(&format!(
        "{imports}{body}\n#[Entry(kind: EntryKind.Cli)] function main(): void \
         {{ Output.printLine(\"{{work({n})}}\"); }}"
    ));
    let cache = std::rc::Rc::new(std::cell::RefCell::new(crate::vm::JitCache::new()));
    let native = crate::vm::Vm::new(&program)
        .with_jit(cache.clone())
        .run()
        .expect("jit run");
    let vm = crate::vm::Vm::new(&program).run().expect("vm run");
    assert_eq!(native, vm, "work({n})");
    assert!(
        cache.borrow().hits > 0,
        "work({n}) stayed on the VM: {body}"
    );
    vm.trim_end_matches('\n').to_string()
}

fn imports(names: &[&str]) -> String {
    let mut s = String::from(
        "package Main; import Core.Output; import Core.Runtime.Entry; import Core.Runtime.EntryKind; ",
    );
    for n in names {
        s.push_str(&format!("import Core.{n}; "));
    }
    s
}

/// The interpolation goes onto the accumulator part by part: long, short, negative, empty and
/// non-ASCII parts, from an accumulator that starts empty, inline or past the inline size, and past
/// several growths of its buffer.
#[test]
fn an_interpolation_is_appended_to_the_accumulator() {
    let head = imports(&["String"]);
    for seed in ["", "short", "a seed that is longer than twenty-two bytes"] {
        for part in [
            "row {i} the quick brown fox jumps over the lazy dog\\n",
            "{i},",
            "{0 - i}é",
            "{i}{i}{i}{i} and {i} more bytes than an inline string holds",
            "",
        ] {
            let body = format!(
                "function work(int n): int {{ mutable string s = \"{seed}\"; mutable int i = 0; \
                 mutable int seen = 0; \
                 while (i < n) {{ s = s + \"{part}\"; s = s + \"x{{i}}\" + \"y\"; \
                   if (s == \"x0y\") {{ seen = seen + 1; }} i = i + 1; }} \
                 return String.length(s) + seen * 1000000; }}"
            );
            for n in [0, 1, 2, 700] {
                same_as_vm(&head, &body, n);
            }
        }
    }
}

/// The accumulated BYTES, not only their number.
#[test]
fn an_appended_interpolation_keeps_its_bytes() {
    let body = "function work(int n): string { mutable string s = \"[\"; mutable int i = 0; \
        while (i < n) { s = s + \"{i - 2}: a part that is longer than twenty-two bytes, \"; i = i + 1; } \
        return s; }";
    let got = same_as_vm(&imports(&[]), body, 4);
    let part = |i: i64| format!("{i}: a part that is longer than twenty-two bytes, ");
    assert_eq!(
        got,
        format!("[{}{}{}{}", part(-2), part(-1), part(0), part(1))
    );
}

/// `Map.union` keeps the left value where `Map.merge` takes the right one, and the two share a memo:
/// both on the same pair of maps, either first.
#[test]
fn map_union_and_map_merge_on_the_same_maps_do_not_mix() {
    for (first, second) in [("union", "merge"), ("merge", "union")] {
        let body = format!(
            "function work(int n): int {{ Map<string, int> a = [\"a\" => 1, \"b\" => 2, \"c\" => 3]; \
             List<Map<string, int>> others = [[\"b\" => 20, \"d\" => 4], [\"c\" => 30, \"e\" => 5, \"f\" => 6], \
             [\"a\" => 10, \"g\" => 7]]; mutable int acc = 0; mutable int i = 0; \
             while (i < n) {{ Map<string, int> u = Map.{first}(a, others[i % 3]); \
               Map<string, int> m = Map.{second}(a, others[i % 3]); \
               acc = acc * 7 % 1000003 + Map.size(u) + u[\"a\"] * 3 + m[\"a\"] * 11 + u[\"b\"] * 13 + m[\"b\"] * 17 \
                 + u[\"c\"] * 19 + m[\"c\"] * 23; i = i + 1; }} return acc; }}"
        );
        for n in [0, 1, 3, 50] {
            same_as_vm(&imports(&["List", "Map"]), &body, n);
        }
    }
}

/// Every trim, on pinned operands (a list element, memoized) and on fresh ones, short and long.
#[test]
fn every_trim_runs_in_the_jit() {
    for trim in ["trimAscii", "trim", "trimStart", "trimEnd"] {
        let body = format!(
            "function work(int n): string {{ List<string> xs = [\"  padded both  \", \"\\t\\ntabbed\\r\\n\", \
             \" \\u{{a0}}wide\\u{{a0}} \", \"   \", \"\"]; mutable string out = \"\"; mutable int i = 0; \
             while (i < n) {{ string s = xs[i % 5]; \
               out = out + \"<\" + String.{trim}(s) + \">\"; \
               out = out + \"(\" + String.{trim}(\" {{i}} \") + \")\"; \
               out = out + \"[\" + String.{trim}(\"  {{i}} past the inline size, both before and after  \") + \"]\"; \
               i = i + 1; }} return out; }}"
        );
        let got = same_as_vm(&imports(&["List", "String"]), &body, 12);
        let short = match trim {
            "trimStart" => "<padded both  >",
            "trimEnd" => "<  padded both>",
            _ => "<padded both>",
        };
        assert!(got.starts_with(short), "{trim}: {got}");
    }
}

/// The scan of `List.contains` at its ends: an empty list, the first and the last element, a miss.
#[test]
fn list_contains_scans_from_the_first_to_the_last_element() {
    for xs in [
        "List.filter([7], function(int x) => x > 9)",
        "[7]",
        "[3, 0 - 7, 4, 1, 5]",
    ] {
        let body = format!(
            "function work(int n): int {{ List<int> xs = {xs}; mutable int acc = 0; mutable int i = 0 - n; \
             while (i < n) {{ if (List.contains(xs, i)) {{ acc = acc * 31 % 1000003 + i + 100; }} \
               i = i + 1; }} return acc; }}"
        );
        same_as_vm(&imports(&["List"]), &body, 12);
    }
}
