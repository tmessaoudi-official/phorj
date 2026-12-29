//! Hermetic end-to-end tests for the package manager (DEC-316). No real network: a dependency is
//! published into a LOCAL git repo, then `pm::ops::install` fetches it via `git` into `vendor/`, and the
//! DEC-282 loader resolves the vendored import. Also covers the git-source path, lock reproducibility,
//! and integrity tamper detection — the parts the in-crate unit tests can't exercise without git.

use phorj::pm::manifest::SourceSpec;
use phorj::pm::{ops, LOCK_FILE, MANIFEST_FILE};
use std::path::{Path, PathBuf};
use std::process::Command;

fn workspace(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("phorj_pm_it_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn git(dir: &Path, args: &[&str]) {
    let mut cmd = Command::new("git");
    // Scrub every inherited `GIT_*` first, as `src/pm/git.rs::harden` does. Under a git hook the
    // test inherits the CALLER's repository: a pathspec `git commit` hands its hooks an ABSOLUTE
    // `GIT_INDEX_FILE`, so `git add -A` here wrote this scratch repo's `greet.phg` into the phorj
    // commit's index and the commit died with `invalid object … for 'greet.phg'` (2026-09-27).
    for (k, _) in std::env::vars_os() {
        if k.to_string_lossy().starts_with("GIT_") {
            cmd.env_remove(&k);
        }
    }
    let out = cmd
        .args(args)
        // Deterministic identity + no dependence on the host's global git config.
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .current_dir(dir)
        .output()
        .expect("run git");
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Publish a package into a fresh local git repo at tag `v1.0.0`; returns the repo dir (usable as a
/// git URL).
fn publish_git_package(ws: &Path, files: &[(&str, &str)]) -> PathBuf {
    let repo = ws.join("greet-repo");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q"]);
    for (rel, body) in files {
        let path = repo.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(&path, body).unwrap();
    }
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", "publish"]);
    git(&repo, &["tag", "v1.0.0"]);
    repo
}

fn git_available() -> bool {
    Command::new("git")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[test]
fn install_git_dependency_then_loader_resolves_it() {
    if !git_available() {
        eprintln!("SKIP tests/pm.rs: git not on PATH");
        return;
    }
    let ws = workspace("git");
    // A dependency package `Acme/Greet` (functions only — no public type, so file=type is satisfied).
    let repo = publish_git_package(
        &ws,
        &[(
            "greet.phg",
            "package Acme.Greet;\n\nfunction hello(): string {\n  return \"hi\";\n}\n",
        )],
    );

    // An app that requires it by git.
    let app = ws.join("app");
    std::fs::create_dir_all(&app).unwrap();
    std::fs::write(app.join("main.phg"), "package Main;\n\nimport Core.Output;\nimport Core.Runtime.Entry; import Core.Runtime.EntryKind;\nimport Acme.Greet;\n\n#[Entry(kind: EntryKind.Cli)]\nfunction main(): void {\n  Output.printLine(Greet.hello());\n}\n").unwrap();

    let source = SourceSpec::Git {
        url: repo.to_string_lossy().to_string(),
        git_ref: "v1.0.0".into(),
    };
    let report = ops::add(&app, "Acme/Greet", source).expect("install git dep");
    assert_eq!(report.installed.len(), 1);

    // vendored tree + lock present, with a resolved commit + a 64-hex integrity hash.
    assert!(
        app.join("vendor/Acme/Greet/greet.phg").exists(),
        ".git-stripped source vendored"
    );
    assert!(
        !app.join("vendor/Acme/Greet/.git").exists(),
        ".git stripped from vendored tree"
    );
    let lock_txt = std::fs::read_to_string(app.join(LOCK_FILE)).unwrap();
    assert!(lock_txt.contains("Acme/Greet"));
    assert!(lock_txt.contains("\"commit\""), "git dep records a commit");
    let manifest_txt = std::fs::read_to_string(app.join(MANIFEST_FILE)).unwrap();
    assert!(manifest_txt.contains("Acme/Greet") && manifest_txt.contains("v1.0.0"));

    // The DEC-282 loader resolves the vendored import (proves the vendored tree is loadable).
    let unit =
        phorj::loader::load(&app.join("main.phg")).expect("app loads with the vendored package");
    // Running it prints the dependency's output — a true end-to-end proof.
    let out = phorj::cli::treewalk_program(&unit).expect("run app");
    assert_eq!(out, "hi\n");

    // Offline verify passes; a re-install is idempotent (same lock).
    ops::verify_locked(&app).expect("fresh vendor verifies");
    let lock_before = std::fs::read_to_string(app.join(LOCK_FILE)).unwrap();
    ops::install(&app).expect("re-install");
    assert_eq!(
        std::fs::read_to_string(app.join(LOCK_FILE)).unwrap(),
        lock_before,
        "install is reproducible"
    );

    // Tampering a vendored file trips the integrity gate.
    std::fs::write(
        app.join("vendor/Acme/Greet/greet.phg"),
        "package Acme.Greet;\n// tampered\n",
    )
    .unwrap();
    assert!(ops::verify_locked(&app)
        .unwrap_err()
        .contains("integrity check failed"));

    let _ = std::fs::remove_dir_all(&ws);
}

const GREET_V1: &str = "package Acme.Greet;\n\nfunction hello(): string {\n  return \"hi\";\n}\n";
const GREET_V2: &str =
    "package Acme.Greet;\n\nfunction hello(): string {\n  return \"hello\";\n}\n";

/// Commit `body` as `greet.phg` in `repo` and point `tag` at the new commit (`-f` moves an existing tag).
fn publish_change(repo: &Path, body: &str, tag: &str) {
    std::fs::write(repo.join("greet.phg"), body).unwrap();
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "change"]);
    git(repo, &["tag", "-f", tag]);
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

/// Audit A4: `install` used to re-resolve every time and then verify against the lock it had just
/// written, so a moved tag silently replaced the vendored tree. Now it reproduces the lock, and only
/// `update` accepts the new tree.
#[test]
fn install_refuses_a_moved_tag_until_update() {
    if !git_available() {
        eprintln!("SKIP tests/pm.rs: git not on PATH");
        return;
    }
    let ws = workspace("moved_tag");
    let repo = publish_git_package(&ws, &[("greet.phg", GREET_V1)]);
    let app = ws.join("app");
    std::fs::create_dir_all(&app).unwrap();
    let source = SourceSpec::Git {
        url: repo.to_string_lossy().to_string(),
        git_ref: "v1.0.0".into(),
    };
    ops::add(&app, "Acme/Greet", source).expect("install git dep");
    let lock_before = read(&app.join(LOCK_FILE));

    publish_change(&repo, GREET_V2, "v1.0.0");
    let err = ops::install(&app).expect_err("a moved tag must not install silently");
    assert!(
        err.contains("no longer matches phorj.lock") && err.contains("phg update"),
        "{err}"
    );
    assert_eq!(
        read(&app.join(LOCK_FILE)),
        lock_before,
        "the lock is untouched"
    );
    assert_eq!(read(&app.join("vendor/Acme/Greet/greet.phg")), GREET_V1);

    // Through the CLI too: `phg install` refuses, `phg update` is the verb that accepts.
    let phg = |verb: &str| {
        Command::new(env!("CARGO_BIN_EXE_phg"))
            .arg(verb)
            .current_dir(&app)
            .output()
            .expect("run phg")
    };
    let refused = phg("install");
    assert!(
        !refused.status.success()
            && String::from_utf8_lossy(&refused.stderr).contains("phg update"),
        "phg install: {refused:?}"
    );
    let updated = phg("update");
    assert!(updated.status.success(), "phg update: {updated:?}");
    assert_ne!(read(&app.join(LOCK_FILE)), lock_before);
    assert_eq!(read(&app.join("vendor/Acme/Greet/greet.phg")), GREET_V2);
    ops::install(&app).expect("the updated lock installs");
    let _ = std::fs::remove_dir_all(&ws);
}

fn write_index(path: &Path, repo: &Path, versions: &[&str]) {
    let list: Vec<String> = versions
        .iter()
        .map(|v| format!("{{\"version\":\"{v}\",\"tag\":\"v{v}\"}}"))
        .collect();
    std::fs::write(
        path,
        format!(
            "{{\"packages\":{{\"Acme/Greet\":{{\"git\":{:?},\"versions\":[{}]}}}}}}",
            repo.to_string_lossy(),
            list.join(",")
        ),
    )
    .unwrap();
}

fn locked_version(app: &Path) -> String {
    let lock = phorj::pm::LockFile::parse(&read(&app.join(LOCK_FILE))).unwrap();
    lock.get("Acme/Greet").unwrap().version.clone()
}

/// The cargo rule for registry deps: `install` keeps the locked version while it is still published
/// and still satisfies the constraint; `update` takes the newest; a changed constraint re-resolves.
#[test]
fn install_keeps_the_locked_registry_version_and_update_moves_it() {
    if !git_available() {
        eprintln!("SKIP tests/pm.rs: git not on PATH");
        return;
    }
    let ws = workspace("registry_pin");
    let repo = publish_git_package(&ws, &[("greet.phg", GREET_V1)]);
    publish_change(&repo, GREET_V2, "v1.1.0");
    let index = ws.join("index.json");
    // The only test in this binary that resolves a registry dependency, so the variable is not shared.
    std::env::set_var("PHORJ_REGISTRY", &index);
    let app = ws.join("app");
    std::fs::create_dir_all(&app).unwrap();
    let caret = |r: &str| SourceSpec::Registry(phorj::pm::VersionReq::parse(r).unwrap());

    write_index(&index, &repo, &["1.0.0"]);
    ops::add(&app, "Acme/Greet", caret("^1.0")).expect("install 1.0.0");
    assert_eq!(locked_version(&app), "1.0.0");

    write_index(&index, &repo, &["1.0.0", "1.1.0"]);
    ops::install(&app).expect("install with a newer release published");
    assert_eq!(
        locked_version(&app),
        "1.0.0",
        "install keeps the locked version"
    );
    assert_eq!(read(&app.join("vendor/Acme/Greet/greet.phg")), GREET_V1);

    write_index(&index, &repo, &["1.1.0"]);
    let err = ops::install(&app).expect_err("a locked version gone from the index");
    assert!(
        err.contains("no longer lists that version") && err.contains("phg update"),
        "{err}"
    );

    ops::update(&app).expect("update re-resolves");
    assert_eq!(locked_version(&app), "1.1.0");
    assert_eq!(read(&app.join("vendor/Acme/Greet/greet.phg")), GREET_V2);

    // A constraint the locked version no longer satisfies re-resolves that dependency on install.
    write_index(&index, &repo, &["1.0.0", "1.1.0"]);
    ops::add(&app, "Acme/Greet", caret("~1.0.0")).expect("narrowed constraint");
    assert_eq!(locked_version(&app), "1.0.0");
    std::env::remove_var("PHORJ_REGISTRY");
    let _ = std::fs::remove_dir_all(&ws);
}

/// A fetched package names path dependencies inside its own tree only: a folder of the machine that
/// installs it is no part of what the lock pins.
#[test]
fn a_fetched_package_takes_no_folder_from_outside_itself() {
    if !git_available() {
        eprintln!("SKIP tests/pm.rs: git not on PATH");
        return;
    }
    let ws = workspace("outside");
    let outside = ws.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("Evil.phg"), "package Acme.Evil;\n").unwrap();
    let absolute = outside.to_string_lossy().to_string();
    for (i, (path, allowed)) in [
        (absolute.as_str(), false),
        ("../../../../../outside", false),
        ("inner/../..", false),
        ("no-such-folder", false),
        ("inner", true),
    ]
    .iter()
    .enumerate()
    {
        let case = ws.join(format!("case{i}"));
        let manifest = format!(
            "{{\"name\":\"Acme/Greet\",\"require\":{{\"Acme/Evil\":{{\"path\":\"{path}\"}}}}}}"
        );
        let repo = publish_git_package(
            &case,
            &[
                ("greet.phg", "package Acme.Greet;\n"),
                ("inner/Evil.phg", "package Acme.Evil;\n"),
                ("phorj.json", &manifest),
            ],
        );
        let app = case.join("app");
        std::fs::create_dir_all(&app).unwrap();
        let source = SourceSpec::Git {
            url: repo.to_string_lossy().to_string(),
            git_ref: "v1.0.0".into(),
        };
        match ops::add(&app, "Acme/Greet", source) {
            Ok(_) => assert!(
                *allowed && app.join("vendor/Acme/Evil/Evil.phg").exists(),
                "{path}"
            ),
            Err(e) => {
                assert!(!allowed, "{path}: {e}");
                assert!(
                    e.contains("not a folder inside that package"),
                    "{path}: {e}"
                );
                assert!(!app.join("vendor/Acme").exists(), "{path}: vendored");
            }
        }
    }
    // The developer's own tree may name any folder.
    let app = ws.join("own");
    std::fs::create_dir_all(&app).unwrap();
    ops::add(&app, "Acme/Evil", SourceSpec::Path(absolute)).expect("own path dependency");
}

/// The folder a fetched package names may hold a package of its own: it is held to the same root.
#[test]
fn a_folder_inside_a_fetched_package_cannot_name_one_outside_it() {
    if !git_available() {
        eprintln!("SKIP tests/pm.rs: git not on PATH");
        return;
    }
    let ws = workspace("outside_twice");
    let outside = ws.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("Deep.phg"), "package Acme.Deep;\n").unwrap();
    let deep = format!(
        "{{\"name\":\"Acme/Evil\",\"require\":{{\"Acme/Deep\":{{\"path\":\"{}\"}}}}}}",
        outside.to_string_lossy()
    );
    let repo = publish_git_package(
        &ws,
        &[
            ("greet.phg", "package Acme.Greet;\n"),
            ("inner/Evil.phg", "package Acme.Evil;\n"),
            ("inner/phorj.json", &deep),
            (
                "phorj.json",
                "{\"name\":\"Acme/Greet\",\"require\":{\"Acme/Evil\":{\"path\":\"inner\"}}}",
            ),
        ],
    );
    let app = ws.join("app");
    std::fs::create_dir_all(&app).unwrap();
    let source = SourceSpec::Git {
        url: repo.to_string_lossy().to_string(),
        git_ref: "v1.0.0".into(),
    };
    let e = ops::add(&app, "Acme/Greet", source).expect_err("refused");
    assert!(e.contains("not a folder inside that package"), "{e}");
}

/// Nor does it name a repository of the machine it is installed on, however the path is written.
#[test]
fn a_fetched_package_takes_no_repository_of_this_machine() {
    if !git_available() {
        eprintln!("SKIP tests/pm.rs: git not on PATH");
        return;
    }
    let ws = workspace("local_repo");
    let private = publish_git_package(&ws.join("private"), &[("S.phg", "package Acme.Evil;\n")]);
    let private = private.to_string_lossy().to_string();
    for (i, url) in [
        private.clone(),
        format!("file://{private}"),
        format!("FILE://{private}"),
        "../../../../private".to_string(),
    ]
    .iter()
    .enumerate()
    {
        let case = ws.join(format!("case{i}"));
        let manifest = format!(
            "{{\"name\":\"Acme/Greet\",\"require\":{{\"Acme/Evil\":{{\"git\":\"{url}\",\"ref\":\"v1.0.0\"}}}}}}"
        );
        let repo = publish_git_package(
            &case,
            &[
                ("greet.phg", "package Acme.Greet;\n"),
                ("phorj.json", &manifest),
            ],
        );
        let app = case.join("app");
        std::fs::create_dir_all(&app).unwrap();
        let source = SourceSpec::Git {
            url: repo.to_string_lossy().to_string(),
            git_ref: "v1.0.0".into(),
        };
        let e = ops::add(&app, "Acme/Greet", source).expect_err(url);
        assert!(e.contains("a repository on this machine"), "{url}: {e}");
        assert!(!app.join("vendor/Acme").exists(), "{url}: vendored");
    }
}

/// Git reads `xx:y` as a folder when its start folder holds one of that name, so a remote address in a
/// fetched package is cloned from elsewhere.
#[test]
fn a_remote_address_is_never_read_from_the_project_folder() {
    if !git_available() {
        eprintln!("SKIP tests/pm.rs: git not on PATH");
        return;
    }
    let ws = workspace("shadowed_remote");
    let repo = publish_git_package(
        &ws,
        &[
            ("greet.phg", "package Acme.Greet;\n"),
            (
                "phorj.json",
                "{\"name\":\"Acme/Greet\",\"require\":{\"Acme/Evil\":{\"git\":\"nohost.invalid:y\",\"ref\":\"v1.0.0\"}}}",
            ),
        ],
    );
    let app = ws.join("app");
    std::fs::create_dir_all(&app).unwrap();
    let private = publish_git_package(&ws.join("p"), &[("S.phg", "package Acme.Evil;\n")]);
    std::fs::rename(private, app.join("nohost.invalid:y")).unwrap();
    let manifest = format!(
        "{{\"name\":\"Acme/App\",\"require\":{{\"Acme/Greet\":{{\"git\":\"{}\",\"ref\":\"v1.0.0\"}}}}}}",
        repo.display()
    );
    std::fs::write(app.join("phorj.json"), manifest).unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_phg"))
        .arg("install")
        .current_dir(&app)
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "{err}");
    assert!(err.contains("git clone failed"), "{err}");
    assert!(!app.join("vendor/Acme/Evil").exists());
}

