//! One program whose hot functions the JIT compiles (int, float, string and list work), run on both
//! engines. It holds nothing Unix-only, so CI's Windows job runs it (JIT-WINDOWS-ABI): there the native
//! code is switched off, and the default engine must still print what the tree-walker prints.

use phorj::cli::{cmd_run, cmd_treewalk};

const SRC: &str = r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output;
function sum(int n): int { mutable int s = 0; for (int i in 0..n) { s = s + i * 2; } return s; }
function mean(int n): float { mutable float s = 0.0; for (int i in 0..n) { s = s + 1.5; } return s / 4.0; }
function fib(int n): int { if (n < 2) { return n; } return fib(n - 1) + fib(n - 2); }
function text(int n): string { mutable string s = ""; for (int i in 0..n) { s = "{s}ab"; } return s; }
function total(List<int> xs): int { mutable int s = 0; for (int x in xs) { s = s + x; } return s; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
  Output.printLine("{sum(1000)} {mean(8)} {fib(15)} {text(4)} {total([1, 2, 3])}");
}
"#;

const WANT: &str = "999000 3 610 abababab 6\n";

#[test]
fn both_engines_agree_on_hot_functions() {
    assert_eq!(cmd_treewalk(SRC).expect("tree-walker"), WANT);
    assert_eq!(cmd_run(SRC).expect("default engine"), WANT);
}

#[cfg(feature = "jit")]
#[test]
fn native_code_is_off_on_windows_only() {
    assert_eq!(phorj::jit::TARGET_SUPPORTED, !cfg!(windows));
}
