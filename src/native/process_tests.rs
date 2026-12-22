use super::*;

#[test]
fn process_env_natives_are_impure_and_registered() {
    for (module, name) in [
        ("Core.Process", "arguments"),
        ("Core.Environment", "get"),
        ("Core.Environment", "all"),
    ] {
        let i = index_of(module, name).unwrap_or_else(|| panic!("{module}.{name} registered"));
        assert!(
            !registry()[i].pure,
            "{module}.{name} must be marked impure (pure == false)"
        );
        assert_eq!(
            index_of_by_leaf(module.rsplit('.').next().unwrap(), name),
            Some(i)
        );
    }
}

#[test]
fn every_other_native_is_pure() {
    // The quarantine seam relies on exactly the impure natives being marked impure. Whole-module
    // impure: the ambient-environment natives (`Core.Process`/`Core.Environment`). `Core.Random` is PURE
    // (2026-06-27): the transpiler hand-rolls the same xorshift64, so a seeded sequence is
    // byte-identical and Random rejoins the oracle. `Core.Cryptography` is the one **mixed** module —
    // `hashPassword` is impure (random salt → quarantined) but `verifyPassword` is pure
    // (deterministic for a fixed `(password, hash)` → gateable). `Core.Time` is impure (M-TIME): an
    // unfrozen `nowMillis()` reads the wall clock; a program freezes the clock to become gateable.
    // `Core.Runtime` is whole-module impure (M-DOGFOOD W1): the monotonic clock + resident-memory
    // counters read the live process, so a benchmark program is quarantined (never gateable — its
    // numbers vary per run by design). `Core.File` is MIXED (2026-07-01): the filesystem-mutation ops
    // (`append`/`delete`/`rename`/`copy`) are impure (non-idempotent disk side effects), while
    // `read`/`exists`/`write`/`size` stay pure — so any importer is quarantined, tested in
    // `tests/filesystem.rs`.
    // `Core.Log` is whole-module impure (DEC-220): every `Log.debug/info/warn/error` writes a
    // `[LEVEL]` line to the ambient process stderr, so an importing program is quarantined (its logs
    // are out-of-band from the compared stdout).
    // `Core.Native.Database` is whole-module impure (DEC-208): the internal natives behind the `Core.Database` prelude
    // open/read/write a real SQLite database, so any importing program is quarantined (live DB I/O
    // can't be byte-identical across rusqlite and PHP PDO). Only compiled under `--features database`.
    let impure_modules = [
        "Core.Process",
        // The raw call under `Process.runWith` (DEC-758).
        "Core.Native.Process",
        "Core.Environment",
        "Core.Time",
        "Core.Runtime",
        "Core.Log",
        // `Core.Native.Log` is the Log-v2 emit kernel under the `Core.Log` prelude (DEC-317):
        // stderr/file side effects, same quarantine as its parent module.
        "Core.Native.Log",
        "Core.Native.Database",
        // `Core.Native.Mail` is whole-module impure (DEC-223): network/filesystem mail delivery — any
        // importing program is quarantined. Only compiled under `--features mail`.
        "Core.Native.Mail",
        // `Core.Native.HttpClient` is whole-module impure (W3-2): live network I/O. Default `http-client` feature.
        "Core.Native.HttpClient",
        // `Core.Native.FileSystem` is whole-module impure (W3): ambient filesystem state.
        "Core.Native.FileSystem",
        // `Core.Native.Session` is whole-module impure (W3): process-wide session store + OS entropy.
        "Core.Native.Session",
        // `Core.Native.Input` is whole-module impure (DEC-281): the process's stdin.
        "Core.Native.Input",
        // `Core.Native.Time` is whole-module impure (R2a, DEC-721): `TZ`/`TZDIR` and the zone file.
        "Core.Native.Time",
    ];
    let mixed_impure_file = ["append", "delete", "rename", "copy"];
    // `Core.Random` is MIXED (W3-4): the seeded PRNG stays pure (byte-identical xorshift), but the
    // CSPRNG `secure*` natives read OS entropy → impure, oracle-quarantined.
    let mixed_impure_random = ["secureBytes", "secureInt"];
    // `Core.Native.Http` is MIXED (DEC-331 S3.3a): the header/parse natives are pure, but
    // `registerServe` mutates registration state (a thread-local handler slot + a process-global
    // config), so it cannot be const-folded or treated as replayable. The module deliberately does
    // NOT become whole-module impure: it has no `twin()` entry in `uses_impure_native`, but making
    // the whole module impure would still be a lie about `headerFault` and friends, which every
    // `import Core.Http` program reaches through the prelude.
    let mixed_impure_http = ["registerServe"];
    for n in registry() {
        let impure = impure_modules.contains(&n.module)
            || (n.module == "Core.Cryptography" && n.name == "hashPassword")
            || (n.module == "Core.File" && mixed_impure_file.contains(&n.name))
            || (n.module == "Core.Native.Http" && mixed_impure_http.contains(&n.name))
            || (n.module == "Core.Random" && mixed_impure_random.contains(&n.name));
        assert_eq!(
            n.pure, !impure,
            "{}.{} purity flag disagrees with its module",
            n.module, n.name
        );
    }
}

#[test]
fn process_args_reads_the_process_global() {
    set_process_args(vec!["alpha".into(), "beta".into()]);
    let mut out = String::new();
    match process_args(&[], &mut out) {
        Ok(Value::List(items)) => {
            let got: Vec<String> = items
                .iter()
                .map(|v| match v {
                    Value::Str(s) => s.as_str().to_string(),
                    other => panic!("non-string arg {other:?}"),
                })
                .collect();
            assert_eq!(got, vec!["alpha".to_string(), "beta".to_string()]);
        }
        other => panic!("process_args returned {other:?}"),
    }
    set_process_args(Vec::new()); // reset so other tests aren't affected
}

#[test]
fn env_get_unset_is_null() {
    // The crate forbids `unsafe`, so setting an env var (now `unsafe` in edition 2024) lives in the
    // integration test `tests/process.rs`. Here we only assert the deterministic unset → null case.
    let mut out = String::new();
    assert!(matches!(
        env_get(
            &[Value::Str("PHORJ_TEST_ENV_DEFINITELY_UNSET_XYZ".into())],
            &mut out
        ),
        Ok(Value::Null)
    ));
}

#[test]
fn env_all_is_sorted_by_key() {
    let mut out = String::new();
    match env_all(&[], &mut out) {
        Ok(Value::Map(pairs)) => {
            let keys: Vec<&HKey> = pairs.iter().map(|(k, _)| k).collect();
            let mut sorted = keys.clone();
            sorted.sort_by(|a, b| match (a, b) {
                (HKey::Str(x), HKey::Str(y)) => x.cmp(y),
                _ => std::cmp::Ordering::Equal,
            });
            assert_eq!(keys, sorted, "Environment.all() keys must be sorted");
        }
        other => panic!("env_all returned {other:?}"),
    }
}