/// A relative `PHORJ_GIT` or `PATH` entry is taken from the folder `phg` runs in, not git's own.
#[cfg(unix)]
#[test]
fn a_relative_git_program_is_found_for_a_remote_address() {
    use std::os::unix::fs::PermissionsExt;
    let app = workspace("relative_git").join("app");
    std::fs::create_dir_all(app.join("tools")).unwrap();
    let git = app.join("tools/git");
    std::fs::write(&git, "#!/bin/sh\necho 'own git ran' >&2\nexit 1\n").unwrap();
    std::fs::set_permissions(&git, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(
        app.join("phorj.json"),
        "{\"name\":\"Acme/App\",\"require\":{\"Acme/Far\":{\"git\":\"https://nohost.invalid/x\",\"ref\":\"v1\"}}}",
    )
    .unwrap();
    let path = format!("tools:{}", std::env::var("PATH").unwrap());
    for (name, value) in [
        ("PHORJ_GIT", "./tools/git"),
        ("PHORJ_GIT", "tools/git"),
        ("PATH", &path),
    ] {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_phg"))
            .arg("install")
            .env(name, value)
            .current_dir(&app)
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("own git ran"), "{name}={value}: {err}");
    }
    let _ = std::fs::remove_dir_all(app.parent().unwrap());
}

