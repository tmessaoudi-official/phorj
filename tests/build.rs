//! M2.5: `phg build` produces a self-executing binary whose output is byte-identical to
//! `phg run` (the VM) on the same program (the parity spine extended to the distribution layer).
//! Phase 1 = host; Phase 2 adds cross-target parity (toolchain-gated, graceful skip).
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_phg");

/// Skip-aware: true iff cargo-zigbuild and the given rustup target are both available.
fn cross_toolchain_ready(target: &str) -> bool {
    let zb = Command::new("cargo-zigbuild").arg("--version").output();
    if !matches!(zb, Ok(o) if o.status.success()) {
        eprintln!("skipping: cargo-zigbuild unavailable");
        return false;
    }
    let tl = Command::new("rustup")
        .args(["target", "list", "--installed"])
        .output();
    let ok = matches!(&tl, Ok(o) if String::from_utf8_lossy(&o.stdout).lines().any(|l| l.trim() == target));
    if !ok {
        eprintln!("skipping: rustup target {target} not installed");
    }
    ok
}

/// Skip-aware: true iff `llvm-objcopy` (or `$PHORJ_OBJCOPY`) can run. Host `phg build` shells out
/// to it to embed the `.phorj` section. Most host-build tests **skip** where it is absent; the
/// exception is `built_binary_keeps_stdout_written_before_a_fault`, which asserts it (DEC-530: it
/// must not pass by skipping), so `cargo test` needs llvm-objcopy (see CONTRIBUTING.md). Both the
/// `gate` and `cross-build` CI jobs install it, so no CI job skips these tests. Mirrors
/// `cross_toolchain_ready`'s philosophy for the zig / cargo-zigbuild toolchain.
fn objcopy_available() -> bool {
    let obj = std::env::var("PHORJ_OBJCOPY").unwrap_or_else(|_| "llvm-objcopy".into());
    let ok = Command::new(&obj)
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !ok {
        eprintln!("skipping: {obj} unavailable (host `phg build` needs llvm-objcopy)");
    }
    ok
}

