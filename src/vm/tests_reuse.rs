//! PERF-LIST-APPEND-QUADRATIC, the cost half, on both engines: a collection grown in a loop is not
//! copied. Asserted by the number of elements the natives copied (`value::copied`), never by the
//! clock. The value half (an aliased collection keeps its contents) is `tests/update_in_place.rs`.
use super::tests::compile_source;
use super::*;

/// Elements copied by `Update` natives while `body` runs on the VM and on the tree-walker.
fn copied(imports: &str, body: &str, expected: &str) -> [u64; 2] {
    let src = format!(
        "package Main; import Core.Output; {imports} \
         import Core.Runtime.Entry; import Core.Runtime.EntryKind; {body}"
    );
    let program = compile_source(&src);
    let start = crate::value::copied();
    let (out, _exit, _) = Vm::new(&program).run_main_counting().unwrap();
    assert_eq!(out, expected, "vm");
    let vm = crate::value::copied() - start;
    let unit = crate::loader::load_loose_src(&src).unwrap();
    let checked = crate::cli::check_and_expand(&unit.program, &unit.diag_src).unwrap();
    let start = crate::value::copied();
    assert_eq!(crate::interpreter::interpret(&checked).unwrap(), expected);
    [vm, crate::value::copied() - start]
}

/// 500 writes that each copied the collection would copy over 100 000 elements; `at_most` leaves room
/// for the first write of a constant the program text still holds.
fn grows_in_place(imports: &str, body: &str, expected: &str, at_most: u64) {
    for (engine, n) in ["vm", "tree-walker"]
        .iter()
        .zip(copied(imports, body, expected))
    {
        assert!(n <= at_most, "{engine} copied {n} elements for {body}");
    }
}

const MAIN: &str = "#[Entry(kind: EntryKind.Cli)] function main(): void";
const LOOP: &str = "mutable int i = 0; while (i < 500)";

#[test]
fn a_list_grown_in_a_local_is_not_copied() {
    let body = format!(
        "{MAIN} {{ mutable List<int> xs = [0]; \
         {LOOP} {{ xs = List.append(xs, i); i = i + 1; }} Output.printLine(\"{{List.length(xs)}}\"); }}"
    );
    grows_in_place("import Core.List;", &body, "501\n", 4);
    let chain = format!(
        "{MAIN} {{ mutable List<int> xs = [0]; \
         {LOOP} {{ xs = xs.append(i).append(1); i = i + 1; }} Output.printLine(\"{{List.length(xs)}}\"); }}"
    );
    grows_in_place("import Core.List;", &chain, "1001\n", 4);
    let joined = format!(
        "{MAIN} {{ mutable List<int> xs = [0]; List<int> two = [1, 2]; \
         {LOOP} {{ xs = List.concat(xs, two); i = i + 1; }} Output.printLine(\"{{List.length(xs)}}\"); }}"
    );
    grows_in_place("import Core.List;", &joined, "1001\n", 4);
}

#[test]
fn a_list_grown_in_a_field_a_static_or_an_element_is_not_copied() {
    let field = format!(
        "class Box {{ public static mutable List<int> all = [0]; \
           constructor(public mutable List<int> items) {{}} \
           function add(int x): void {{ this.items = List.append(this.items, x); }} }} \
         {MAIN} {{ Box b = new Box([0]); {LOOP} {{ b.add(i); Box.all = List.append(Box.all, i); \
           i = i + 1; }} Output.printLine(\"{{List.length(b.items)}} {{List.length(Box.all)}}\"); }}"
    );
    grows_in_place("import Core.List;", &field, "501 501\n", 4);
    let element = format!(
        "{MAIN} {{ mutable Map<string, List<int>> m = [\"a\" => [0]]; \
           mutable List<List<List<int>>> g = [[[0], [0]]]; \
         {LOOP} {{ m[\"a\"] = List.append(m[\"a\"], i); g[0][1] = List.append(g[0][1], i); i = i + 1; }} \
         Output.printLine(\"{{List.length(m[\"a\"])}} {{List.length(g[0][1])}}\"); }}"
    );
    grows_in_place("import Core.List;", &element, "501 501\n", 4);
}

/// Taking the last element off, the stack idiom: the rest stays where it is.
#[test]
fn a_list_shrunk_from_its_end_is_not_copied() {
    let body = format!(
        "{MAIN} {{ mutable List<int> xs = List.fill(1, 600); {LOOP} {{ \
           xs = List.take(xs, List.length(xs) - 1); xs = List.slice(xs, 0, 600); i = i + 1; }} \
         Output.printLine(\"{{List.length(xs)}}\"); }}"
    );
    grows_in_place("import Core.List;", &body, "100\n", 4);
}