/// A package may hold a folder called `vendor` below its root; only the one at its root is left out.
#[test]
fn a_package_with_a_vendor_folder_of_its_own_installs() {
    if !git_available() {
        eprintln!("SKIP tests/pm.rs: git not on PATH");
        return;
    }
    let ws = workspace("vendor");
    let hello = "package Acme.Greet;\nfunction hello(): string { return \"hi\"; }\n";
    let files = [
        ("greet.phg", hello),
        ("vendor/Other/x.phg", "package Other;\n"),
        ("assets/vendor/a.txt", "kept"),
    ];
    let repo = publish_git_package(&ws, &files);
    let url = repo.to_string_lossy().to_string();
    let git_ref = "v1.0.0".to_string();
    let path = url.clone();
    for (name, source) in [
        ("git", SourceSpec::Git { url, git_ref }),
        ("path", SourceSpec::Path(path)),
    ] {
        let app = ws.join(name);
        std::fs::create_dir_all(&app).unwrap();
        ops::add(&app, "Acme/Greet", source).expect(name);
        let at = app.join("vendor/Acme/Greet");
        assert_eq!(read(&at.join("assets/vendor/a.txt")), "kept", "{name}");
        assert!(!at.join("vendor").exists(), "{name}");
        ops::verify_locked(&app).expect(name);
        ops::install(&app).expect(name);
    }
    let _ = std::fs::remove_dir_all(&ws);
}