/// Tier 3 (Phase 3a) — the full *distributed* path: a sourceless phg DOWNLOADS a prebuilt musl stub
/// from a fixture registry, sha256-verifies it (hand-rolled SHA-256 vs the host `sha256sum` that wrote
/// the manifest — a cross-implementation check), embeds the program, and the produced musl binary runs
/// byte-identically to the VM. Forces the download branch by running `phg build` from a dir with no
/// `Cargo.toml` and a fresh `XDG_CACHE_HOME`. Reuses the musl stub the cache already holds (built by
/// `phg build --target` here) so this adds no second full cross-compile. Toolchain-gated graceful skip.
#[test]
fn distributed_download_embed_run_matches_vm() {
    let target = "x86_64-unknown-linux-musl";
    if !cross_toolchain_ready(target) || !objcopy_available() {
        return;
    }
    if !matches!(Command::new("sha256sum").arg("--version").output(), Ok(o) if o.status.success()) {
        eprintln!("skipping: sha256sum unavailable");
        return;
    }
    let src = "examples/guide/operators.phg";

    // 1) Populate the standard cache with a real musl stub via the local build branch (we have
    //    Cargo.toml at the repo root), then locate that cached stub via the public `cache_dir`.
    let warm = std::env::temp_dir().join("phorj-dist-warm");
    let built = Command::new(BIN)
        .args(["build", src, "--target", target, "-o"])
        .arg(&warm)
        .output()
        .expect("warm build");
    assert!(
        built.status.success(),
        "warm build failed: {}",
        String::from_utf8_lossy(&built.stderr)
    );
    let _ = std::fs::remove_file(&warm);
    let bin_bytes = std::fs::read(BIN).expect("read phg bin");
    let cached_stub = phorj::bundle::cross::cache_dir(&bin_bytes)
        .expect("cache dir")
        .join(target)
        .join("phg");
    assert!(
        cached_stub.is_file(),
        "expected a cached musl stub to reuse"
    );

    // 2) Build a fixture registry from the cached stub + a manifest with its host-sha256sum hash.
    let root = std::env::temp_dir().join(format!("phorj-dist-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let reg = root.join("reg");
    let fresh_cache = root.join("cache");
    std::fs::create_dir_all(&reg).unwrap();
    std::fs::create_dir_all(&fresh_cache).unwrap();
    std::fs::copy(&cached_stub, reg.join(format!("phg-stub-{target}"))).unwrap();
    let sum = Command::new("sha256sum")
        .arg(reg.join(format!("phg-stub-{target}")))
        .output()
        .expect("sha256sum");
    let hash = String::from_utf8_lossy(&sum.stdout)
        .split_whitespace()
        .next()
        .unwrap()
        .to_string();
    std::fs::write(root.join("manifest.txt"), format!("{target} {hash}\n")).unwrap();

    // 3) A standalone program in a working dir WITHOUT Cargo.toml → forces the download branch; a
    //    fresh XDG_CACHE_HOME guarantees a cache miss so the download actually runs.
    let work = root.join("work");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::copy(src, work.join("prog.phg")).unwrap();
    let out = root.join("prog-musl");
    let dist = Command::new(BIN)
        .args(["build", "prog.phg", "--target", target, "-o"])
        .arg(&out)
        .current_dir(&work)
        .env("XDG_CACHE_HOME", &fresh_cache)
        .env("PHORJ_STUB_REGISTRY", format!("file://{}/", reg.display()))
        .env("PHORJ_STUB_MANIFEST", root.join("manifest.txt"))
        .output()
        .expect("distributed build");
    assert!(
        dist.status.success(),
        "distributed build failed: {}",
        String::from_utf8_lossy(&dist.stderr)
    );
    // The downloaded stub must have been verified and cached under the fresh cache.
    assert!(
        fresh_cache.join("phorj").join("stubs").is_dir(),
        "download did not populate the fresh cache"
    );

    // 4) The produced musl binary runs byte-identically to vm.
    let ran = Command::new(&out)
        .output()
        .expect("run downloaded-stub binary");
    let vm = Command::new(BIN).args(["run", src]).output().expect("run");
    assert_eq!(ran.stdout, vm.stdout, "downloaded-stub binary output != vm");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn cross_musl_binary_matches_vm() {
    // Tier 3 — native execution: x86_64-musl runs on this x86_64-linux box.
    let target = "x86_64-unknown-linux-musl";
    if !cross_toolchain_ready(target) {
        return;
    }
    let src = "examples/guide/operators.phg";
    let out = std::env::temp_dir().join("phorj-musl-parity");
    let built = Command::new(BIN)
        .args(["build", src, "--target", target, "-o"])
        .arg(&out)
        .output()
        .expect("build");
    assert!(
        built.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&built.stderr)
    );
    let ran = Command::new(&out).output().expect("run musl binary");
    let vm = Command::new(BIN).args(["run", src]).output().expect("run");
    let _ = std::fs::remove_file(&out);
    assert_eq!(ran.stdout, vm.stdout, "musl binary output != vm");
}

#[test]
fn cross_windows_section_round_trips() {
    // Tier 2 — dump round-trip: the windows .exe can't execute here; verify its embedded section.
    let target = "x86_64-pc-windows-gnu";
    if !cross_toolchain_ready(target) {
        return;
    }
    let src = "examples/guide/operators.phg";
    let out = std::env::temp_dir().join("phorj-win-parity.exe");
    let built = Command::new(BIN)
        .args(["build", src, "--target", target, "-o"])
        .arg(&out)
        .output()
        .expect("build");
    assert!(
        built.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&built.stderr)
    );
    // Dump the .phorj section back out and confirm it decodes to the original source.
    let dumped = std::env::temp_dir().join("phorj-win-section.bin");
    let objcopy = std::env::var("PHORJ_OBJCOPY").unwrap_or_else(|_| "llvm-objcopy".into());
    let st = Command::new(objcopy)
        .args(["--dump-section"])
        .arg(format!(".phorj={}", dumped.display()))
        .arg(&out)
        .status()
        .expect("objcopy dump");
    assert!(st.success());
    let section = std::fs::read(&dumped).expect("read dumped section");
    let expected = std::fs::read_to_string(src).expect("read src");
    // DEC-746 (1a): the section holds the project archive; the entry's text is in it unchanged.
    let (kind, payload, _) =
        phorj::bundle::container::decode_container_kind(&section).expect("a phorj container");
    assert_eq!(kind, phorj::bundle::container::KIND_ARCHIVE);
    let archive = phorj::bundle::archive::Archive::decode(&payload).expect("an archive");
    assert_eq!(
        archive.files.get(&archive.entry).map(String::as_str),
        Some(expected.as_str())
    );
    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(&dumped);
}

/// DEC-653 (a): `--role` reaches a `--target` build — the cross section carries the Web role and the
/// dev profile the flags asked for, not the defaults.
#[test]
fn cross_section_carries_the_role_and_profile() {
    use phorj::ast::EntryRole;
    use phorj::bundle::container::decode_container_full;
    use phorj::profile::Profile;
    let target = "x86_64-pc-windows-gnu";
    if !cross_toolchain_ready(target) {
        return;
    }
    let src = "examples/build/service.phg";
    let out = std::env::temp_dir().join("phorj-win-role.exe");
    let built = Command::new(BIN)
        .args([
            "build", src, "--role", "web", "--dev", "--target", target, "-o",
        ])
        .arg(&out)
        .output()
        .expect("build");
    assert!(
        built.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&built.stderr)
    );
    let dumped = std::env::temp_dir().join("phorj-win-role-section.bin");
    let objcopy = std::env::var("PHORJ_OBJCOPY").unwrap_or_else(|_| "llvm-objcopy".into());
    let st = Command::new(objcopy)
        .args(["--dump-section"])
        .arg(format!(".phorj={}", dumped.display()))
        .arg(&out)
        .status()
        .expect("objcopy dump");
    assert!(st.success());
    let section = std::fs::read(&dumped).expect("read dumped section");
    let (_, baked) = decode_container_full(&section).expect("a phorj container");
    assert_eq!((baked.profile, baked.role), (Profile::Dev, EntryRole::Web));
    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(&dumped);
}

