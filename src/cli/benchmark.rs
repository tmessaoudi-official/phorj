use std::time::{Duration, Instant};

use crate::compiler::compile_with;
use crate::interpreter::interpret;
use crate::mem;
use crate::vm::Vm;

use super::*;

/// Default sample count for `phg benchmark`. Odd, so the median is a real observed sample rather
/// than an average of two; large enough to damp scheduler jitter on the small M2 corpus without
/// making the CLI feel slow.
const BENCH_DEFAULT_ITERS: usize = 101;

/// `bench`: *measure* the M2 thesis ("the VM executes faster than the tree-walker") instead of
/// asserting it. Parses+checks once, then reports median-of-N wall-clock for the front-end
/// (parse+check), the one-time bytecode compile, and each backend's execution phase, plus a
/// speedup verdict. Establishes the baseline that turns every later perf claim (Copy-on-`Op`,
/// deep-copy elimination, hot-path micro-perf) from Speculative into Verified — no perf-motivated
/// change should ship without a before/after number from this harness.
pub fn cmd_benchmark(src: &str) -> Result<String, String> {
    bench_report(src, BENCH_DEFAULT_ITERS)
}

/// `bench --vs-php`: the standard bench report plus a transpile-and-time-PHP comparison (Track D).
pub fn cmd_benchmark_vs_php(src: &str) -> Result<String, String> {
    bench_report_opts(src, BENCH_DEFAULT_ITERS, true, false)
}

/// `bench --json`: the same measurements as a machine-readable JSON object (for cross-language
/// diffing / CI), instead of the human report (M-DOGFOOD W9).
pub fn cmd_benchmark_json(src: &str) -> Result<String, String> {
    bench_report_opts(src, BENCH_DEFAULT_ITERS, false, true)
}

/// `bench --vs-php --json`: JSON output including the PHP median (M-DOGFOOD W9).
pub fn cmd_benchmark_vs_php_json(src: &str) -> Result<String, String> {
    bench_report_opts(src, BENCH_DEFAULT_ITERS, true, true)
}

/// The PHP `--vs-php` times: `PHORJ_PHP`, else the first `php` on `PATH`.
fn php_program() -> String {
    let set = std::env::var("PHORJ_PHP").ok();
    set.filter(|p| !p.is_empty())
        .unwrap_or_else(|| "php".to_string())
}

/// Which PHP `php` is, and what its speed depends on: the build, OPcache, the JIT and the `php.ini` it
/// reads. `None` when it does not run.
fn php_label(php: &str) -> Option<String> {
    const ASK: &str =
        "$s = function_exists('opcache_get_status') ? @opcache_get_status(false) : false; \
        echo PHP_VERSION, ' (', PHP_BINARY, '), ', PHP_ZTS ? 'thread-safe, ' : '', \
        PHP_DEBUG ? 'DEBUG build, ' : '', 'OPcache ', $s ? 'on' : 'off', \
        ', JIT ', !empty($s['jit']['on']) ? 'on' : 'off', \
        ', php.ini: ', php_ini_loaded_file() ?: 'none';";
    let out = std::process::Command::new(php)
        .args(["-r", ASK])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !text.is_empty()).then(|| format!("PHP {text}"))
}