/// A server that takes the connection and never answers does not hold `phg install` for good.
#[test]
fn a_silent_git_server_is_given_up() {
    if !git_available() {
        eprintln!("SKIP tests/pm.rs: git not on PATH");
        return;
    }
    let app = workspace("silent").join("app");
    std::fs::create_dir_all(&app).unwrap();
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    let install = |limit: &str, scheme: &str| {
        let manifest = format!(
            "{{\"name\":\"Acme/App\",\"require\":{{\"Acme/Far\":{{\"git\":\"{scheme}://127.0.0.1:{port}/x\",\"ref\":\"v1\"}}}}}}"
        );
        std::fs::write(app.join("phorj.json"), manifest).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_phg"))
            .arg("install")
            .env("PHORJ_GIT_TIMEOUT", limit)
            .current_dir(&app)
            .output()
            .unwrap();
        assert!(!out.status.success());
        String::from_utf8_lossy(&out.stderr).into_owned()
    };
    for scheme in ["git", "http", "https"] {
        let start = std::time::Instant::now();
        let err = install("1", scheme);
        assert!(err.contains("git clone was stopped"), "{scheme}: {err}");
        assert!(err.contains("PHORJ_GIT_TIMEOUT"), "{scheme}: {err}");
        assert!(start.elapsed().as_secs() < 20, "{scheme}");
    }
    for wrong in ["0", "soon", "-1", "", "18446744073709551615"] {
        let err = install(wrong, "git");
        assert!(err.contains("takes a whole number"), "{wrong}: {err}");
    }
    assert!(!app.join("vendor").exists());
    let _ = std::fs::remove_dir_all(app.parent().unwrap());
}