#[test]
fn built_binary_matches_vm() {
    if !objcopy_available() {
        return;
    }
    let prog = "examples/realworld/ledger.phg";
    let out_bin = std::env::temp_dir().join(format!("phorj_built_{}", std::process::id()));
    let _ = std::fs::remove_file(&out_bin);

    let build = Command::new(BIN)
        .args(["build", prog, "-o", out_bin.to_str().unwrap()])
        .output()
        .expect("spawn build");
    assert!(
        build.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    let produced = Command::new(&out_bin).output().expect("run built binary");
    let expected = Command::new(BIN)
        .args(["run", prog])
        .output()
        .expect("spawn run");
    let _ = std::fs::remove_file(&out_bin);

    assert!(produced.status.success(), "built binary exited non-zero");
    assert_eq!(
        produced.stdout, expected.stdout,
        "built binary output diverged from vm"
    );
}

#[test]
fn built_binary_ignores_argv_runs_embedded() {
    if !objcopy_available() {
        return;
    }
    // v1 limitation: the embedded program ignores argv. Passing args must not change behavior.
    let prog = "examples/hello.phg";
    let out_bin = std::env::temp_dir().join(format!("phorj_built_argv_{}", std::process::id()));
    let _ = std::fs::remove_file(&out_bin);
    let build = Command::new(BIN)
        .args(["build", prog, "-o", out_bin.to_str().unwrap()])
        .output()
        .expect("spawn build");
    assert!(build.status.success());
    let with_args = Command::new(&out_bin)
        .args(["run", "ignored", "--whatever"])
        .output()
        .expect("run built");
    let _ = std::fs::remove_file(&out_bin);
    assert_eq!(
        String::from_utf8_lossy(&with_args.stdout),
        "Hello, Phorj!\n"
    );
}

/// R9-G-1: a built binary refuses a non-UTF-8 argument (exit 1, one line) instead of panicking.
#[cfg(unix)]
#[test]
fn built_binary_refuses_a_non_utf8_argument() {
    use std::os::unix::ffi::OsStrExt;
    if !objcopy_available() {
        return;
    }
    let out_bin = std::env::temp_dir().join(format!("phorj_built_utf8_{}", std::process::id()));
    let _ = std::fs::remove_file(&out_bin);
    let build = Command::new(BIN)
        .args([
            "build",
            "examples/hello.phg",
            "-o",
            out_bin.to_str().unwrap(),
        ])
        .output()
        .expect("spawn build");
    assert!(build.status.success());
    let out = Command::new(&out_bin)
        .arg(std::ffi::OsStr::from_bytes(b"\xff"))
        .output()
        .expect("run built");
    let _ = std::fs::remove_file(&out_bin);
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{err}");
    assert!(
        !err.contains("panicked") && err.contains("not valid UTF-8"),
        "{err}"
    );
}

/// R9-G-1: a built binary hands the program every argument after its own name (the `skip(1)` of
/// `program_args_or_exit`), and `main`'s `int` return is the exit status.
#[test]
fn built_binary_passes_its_arguments_to_the_program() {
    if !objcopy_available() {
        return;
    }
    let out_bin = std::env::temp_dir().join(format!("phorj_built_args_{}", std::process::id()));
    let _ = std::fs::remove_file(&out_bin);
    let build = Command::new(BIN)
        .args([
            "build",
            "examples/process/main-args.phg",
            "-o",
            out_bin.to_str().unwrap(),
        ])
        .output()
        .expect("spawn build");
    assert!(build.status.success());
    let out = Command::new(&out_bin)
        .args(["a", "é"])
        .output()
        .expect("run built");
    let _ = std::fs::remove_file(&out_bin);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "argc = 2\narg: a\narg: é\nmatches Process.arguments() = true\n"
    );
    assert_eq!(out.status.code(), Some(2));
}

