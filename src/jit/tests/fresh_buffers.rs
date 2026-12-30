//! A record that starts with nothing in it: native code writes its first bytes without a look at how much
//! room there is, so each way to open one gives it a buffer.

use super::catch_pads::throws_like_the_oracle;

/// Each on a context of its own: a record used before keeps its buffer.
fn natively(functions: &str) {
    for n in [1, 3, 50] {
        throws_like_the_oracle(functions, &[n], true);
    }
}

#[test]
fn a_text_opened_empty_has_room_for_a_first_piece() {
    natively(
        "function bench(int n): int { mutable string s = \"\"; mutable int i = 0;\n\
         while (i < n) { s = s + \"\" + \"\"; i = i + 1; }\n\
         return String.length(s + \"ab\"); }",
    );
}

#[test]
fn a_text_opened_empty_takes_short_pieces() {
    natively(
        "function bench(int n): int { mutable string s = \"\"; mutable int i = 0;\n\
         while (i < n) { s = s + \"abc\" + \"defghijk\"; i = i + 1; }\n\
         return String.length(s); }",
    );
}

#[test]
fn a_list_set_to_one_element_can_grow() {
    natively(
        "function bench(int n): int { mutable List<int> xs = [7, 8]; mutable int t = 0; mutable int i = 0;\n\
         while (i < n) { xs = [i]; xs = List.append(xs, i); t = t + List.length(xs); i = i + 1; }\n\
         return t; }",
    );
}

/// A list appended to after it was made elsewhere is copied into a record, whatever its form was.
#[test]
fn a_list_made_elsewhere_can_grow() {
    natively(
        "function bench(int n): int { mutable List<int> xs = [7, 8]; mutable int t = 0; mutable int i = 0;\n\
         while (i < n) { xs = [i, i + 1, 5];\n\
         xs = List.append(xs, i); xs = List.append(xs, 9); t = t + List.length(xs) + xs[1] + xs[3]; i = i + 1; }\n\
         return t; }",
    );
}
