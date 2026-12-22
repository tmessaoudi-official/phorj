//! `String.levenshtein`, `similarText` and `similarTextPercent` count code points on every leg.

use crate::{agrees, program};

fn distances(a: &str, b: &str) -> String {
    let main = format!(
        "string a = \"{a}\"; string b = \"{b}\"; \
         Output.printLine(\"{{String.levenshtein(a, b)}} {{String.similarText(a, b)}} {{String.similarTextPercent(a, b)}}\");"
    );
    program(&["Core.String"], "", &main)
}

#[test]
fn distances_count_code_points() {
    let cases = [
        ("kitten", "sitting", "3 4 61.53846153846154\n"),
        ("", "", "0 0 0\n"),
        ("café", "cafe", "1 3 75\n"),
        ("café", "", "4 0 0\n"),
        ("", "日本", "2 0 0\n"),
        ("naïve", "naive", "1 4 80\n"),
        ("日本語", "日木語", "1 2 66.66666666666667\n"),
        ("😀é", "é😀", "2 1 50\n"),
        ("Grüße", "Grüße", "0 5 100\n"),
        ("World", "Wörld", "1 4 80\n"),
        // One code point against two: a decomposed accent is an edit of its own.
        ("e\\u{301}", "\\u{e9}", "2 0 0\n"),
    ];
    for (a, b, want) in cases {
        agrees(&distances(a, b), want);
    }
}

#[test]
fn the_first_longest_run_wins_as_in_php() {
    // Swapping the two texts changes PHP's answer; the code-point search keeps that order.
    agrees(
        &distances("PHP IS GREAT", "WITH MYSQL"),
        "11 3 27.272727272727273\n",
    );
    agrees(
        &distances("WITH MYSQL", "PHP IS GREAT"),
        "11 2 18.181818181818183\n",
    );
    agrees(
        &distances("PHP IS GRÉAT", "WITH MYSQL"),
        "11 3 27.272727272727273\n",
    );
    agrees(
        &distances("WITH MYSQL", "PHP IS GRÉAT"),
        "11 2 18.181818181818183\n",
    );
}