/// SHUTDOWN-HANDLER-EXIT-LEAKS: a built binary whose `main` faults reports the fault and still exits
/// with the code a `Runtime.onShutdown` handler chose with `Runtime.exit(n)`, as PHP's `exit()` in a
/// shutdown function does after a fatal error; the next handler never runs.
#[test]
fn built_binary_exits_with_a_shutdown_handlers_code_after_a_fault() {
    if !objcopy_available() {
        return;
    }
    let src = std::env::temp_dir().join(format!("phorj_built_fh_{}.phg", std::process::id()));
    std::fs::write(
        &src,
        "package Main;\nimport Core.Output;\nimport Core.Runtime;\nimport Core.Runtime.{Entry, EntryKind};\nfunction div(int a, int b): int { return a / b; }\n#[Entry(kind: EntryKind.Cli)] function main(): void {\n    Runtime.onShutdown(function(): void { Output.printLine(\"h1\"); Runtime.exit(9); });\n    Runtime.onShutdown(function(): void { Output.printLine(\"h2\"); });\n    Output.printLine(\"main\");\n    int z = div(1, 0);\n}\n",
    )
    .expect("write source");
    let out_bin = std::env::temp_dir().join(format!("phorj_built_fh_{}", std::process::id()));
    let _ = std::fs::remove_file(&out_bin);
    let build = Command::new(BIN)
        .args([
            "build",
            src.to_str().unwrap(),
            "-o",
            out_bin.to_str().unwrap(),
        ])
        .output()
        .expect("spawn build");
    let _ = std::fs::remove_file(&src);
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let out = Command::new(&out_bin).output().expect("run built");
    let _ = std::fs::remove_file(&out_bin);
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(String::from_utf8_lossy(&out.stdout), "main\nh1\n", "{err}");
    assert!(err.contains("division by zero"), "{err}");
    assert_eq!(out.status.code(), Some(9), "{err}");
}