/// Transpile `prog` to PHP, gate its output against `expected` (the Phorj backends' shared output),
/// then median-time `php <file>`. Returns a report section comparing PHP to the faster Phorj backend
/// (`tw`/`vm` medians), or a graceful note when `php` is absent or the transpiled output diverges.
/// Each sample spawns a `php` process — that cost is part of what's measured and is called out.
///
/// Returns the report text **and** the measured PHP median (`Some` only when the timing succeeded and
/// the transpiled output matched), so a JSON caller can include the number without re-parsing the text.
fn php_bench_section(
    prog: &Program,
    reified: &crate::checker::Reified,
    iters: usize,
    expected: &str,
    tw: Duration,
    vm: Duration,
) -> (String, Option<Duration>) {
    let php_bin = php_program();
    let Some(ver) = php_label(&php_bin) else {
        return (
            format!(
                "\nvs PHP: `{php_bin}` does not run — skipping (put php on PATH, or name one in \
                 PHORJ_PHP)\n"
            ),
            None,
        );
    };
    let php_src = match crate::transpile::emit(prog, reified) {
        Ok(s) => s,
        Err(e) => {
            return (
                format!("\nvs PHP: transpile failed ({e}) — skipping\n"),
                None,
            )
        }
    };
    // A private directory, not a `<pid>` name in the shared temp dir (panel 2026-10-08).
    let Ok(scratch) = crate::tempdir::private_temp_dir("phorj-bench") else {
        return (
            "\nvs PHP: could not create a temp dir — skipping\n".to_string(),
            None,
        );
    };
    let path = scratch.join("bench.php");
    if std::fs::write(&path, &php_src).is_err() {
        let _ = std::fs::remove_dir_all(&scratch);
        return (
            "\nvs PHP: could not write temp file — skipping\n".to_string(),
            None,
        );
    }
    let run_php = || -> Result<String, String> {
        let o = std::process::Command::new(&php_bin)
            .arg(&path)
            .output()
            .map_err(|e| e.to_string())?;
        if !o.status.success() {
            return Err(format!(
                "php exited {}: {}",
                o.status.code().unwrap_or(-1),
                String::from_utf8_lossy(&o.stderr).trim()
            ));
        }
        Ok(String::from_utf8_lossy(&o.stdout).into_owned())
    };
    let (section, php_med): (String, Option<Duration>) = match run_php() {
        Err(e) => (format!("\nvs PHP: run failed ({e}) — skipping\n"), None),
        // Output-identity gate — the same parity contract used between the Phorj backends. A
        // divergence is a transpile-bug report, not a timing result.
        Ok(out) if out != expected => (
            format!(
                "\nvs PHP: transpiled output differs from Phorj ({} vs {} bytes) — skipping \
                 (transpile divergence, not a timing result)\n",
                out.len(),
                expected.len()
            ),
            None,
        ),
        Ok(_) => match median_of(iters, run_php) {
            Err(e) => (format!("\nvs PHP: timing failed ({e})\n"), None),
            Ok(php) => {
                let mut s = format!("\nvs PHP — {ver}\n");
                s.push_str(&format!(
                    "  php run       {}  (spawns a process per sample)\n",
                    fmt_dur(php)
                ));
                let best = tw.min(vm);
                let best_name = if vm <= tw { "vm" } else { "tree-walk" };
                let (a, b) = (best.as_nanos(), php.as_nanos());
                if a > 0 && b > 0 {
                    if a <= b {
                        s.push_str(&format!(
                            "  winner: Phorj ({best_name}) — {:.2}× faster than PHP ({} → {})\n",
                            b as f64 / a as f64,
                            fmt_dur(php),
                            fmt_dur(best)
                        ));
                    } else {
                        s.push_str(&format!(
                            "  winner: PHP — {:.2}× faster than Phorj ({best_name}) ({} → {})\n",
                            a as f64 / b as f64,
                            fmt_dur(best),
                            fmt_dur(php)
                        ));
                    }
                }
                s.push_str(
                    "  note: PHP timing includes process spawn and depends on opcache/JIT (php.ini)\n",
                );
                (s, Some(php))
            }
        },
    };
    let _ = std::fs::remove_dir_all(&scratch);
    (section, php_med)
}

/// Median wall-clock of `f` over `iters` samples after one untimed warmup. Generic over the
/// closure's `Ok` value so the same path times the interpreter (`String`), the VM (`String`), and
/// the compiler (`BytecodeProgram`). Propagates the first error — a faulting program can't be
/// benchmarked. The warmup pays one-time allocation/cache costs outside the measured window.
fn median_of<T>(
    iters: usize,
    mut f: impl FnMut() -> Result<T, String>,
) -> Result<Duration, String> {
    f()?; // warmup (untimed)
    let mut samples: Vec<Duration> = Vec::with_capacity(iters);
    for _ in 0..iters {
        let t0 = Instant::now();
        f()?;
        samples.push(t0.elapsed());
    }
    samples.sort_unstable();
    Ok(samples[samples.len() / 2])
}

