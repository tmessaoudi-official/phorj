//! `phg explain` — the codes about what a lambda captures (DEC-357).

pub(super) fn text(code: &str) -> Option<&'static str> {
    Some(match code {
        "E-CAPTURE-WRITE" => {
            "E-CAPTURE-WRITE — a lambda assigns a local variable of the function around it.\n\n\
             A lambda captures the locals it uses BY VALUE: it gets its own copy when it is created.\n\
             Assigning that local inside the lambda changes only the copy, so the caller never sees the\n\
             write. The same holds for an element (`xs[0] = 1`) of a captured list or map. Rather than\n\
             run a write that does nothing, the checker refuses it:\n\n\
             \x20   mutable int total = 0;\n\
             \x20   discard List.map(nums, function(int x): int { total = total + x; return x; });  // refused\n\n\
             To ACCUMULATE, fold instead: `int total = List.reduce(nums, 0, function(int acc, int x): int\n\
             => acc + x);` (or `List.sumBy`, `List.count`), or return the value from the lambda.\n\n\
             To SHARE STATE the caller sees, capture a box: `import Core.Mutable;`, then\n\
             `Mutable<int> total = new Mutable(0);` and `total.value = total.value + x;` inside the lambda.\n\
             Any object works the same way, since an object is shared rather than copied: assigning a\n\
             field of a captured object is allowed. The lambda's own parameters and locals stay assignable.\n"
        }
        _ => return None,
    })
}