#[test]
fn build_rejects_ill_typed_program() {
    let bad = std::env::temp_dir().join(format!("phorj_bad_{}.phg", std::process::id()));
    std::fs::write(
        &bad,
        "#[Entry(kind: EntryKind.Cli)] function main() -> void { int x = \"no\"; }",
    )
    .unwrap();
    let out_bin = std::env::temp_dir().join(format!("phorj_bad_out_{}", std::process::id()));
    let _ = std::fs::remove_file(&out_bin);
    let build = Command::new(BIN)
        .args([
            "build",
            bad.to_str().unwrap(),
            "-o",
            out_bin.to_str().unwrap(),
        ])
        .output()
        .expect("spawn build");
    let _ = std::fs::remove_file(&bad);
    // Assert BEFORE cleanup: a meaningful "no binary emitted" check must observe the real state.
    assert_eq!(build.status.code(), Some(1), "ill-typed build must fail");
    assert!(String::from_utf8_lossy(&build.stderr).contains("type error"));
    assert!(
        !out_bin.exists(),
        "no binary should be emitted on validation failure"
    );
    let _ = std::fs::remove_file(&out_bin);
}

#[test]
fn build_rejects_dangling_o_flag() {
    // `build f.phg -o` with no value must be a usage error (exit 2), not a silent default-named
    // build. Run in a temp cwd with an absolute source so a buggy default build can't pollute the repo.
    let cwd = std::env::temp_dir().join(format!("phorj_argtest_o_{}", std::process::id()));
    std::fs::create_dir_all(&cwd).unwrap();
    let src = std::fs::canonicalize("examples/hello.phg").unwrap();
    let out = Command::new(BIN)
        .current_dir(&cwd)
        .args(["build", src.to_str().unwrap(), "-o"])
        .output()
        .expect("spawn build");
    let _ = std::fs::remove_dir_all(&cwd);
    assert_eq!(
        out.status.code(),
        Some(2),
        "dangling -o must be a usage error"
    );
}

#[test]
fn build_rejects_target_and_all_together() {
    let out = Command::new(BIN)
        .args([
            "build",
            "examples/guide/operators.phg",
            "--target",
            "x86_64-unknown-linux-musl",
            "--all",
        ])
        .output()
        .expect("run");
    assert_eq!(
        out.status.code(),
        Some(2),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn build_rejects_sign_flag_as_phase3() {
    let out = Command::new(BIN)
        .args(["build", "examples/guide/operators.phg", "--sign", "x"])
        .output()
        .expect("run");
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("Phase 3"));
}

#[test]
fn build_rejects_macos_target_as_deferred() {
    // F7: an apple/darwin --target must error clearly (deferred), never silently emit a Mach-O with a
    // mismatched `.phorj` section. The guard fires before rustup-target resolution, so this holds
    // even without the apple target installed. build_target -> Err -> main exits 1.
    let out = Command::new(BIN)
        .args([
            "build",
            "examples/guide/operators.phg",
            "--target",
            "x86_64-apple-darwin",
        ])
        .output()
        .expect("run");
    assert_eq!(
        out.status.code(),
        Some(1),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stderr).contains("deferred"));
}

#[test]
fn build_rejects_unknown_trailing_arg() {
    // An unrecognized trailing argument must error, not be silently ignored (which would write a
    // default-named binary). Same temp-cwd + absolute-source isolation.
    let cwd = std::env::temp_dir().join(format!("phorj_argtest_x_{}", std::process::id()));
    std::fs::create_dir_all(&cwd).unwrap();
    let src = std::fs::canonicalize("examples/hello.phg").unwrap();
    let out = Command::new(BIN)
        .current_dir(&cwd)
        .args(["build", src.to_str().unwrap(), "--bogus"])
        .output()
        .expect("spawn build");
    let _ = std::fs::remove_dir_all(&cwd);
    assert_eq!(
        out.status.code(),
        Some(2),
        "unknown trailing arg must be a usage error"
    );
}