/// Adaptive duration rendering (ns / µs / ms) so a fast and a slow stage stay legible in the same
/// report instead of a fixed unit truncating one of them to `0.000`.
fn fmt_dur(d: Duration) -> String {
    let ns = d.as_nanos();
    if ns < 1_000 {
        format!("{ns} ns")
    } else if ns < 1_000_000 {
        format!("{:.3} µs", ns as f64 / 1_000.0)
    } else {
        format!("{:.3} ms", ns as f64 / 1_000_000.0)
    }
}

/// Peak resident-memory *growth* (KiB) a single run of `f` causes: rewind the kernel high-water
/// mark, sample the current RSS, run `f` once, then read the new peak and subtract the baseline.
/// Resetting the mark per phase makes the number baseline-independent, so the tree-walker and VM
/// stay comparable even though they execute sequentially in one process (and glibc rarely returns
/// freed pages to the OS, so a lifetime peak would unfairly charge each later phase for the
/// earlier ones). `None` when `/proc` is unavailable (non-Linux). One run is enough — peak memory
/// is deterministic, so there's nothing to median. Propagates a faulting program's error.
fn peak_growth_of<T>(mut f: impl FnMut() -> Result<T, String>) -> Result<Option<u64>, String> {
    mem::reset_peak_rss();
    let before = mem::current_rss_kb();
    f()?;
    let peak = mem::peak_rss_kb();
    // `saturating_sub`: if the peak somehow reads below the baseline (sampling race), report 0
    // growth rather than underflowing.
    Ok(match (before, peak) {
        (Some(b), Some(p)) => Some(p.saturating_sub(b)),
        _ => None,
    })
}

/// Render an optional KiB measurement adaptively (`KiB` / `MiB`), or `n/a` when unavailable.
fn fmt_kb(kb: Option<u64>) -> String {
    match kb {
        None => "n/a".to_string(),
        Some(k) if k < 1024 => format!("{k} KiB"),
        Some(k) => format!("{:.2} MiB", k as f64 / 1024.0),
    }
}

/// The bench engine (separated from [`cmd_benchmark`] so tests can pass a small `iters`). Runs on the
/// deep-stack worker like every other pipeline command.
pub(super) fn bench_report(src: &str, iters: usize) -> Result<String, String> {
    bench_report_opts(src, iters, false, false)
}

