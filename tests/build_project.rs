//! DEC-746 (1a): `phg build` packs the whole project. The build loads the entry as `phg run` does and
//! packs every file the program is made of; the binary loads them from itself, so it runs with its
//! project folder gone, ignores files beside it, and carries none of the build machine's paths.
//!
//! These tests need `llvm-objcopy` (the host build embeds with it). They ASSERT it rather than skip,
//! as `tests/build_role.rs` does.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_phg");

/// A scratch directory removed on drop.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Scratch {
    fn new(tag: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("phorj-build-project-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch dir");
        Scratch(dir.canonicalize().expect("canonical scratch"))
    }
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("mkdir");
    for e in std::fs::read_dir(from).expect("read_dir") {
        let e = e.expect("entry");
        let target = to.join(e.file_name());
        if e.file_type().expect("file type").is_dir() {
            copy_tree(&e.path(), &target);
        } else {
            std::fs::copy(e.path(), &target).expect("copy");
        }
    }
}

/// Every example project: a folder whose program starts at `src/main.phg` and reaches other files.
fn example_projects() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for root in ["examples/project", "examples"] {
        for e in std::fs::read_dir(root).expect("examples") {
            let p = e.expect("entry").path();
            if p.join("src/main.phg").is_file() {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

fn build(entry: &Path, out: &Path) -> Output {
    Command::new(BIN)
        .arg("build")
        .arg(entry)
        .arg("-o")
        .arg(out)
        .output()
        .expect("spawn phg build")
}

fn run_in(binary: &Path, cwd: &Path) -> Output {
    Command::new(binary)
        .current_dir(cwd)
        .output()
        .expect("spawn the built binary")
}

fn shown(o: &Output) -> String {
    format!(
        "status {:?}\nstdout:\n{}\nstderr:\n{}",
        o.status.code(),
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

/// Build each example project, delete the project, run the binary from an empty folder: it prints
/// what `phg run` printed and exits with the same status, and its bytes name no build-machine path.
#[test]
fn every_example_project_runs_from_its_binary_with_the_folder_gone() {
    let projects = example_projects();
    assert!(
        projects.len() >= 10,
        "found only {} example projects",
        projects.len()
    );
    for project in projects {
        let name = project.file_name().unwrap().to_string_lossy().to_string();
        let s = Scratch::new(&name);
        let copy = s.0.join("project-folder-marker");
        copy_tree(&project, &copy);
        let entry = copy.join("src/main.phg");
        let expected = Command::new(BIN)
            .arg("run")
            .arg(&entry)
            .output()
            .expect("phg run");
        let binary = s.0.join("bin");
        let built = build(&entry, &binary);
        assert!(
            built.status.success(),
            "{name}: build failed\n{}",
            shown(&built)
        );
        std::fs::remove_dir_all(&copy).expect("delete the project");
        let empty = s.0.join("empty");
        std::fs::create_dir_all(&empty).expect("empty dir");
        let got = run_in(&binary, &empty);
        assert_eq!(
            (got.status.code(), &got.stdout),
            (expected.status.code(), &expected.stdout),
            "{name}: the binary differs from `phg run`\nbinary: {}\nphg run: {}",
            shown(&got),
            shown(&expected)
        );
        let bytes = std::fs::read(&binary).expect("read the binary");
        let marker = b"project-folder-marker";
        assert!(
            !bytes.windows(marker.len()).any(|w| w == marker),
            "{name}: the binary carries the build machine's project path"
        );
    }
}

/// The binary reads its program from itself, never from the folder it runs in: a folder holding
/// the replay root with different code changes nothing. A package the program never imports is
/// not packed.
#[test]
fn a_built_binary_ignores_a_project_beside_it() {
    let s = Scratch::new("poison");
    let project = s.0.join("p");
    std::fs::create_dir_all(project.join("src/Greet")).expect("mkdir");
    std::fs::write(
        project.join("src/main.phg"),
        "package Main;\nimport Core.Output;\nimport Greet;\nimport Core.Runtime.Entry;\n\
         import Core.Runtime.EntryKind;\n\n#[Entry(kind: EntryKind.Cli)]\nfunction main(): void {\n\
         \x20   Output.printLine(Greet.word());\n}\n",
    )
    .expect("write main");
    let lib = "package Greet;\n\nfunction word(): string {\n    return \"packed\";\n}\n";
    std::fs::write(project.join("src/Greet/hello.phg"), lib).expect("write lib");
    // A package nothing imports: the loader indexes it, the binary must not carry it.
    std::fs::create_dir_all(project.join("src/Other")).expect("mkdir");
    std::fs::write(
        project.join("src/Other/unrelated-marker.phg"),
        "package Other;\n\nfunction one(): int {\n    return 1;\n}\n",
    )
    .expect("write the unrelated package");
    let binary = s.0.join("bin");
    let built = build(&project.join("src/main.phg"), &binary);
    assert!(built.status.success(), "{}", shown(&built));
    let bytes = std::fs::read(&binary).expect("read the binary");
    let marker = b"unrelated-marker";
    assert!(
        !bytes.windows(marker.len()).any(|w| w == marker),
        "the binary carries a file the program does not use"
    );
    // The same tree under every name a replay could look at, saying something else.
    let cwd = s.0.join("cwd");
    for root in ["app", "."] {
        let dir = cwd.join(root).join("src/Greet");
        std::fs::create_dir_all(&dir).expect("mkdir");
        std::fs::write(dir.join("hello.phg"), lib.replace("packed", "POISON")).expect("poison");
    }
    let got = run_in(&binary, &cwd);
    assert_eq!(
        String::from_utf8_lossy(&got.stdout),
        "packed\n",
        "{}",
        shown(&got)
    );
}

/// A program that reaches a file outside its folder through a symbolic link is refused: packing it
/// would carry the build machine's directories into the binary.
#[cfg(unix)]
#[test]
fn a_file_reached_through_a_link_out_of_the_folder_is_refused() {
    let s = Scratch::new("link");
    let outside = s.0.join("outside/vendor/Greet");
    std::fs::create_dir_all(&outside).expect("mkdir");
    std::fs::write(
        outside.join("hello.phg"),
        "package Greet;\n\nfunction word(): string {\n    return \"x\";\n}\n",
    )
    .expect("write lib");
    let project = s.0.join("p");
    std::fs::create_dir_all(project.join("src")).expect("mkdir");
    std::os::unix::fs::symlink(s.0.join("outside/vendor"), project.join("vendor"))
        .expect("symlink");
    std::fs::write(
        project.join("src/main.phg"),
        "package Main;\nimport Core.Output;\nimport Greet;\nimport Core.Runtime.Entry;\n\
         import Core.Runtime.EntryKind;\n\n#[Entry(kind: EntryKind.Cli)]\nfunction main(): void {\n\
         \x20   Output.printLine(Greet.word());\n}\n",
    )
    .expect("write main");
    let ran = Command::new(BIN)
        .arg("run")
        .arg(project.join("src/main.phg"))
        .output()
        .expect("phg run");
    assert!(
        ran.status.success(),
        "the program itself runs: {}",
        shown(&ran)
    );
    let binary = s.0.join("bin");
    let built = build(&project.join("src/main.phg"), &binary);
    assert_eq!(built.status.code(), Some(1), "{}", shown(&built));
    assert!(
        String::from_utf8_lossy(&built.stderr).contains("outside the application folder"),
        "{}",
        shown(&built)
    );
    assert!(!binary.exists(), "a refused build writes no binary");
}

/// An artifact built before DEC-746 (1a) carries a single source (container payload kind 0). No build
/// writes kind 0 any more, so this test embeds one the way `embed_section` does and checks the
/// runtime still runs it as that one file.
#[test]
fn a_single_source_artifact_still_runs() {
    let scratch = Scratch::new("kind0");
    let source = b"package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\n\
#[Entry(kind: EntryKind.Cli)]\nfunction main(): void { Output.printLine(\"kind zero\"); }\n";
    let payload = scratch.0.join("payload.bin");
    std::fs::write(&payload, phorj::bundle::container::encode_container(source)).unwrap();
    let binary = scratch.0.join("old-artifact");
    let objcopy = std::env::var("PHORJ_OBJCOPY").unwrap_or_else(|_| "llvm-objcopy".into());
    let status = Command::new(&objcopy)
        .arg("--add-section")
        .arg(format!(".phorj={}", payload.display()))
        .args(["--set-section-flags", ".phorj=noload,readonly"])
        .arg(BIN)
        .arg(&binary)
        .status()
        .expect("run llvm-objcopy");
    assert!(status.success(), "{objcopy} failed");
    let ran = run_in(&binary, &scratch.0);
    assert_eq!(
        (
            ran.status.code(),
            String::from_utf8_lossy(&ran.stdout).into_owned()
        ),
        (Some(0), "kind zero\n".to_string()),
        "{}",
        shown(&ran)
    );
}