/// M-DX S0: `phg build` bakes the profile into the artifact's container — Release by default, Dev
/// only with `--dev` — and (the keystone) the profile changes NO observable program output. A
/// shipped artifact is therefore Release by construction; no environment variable can flip it.
#[test]
fn built_artifact_carries_profile_and_output_is_profile_invariant() {
    if !objcopy_available() {
        return;
    }
    use phorj::profile::Profile;
    let prog = "examples/hello.phg";
    let rel = std::env::temp_dir().join(format!("phorj_rel_{}", std::process::id()));
    let dev = std::env::temp_dir().join(format!("phorj_dev_{}", std::process::id()));
    let _ = std::fs::remove_file(&rel);
    let _ = std::fs::remove_file(&dev);

    assert!(Command::new(BIN)
        .args(["build", prog, "-o", rel.to_str().unwrap()])
        .status()
        .expect("spawn build")
        .success());
    assert!(Command::new(BIN)
        .args(["build", prog, "--dev", "-o", dev.to_str().unwrap()])
        .status()
        .expect("spawn build --dev")
        .success());

    // The profile round-trips out of each artifact's embedded `.phorj` container.
    let rel_bytes = std::fs::read(&rel).expect("read release artifact");
    let dev_bytes = std::fs::read(&dev).expect("read dev artifact");
    let rel_sec = phorj::bundle::find_section(&rel_bytes).expect("release .phorj section");
    let dev_sec = phorj::bundle::find_section(&dev_bytes).expect("dev .phorj section");
    assert_eq!(
        phorj::bundle::container::decode_container_full(rel_sec)
            .unwrap()
            .1
            .profile,
        Profile::Release,
        "default build must be Release (secure by construction)"
    );
    assert_eq!(
        phorj::bundle::container::decode_container_full(dev_sec)
            .unwrap()
            .1
            .profile,
        Profile::Dev,
        "--dev build must be Dev"
    );

    // Keystone: a profile changes side-channels only — stdout is byte-identical across profiles.
    let rel_out = Command::new(&rel).output().expect("run release artifact");
    let dev_out = Command::new(&dev).output().expect("run dev artifact");
    let _ = std::fs::remove_file(&rel);
    let _ = std::fs::remove_file(&dev);
    assert_eq!(
        rel_out.stdout, dev_out.stdout,
        "profile must not change program output (M-DX keystone)"
    );
}

/// DEC-530: a BUILT binary runs its embedded program through its own entry path (`main.rs`'s
/// payload branch, not `phg run`), so it gets its own check that a fault keeps the stdout written
/// before it — output first, then the error on stderr, exit 1.
#[test]
fn built_binary_keeps_stdout_written_before_a_fault() {
    assert!(
        objcopy_available(),
        "objcopy is required here; this test must not pass by skipping"
    );
    let prog = "tests/fixtures/fault_after_print.phg";
    let out_bin = std::env::temp_dir().join(format!("phorj_built_fault_{}", std::process::id()));
    let _ = std::fs::remove_file(&out_bin);
    let build = Command::new(BIN)
        .args(["build", prog, "-o", out_bin.to_str().unwrap()])
        .output()
        .expect("spawn build");
    assert!(
        build.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let ran = Command::new(&out_bin).output().expect("run built binary");
    let _ = std::fs::remove_file(&out_bin);
    assert_eq!(String::from_utf8_lossy(&ran.stdout), "before\n");
    assert!(String::from_utf8_lossy(&ran.stderr).contains("division by zero"));
    assert_eq!(ran.status.code(), Some(1));
}
