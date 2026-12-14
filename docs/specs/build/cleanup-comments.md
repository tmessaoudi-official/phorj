# Build spec: comment lines that name an archived plan (plan row 4)

Kind: code comments only, no behaviour. Needs no ruling. Size: small (17 lines, 14 files). Runs under the full gate
because three of the files are Rust sources and two are the git hooks.

## Claim today

Fifty plan files moved from `docs/plans/` to `docs/archive/plans/` on 2026-12-14. The markdown citations were
re-pointed in that change. Seventeen comment lines in fourteen non-markdown files still name the old path.
[Verified: `git grep` below printed 17 lines on 2026-12-14, after the move.]

```
git grep -nE 'docs/plans/(2026-11-19-dockerize|2026-12-09-http-throughput-bench|2026-12-10-disk-and-docs-cleanup|2026-11-18-init-chain|product-driven-gap-programme)\.plan\.md' -- ':!*.md'
```

| Plan named | Lines | Files |
|---|---|---|
| `2026-11-19-dockerize.plan.md` | 10 | `.claude/cloud-setup.sh`, `.github/actions/phorj-image/action.yml`, `.github/workflows/ci.yml` (2), `compose.yaml`, `docker/Dockerfile`, `scripts/dk`, `scripts/git-hooks/pre-commit`, `scripts/git-hooks/pre-push`, `scripts/test-docker.sh` |
| `2026-12-09-http-throughput-bench.plan.md` | 2 | `.github/workflows/ci.yml`, `scripts/http-bench.sh` |
| `2026-12-10-disk-and-docs-cleanup.plan.md` | 2 | `scripts/git-hooks/pre-push`, `scripts/target-cap.sh` |
| `2026-11-18-init-chain.plan.md` | 2 | `src/transpile/init_chain.rs`, `tests/differential.rs` |
| `product-driven-gap-programme.plan.md` | 1 | `tests/serve.rs` |

## Expected

The same command prints nothing. Every one of the seventeen lines reads `docs/archive/plans/<same file name>`. No
other byte changes.

## Fix

One substitution over the files the command lists:

```
git grep -lE 'docs/plans/(2026-11-19-dockerize|2026-12-09-http-throughput-bench|2026-12-10-disk-and-docs-cleanup|2026-11-18-init-chain|product-driven-gap-programme)\.plan\.md' -- ':!*.md' \
  | xargs sed -i -E 's#docs/plans/((2026-11-19-dockerize|2026-12-09-http-throughput-bench|2026-12-10-disk-and-docs-cleanup|2026-11-18-init-chain|product-driven-gap-programme)\.plan\.md)#docs/archive/plans/\1#g'
```

Rejected alternative: deleting the citations. Each one says why the code is shaped as it is (the Docker rule, a
declared exception, the disk cap); the archived plan is still the place that reason is written.

## Test first

The check is the `git grep` above: 17 lines before, none after. Then:

1. `git diff --stat` shows 14 files, 17 insertions, 17 deletions.
2. `bash -n` on each changed shell file; `scripts/dk python3 -c 'import yaml,sys; [yaml.safe_load(open(f)) for f in sys.argv[1:]]' .github/workflows/ci.yml .github/actions/phorj-image/action.yml compose.yaml`.
3. The full gate (CLAUDE.md, "Full correctness gate"), because `.rs` files are staged.

No sabotage check: there is no behaviour to break.

## Facts the builder needs

- The repository has no `rustfmt.toml`; rustfmt does not re-wrap comments, so the three Rust lines grow by 8
  characters and `cargo fmt --check` stays clean. [Verified: no config file in the repository root, 2026-12-14;
  `tests/differential.rs` already carries comment lines over 110 characters.]
- No cache key or test reads these comments, with one exception: CI's cargo cache key hashes `docker/Dockerfile`
  (`.github/actions/phorj-image/action.yml`, the `key:` line), so the first CI run after this change builds cold
  once. [Verified: `hashFiles('Cargo.lock', 'rust-toolchain.toml', 'docker/Dockerfile')`.]
- Docker's layer cache ignores comment lines, so the local image is not rebuilt. [Inferred: BuildKit keys a layer on
  the instruction, not on comments; not measured here.]
- A cloud session reads `.claude/cloud-setup.sh` at start; the line changed is a comment.

## Surfaces

None beyond the fourteen files. No doc, example, LSP or editor change.

## Done when

The `git grep` prints nothing, the full gate is green, and row 4 of
`docs/plans/2026-12-14-plan-unification.plan.md` is marked done in the same commit.