/// The control: with a second binding alive the counter must see the copy.
#[test]
fn a_shared_list_is_copied() {
    let body = format!(
        "{MAIN} {{ mutable List<int> xs = List.fill(0, 100); List<int> kept = xs; \
         xs = List.append(xs, 1); Output.printLine(\"{{List.length(xs)}} {{List.length(kept)}}\"); }}"
    );
    assert_eq!(copied("import Core.List;", &body, "101 100\n"), [100, 100]);
}

/// PERF-MAP-INSERT-QUADRATIC: `Map.set`, `Map.remove`, `Map.merge`, `Set.add`, `Set.remove`, from a
/// local and from a field.
#[test]
fn a_map_and_a_set_changed_in_a_loop_are_not_copied() {
    let map = format!(
        "class Reg {{ constructor(public mutable Map<int, int> held) {{}} \
           function put(int k): void {{ this.held = Map.set(this.held, k, k); }} }} \
         {MAIN} {{ mutable Map<int, int> m = [0 => 0]; Reg r = new Reg([0 => 0]); \
         {LOOP} {{ m = Map.set(m, i, i); r.put(i); m = Map.merge(m, [i => 1]); \
           if (i % 5 == 0) {{ m = Map.remove(m, i); }} i = i + 1; }} \
         Output.printLine(\"{{Map.size(m)}} {{Map.size(r.held)}}\"); }}"
    );
    grows_in_place("import Core.Map;", &map, "400 500\n", 4);
    let set = format!(
        "{MAIN} {{ mutable Set<string> s = Set.of([\"x\"]); \
         {LOOP} {{ s = s.add(\"k{{i}}\"); if (i % 5 == 0) {{ s = Set.remove(s, \"k{{i}}\"); }} i = i + 1; }} \
         Output.printLine(\"{{Set.size(s)}}\"); }}"
    );
    grows_in_place("import Core.Set;", &set, "401\n", 4);
}

/// PERF-LOSS-STRAPPEND's siblings: a string grown in a local, a field, a static, by `+` and by an
/// interpolation that starts with it.
#[test]
fn a_string_grown_in_a_loop_is_not_copied() {
    let body = format!(
        "class Log {{ static mutable string all = \"\"; constructor(public mutable string text) {{}} \
           function add(string more): void {{ this.text = this.text + more; Log.all = Log.all + more; }} \
           static function size(): int {{ return String.length(Log.all); }} }} \
         {MAIN} {{ mutable string s = \"\"; Log log = new Log(\"\"); \
         {LOOP} {{ s = s + \"a\" + \"b\"; log.add(\"cd\"); i = i + 1; }} \
         Output.printLine(\"{{String.length(s)}} {{String.length(log.text)}} {{Log.size()}}\"); }}"
    );
    // One copy each when the string leaves the inline size.
    grows_in_place("import Core.String;", &body, "1000 1000 1000\n", 200);
    let onto = format!(
        "{MAIN} {{ mutable string s = \"\"; {LOOP} {{ s = \"{{s}}{{i}},\"; i = i + 1; }} \
         Output.printLine(\"{{String.length(s)}}\"); }}"
    );
    let program = compile_source(&format!(
        "package Main; import Core.Output; import Core.String; \
         import Core.Runtime.Entry; import Core.Runtime.EntryKind; {onto}"
    ));
    let (out, _exit, in_place) = Vm::new(&program).run_main_counting().unwrap();
    assert_eq!(out, "1890\n");
    assert!(in_place >= 450, "in-place appends = {in_place}");
}

/// PERF-DEQUE-PRIORITYQUEUE: 500 calls of each kind on a queue of 500 that nothing else holds.
#[test]
fn a_deque_and_a_priority_queue_do_not_copy_their_items() {
    let deque = format!(
        "{MAIN} {{ Deque<int> d = new Deque(new List<int>()); \
         {LOOP} {{ d.pushBack(i); d.pushFront(i); i = i + 1; }} \
         mutable int sum = 0; \
         while (!d.isEmpty()) {{ sum = sum + (d.popFront() ?? 0); if (var x = d.popBack()) {{ sum = sum + x; }} }} \
         Output.printLine(\"{{sum}}\"); }}"
    );
    grows_in_place("import Core.Deque;", &deque, "249500\n", 200);
    let queue = format!(
        "{MAIN} {{ PriorityQueue<int> q = new PriorityQueue(new List<int>()); \
         {LOOP} {{ q.insert(i, (i * 7) % 11); i = i + 1; }} \
         mutable int sum = 0; while (!q.isEmpty()) {{ sum = sum + (q.extractMax() ?? 0); }} \
         Output.printLine(\"{{sum}}\"); }}"
    );
    let imports = "import Core.PriorityQueue;";
    grows_in_place(imports, &queue, "124750\n", 200);
}