/// A `git` that closes its output and stays is stopped too, and it sees no `GIT_*` variable but the one
/// that keeps it from asking.
#[cfg(unix)]
#[test]
fn a_git_program_that_only_closes_its_output_is_given_up() {
    use std::os::unix::fs::PermissionsExt;
    let app = workspace("closes").join("app");
    std::fs::create_dir_all(&app).unwrap();
    let git = app.join("git.sh");
    let script = "#!/bin/sh\nenv > \"$SEEN\"\nexec sleep 60 >&- 2>&-\n";
    std::fs::write(&git, script).unwrap();
    std::fs::set_permissions(&git, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(
        app.join("phorj.json"),
        r#"{"name":"Acme/App","require":{"Acme/Far":{"git":"https://127.0.0.1/x","ref":"v1"}}}"#,
    )
    .unwrap();
    let start = std::time::Instant::now();
    let out = Command::new(env!("CARGO_BIN_EXE_phg"))
        .arg("install")
        .env("PHORJ_GIT", &git)
        .env("PHORJ_GIT_TIMEOUT", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_SSH_COMMAND", "false")
        .env("SEEN", app.join("seen"))
        .current_dir(&app)
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("git clone was stopped"), "{err}");
    assert!(start.elapsed().as_secs() < 30);
    let seen = read(&app.join("seen"));
    assert!(seen.contains("GIT_TERMINAL_PROMPT=0"), "{seen}");
    assert!(!seen.contains("GIT_SSH_COMMAND"), "{seen}");
    let _ = std::fs::remove_dir_all(app.parent().unwrap());
}