/// Bench engine with an opt-in PHP comparison (`--vs-php`, Track D) and an opt-in JSON output
/// (`--json`, M-DOGFOOD W9). `vs_php` transpiles the program, gates its PHP output against the Phorj
/// backends' output, and median-times `php <file>`. `json` emits the same measurements as a
/// machine-readable object instead of the human report.
pub(super) fn bench_report_opts(
    src: &str,
    iters: usize,
    vs_php: bool,
    json: bool,
) -> Result<String, String> {
    on_deep_stack(|| {
        // Thread the checker's reified-operand side-table into the VM compile (the byte-identical
        // path `cmd_run` uses) so a program whose arithmetic operand is a method/field result
        // (`a.join() + b.join()`, `box.get() + 1`) compiles here exactly as it runs — not rejected
        // by `ctype` falling through to `method_rets` (a interp ≠ VM divergence).
        // Invariant 14 (panel round 3, C7/F1): `--vs-php` EMITS and EXECUTES PHP, so it is a
        // transpile path and must refuse native-only modules with the ladder's own code — before
        // expansion, like every other caller of the gate — instead of emitting, running the PHP, and
        // reporting the crash as a "transpile divergence" with exit 0.
        if vs_php {
            super::ladder::reject_native_only_transpile(&super::lex_parse(src)?)?;
        }
        let (prog, reified) = parse_checked_reified(src)?;
        super::pipeline::foreign_runtime_gate(&prog)?;
        let program = compile_with(&prog, &reified).map_err(|e| e.to_string())?;

        // Cold memory probe — measured *first*, before the parity gate and timing loops warm the
        // allocator. Peak-RSS growth is only meaningful from a cold heap: once glibc has mapped
        // pages it almost never returns them to the OS, so a post-warmup or sequential
        // per-backend figure reads ~0 and misleads. One honest cold-run number, plus the process
        // peak below, is the defensible memory signal (full per-backend attribution would need a
        // fresh process per backend — out of scope here).
        let cold_alloc = peak_growth_of(|| interpret(&prog).map_err(|e| e.to_string()))?;

        // JIT hot-function cache (b3b), shared across the parity gate AND every timed iteration so
        // Cranelift compilation happens ONCE — at the untimed parity gate below — and the timed loop
        // measures warm native runs (a per-`Vm` cache would time cold compile against php's warmed
        // JIT and erase the win). On a non-jit build `make_vm` is just `Vm::new`.
        #[cfg(feature = "jit")]
        let jit_cache = std::rc::Rc::new(std::cell::RefCell::new(crate::vm::JitCache::new()));
        let make_vm = || {
            #[cfg(feature = "jit")]
            if crate::vm::jit_enabled() {
                return Vm::new(&program).with_jit(jit_cache.clone());
            }
            Vm::new(&program)
        };

        // Output-identity gate: comparing the speed of two backends that *disagree* is
        // meaningless. This is the differential harness's parity contract, enforced here at run
        // time before any timing — if it ever fails, the divergence (not the timing) is the news.
        // (Sharing `make_vm` here also compiles the JIT graph once, untimed, and verifies the
        // jit-accelerated output matches the tree-walker.)
        let tw_out = interpret(&prog).map_err(|e| e.to_string())?;
        let vm_out = make_vm().run().map_err(|e| e.to_string())?;
        if tw_out != vm_out {
            return Err(format!(
                "bench aborted: backends disagree — tree-walk produced {} bytes, vm {} bytes; \
                 fix parity (see the differential harness) before benchmarking",
                tw_out.len(),
                vm_out.len()
            ));
        }

        let front = median_of(iters, || parse_checked(src))?;
        let comp = median_of(iters, || {
            compile_with(&prog, &reified).map_err(|e| e.to_string())
        })?;
        let tw = median_of(iters, || interpret(&prog).map_err(|e| e.to_string()))?;
        let vm = median_of(iters, || make_vm().run().map_err(|e| e.to_string()))?;

        // Branch on integer nanos (no float equality); convert to f64 only for the ratio display.
        let tw_ns = tw.as_nanos();
        let vm_ns = vm.as_nanos();
        let verdict = if tw_ns == 0 || vm_ns == 0 {
            "verdict: backend execution too fast to measure at this sample size — \
             use a heavier corpus"
                .to_string()
        } else if vm_ns <= tw_ns {
            format!(
                "verdict: vm run is {:.2}× faster than tree-walk run ({} → {})",
                tw_ns as f64 / vm_ns as f64,
                fmt_dur(tw),
                fmt_dur(vm)
            )
        } else {
            format!(
                "verdict: tree-walk run is {:.2}× faster than vm run ({} → {})",
                vm_ns as f64 / tw_ns as f64,
                fmt_dur(vm),
                fmt_dur(tw)
            )
        };

        // The PHP median (when `--vs-php`) — captured whether we emit text or JSON, so `--json`
        // includes it. Computed once here so the text and JSON paths agree.
        let (php_section, php_med) = if vs_php {
            php_bench_section(&prog, &reified, iters, &tw_out, tw, vm)
        } else {
            (String::new(), None)
        };

        if json {
            // Hand-built JSON (std-only, no serde). Durations in integer nanoseconds; the vm speedup
            // is a float (or null when unmeasurable); memory in KiB (or null off-Linux).
            let vm_speedup = if tw_ns > 0 && vm_ns > 0 {
                format!("{:.4}", tw_ns as f64 / vm_ns as f64)
            } else {
                "null".to_string()
            };
            let opt_ns =
                |d: Option<Duration>| d.map_or("null".to_string(), |d| d.as_nanos().to_string());
            let opt_kb = |k: Option<u64>| k.map_or("null".to_string(), |k| k.to_string());
            let j = format!(
                "{{\"iters\":{iters},\"output_bytes\":{ob},\"parse_check_ns\":{fr},\
                 \"compile_ns\":{co},\"tree_walk_ns\":{tw},\"vm_ns\":{vm},\"vm_speedup\":{sp},\
                 \"php_ns\":{php},\"cold_rss_kib\":{cold},\"peak_rss_kib\":{peak},\
                 \"resident_rss_kib\":{res}}}\n",
                ob = tw_out.len(),
                fr = front.as_nanos(),
                co = comp.as_nanos(),
                tw = tw.as_nanos(),
                vm = vm.as_nanos(),
                sp = vm_speedup,
                php = opt_ns(php_med),
                cold = opt_kb(cold_alloc),
                peak = opt_kb(mem::peak_rss_kb()),
                res = opt_kb(mem::current_rss_kb()),
            );
            return Ok(j);
        }

        let mut out = String::new();
        out.push_str(&format!(
            "phg benchmark — median of {iters} (warmup 1, std Instant)\n"
        ));
        out.push_str(&format!(
            "output: {} bytes, identical on both backends\n\n",
            tw_out.len()
        ));
        out.push_str(&format!("  parse+check   {}\n", fmt_dur(front)));
        out.push_str(&format!(
            "  compile       {}  (one-time, vm only)\n",
            fmt_dur(comp)
        ));
        out.push_str(&format!("  tree-walk run {}\n", fmt_dur(tw)));
        out.push_str(&format!("  vm run        {}\n\n", fmt_dur(vm)));
        out.push_str(&verdict);
        out.push('\n');

        // Optional PHP comparison (Track D) — appended after the Phorj verdict, before memory.
        if vs_php {
            out.push_str(&php_section);
        }

        // Memory (Linux /proc). The cold-run growth (captured before any warmup) is the workload's
        // own resident footprint for one execution; the process figures are the bench process's
        // lifetime high-water mark and current resident set.
        match cold_alloc {
            None => out.push_str("\nmemory: unavailable on this platform (requires Linux /proc)\n"),
            Some(g) => {
                out.push_str("\nmemory\n");
                out.push_str(&format!(
                    "  cold run      +{} RSS  (one tree-walk execution from a cold heap)\n",
                    fmt_kb(Some(g))
                ));
                out.push_str(&format!(
                    "  process peak  {}  (VmHWM)\n",
                    fmt_kb(mem::peak_rss_kb())
                ));
                out.push_str(&format!(
                    "  resident now  {}  (VmRSS)\n",
                    fmt_kb(mem::current_rss_kb())
                ));
            }
        }
        Ok(out)
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn vs_php_refuses_a_native_only_module_before_emitting_anything() {
        // Invariant 14 (panel round 3, C7/F1). The gate runs BEFORE the php probe, so this holds
        // with or without `php` on PATH.
        let src = "package Main;\nimport Core.Database;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\n#[Entry(kind: EntryKind.Cli)]\nfunction main(): void { }\n";
        let err =
            super::cmd_benchmark_vs_php(src).expect_err("a native-only module must be refused");
        assert!(err.contains("E-TRANSPILE-DB"), "got: {err}");
        // The plain benchmark (no PHP leg) still accepts the same program: the gate is scoped to
        // the path that emits PHP.
        assert!(
            super::cmd_benchmark(src).is_ok(),
            "the non-PHP benchmark must not be gated"
        );
    }
}
