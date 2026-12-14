---
paths:
  - "scripts/toolchain.env"
  - "scripts/validate-infra.sh"
  - "scripts/test-validate-infra.sh"
  - "tests/**"
  - "src/transpile/**"
  - "src/lift/**"
  - "src/native/**"
  - ".github/workflows/**"
---

# PHP oracle resolution — the toolchain image, the host-runner fallback, the no-pin check

Moved out of `CLAUDE.md` § "Toolchain & quality gate" on 2026-11-14 (`/rules-split`, plan
`docs/archive/plans/2026-11-14-ground-prep.plan.md`). The text below is unchanged except one figure: the test-side fallback
was "present in 9 test files" and is in 12 (`grep -l PHORJ_PHP tests/*.rs`, 2026-11-14); the resolution paragraphs
were rewritten on 2026-11-19 when the toolchain moved into Docker. `CLAUDE.md` keeps the gate
command, the transpile floor, the "never gate against the bare `php`" rule and a one-line index entry. A new lesson
about the oracle belongs HERE, not in `CLAUDE.md`.

**Since 2026-11-19 there is ONE resolution path, the toolchain image** (`docker/Dockerfile`, plan
`docs/archive/plans/2026-11-19-dockerize.plan.md`): the local hooks and gates (through `scripts/dk`) and the CI jobs all run
in the image built `FROM php:8.6-cli-trixie` since 2026-12-03 (DEC-592; `docker/Dockerfile` `PHP_MINOR`), and on 8.5
for `gate-php85` and `scripts/dk --php 8.5` (the same Dockerfile with `PHP_MINOR=8.5`, the `FLOOR_PHP_MINOR` the
generated PHP must still run on until the first stable release), which
sets `PHORJ_PHP=/usr/local/bin/php`. The tag floats the patch, like the old glob. bcmath (and the PDO drivers) are
shared extensions there, so `/usr/local/bin/php` is a wrapper that names them on the command line when `-n` is given
(`php -n` loads no ini); everything else passes through to `php.real`. One PHP build means one PCRE2 (10.44 in both
images, measured 2026-11-19): the old split between PHP 8.5's bundled 10.44 locally and ubuntu-24.04's system 10.42 on
CI (DEC-522: `{,n}`) is gone, and a `preg_*` pin now holds wherever the gate holds. The non-gating `oracle-nightly`
(8.7-dev, no official image) is the one job still on `setup-php`.

**`dom` is the oracle's second extension (2026-12-13, G8):** the HTML parse surface (DEC-469) transpiles to
`Dom\HTMLDocument`. The official images compile dom in [Inferred: PHP's configure enables it by default and the
images do not disable it; CI's run of the test below confirms it]; sury's packages ship it shared in `php<minor>-xml`,
and setup-php loads it from an ini, so `php -n` drops it there. The three `php -n` harnesses (`tests/differential.rs`,
`tests/conformance.rs`, `tests/lift_roundtrip.rs`) probe bcmath and dom and name each one not compiled in;
`.claude/cloud-setup.sh` installs `php<minor>-xml` for the oracle and the floor. The guard is
`the_hermetic_oracle_carries_bcmath_and_dom`. `scripts/toolchain.env` still checks bcmath only, so a host php without
dom resolves and then fails that test loudly. Whether the emitted PHP guards `dom` is PENDING (DEC-752).

`scripts/toolchain.env` stays as the HOST-runner resolver (claude.ai cloud sessions, `git config phorj.runner host`):
it capability-checks an inherited `PHORJ_PHP` (bcmath, probed with a DRAINING pipe: `grep -q` closes the pipe early,
php dies with SIGPIPE, and under `pipefail` a valid oracle is rejected ~13% of the time — measured, DEC-456), then
globs `php-<minor>.*` and `php<minor>`, the minor READ from `docker/Dockerfile` (`ARG PHP_MINOR`; no Dockerfile, no
oracle). `scripts/validate-infra.sh` checks that every minor compose, `scripts/dk`, a workflow and the image action
name is the Dockerfile's oracle or floor. It also exports the forward PHP `PHORJ_FORWARD_PHPS` (kept when inherited, as from the
image's `ENV`; else `php<FORWARD_PHP_MINOR>` from `docker/Dockerfile` when installed), so dk and the host-runner
pre-push see the same build (cloud proof run 2026-11-23, F3). Its phpbrew glob (`/stack/tools/phpbrew/php/`) is obsolete on this machine now that
the hooks run in the image; it is kept until the developer agrees to remove it. No script may pin a patch version —
`scripts/validate-infra.sh` enforces that over every tracked shell script and workflow (a variable-built path is a
resolver, not a pin, and is deliberately not flagged), and `scripts/test-validate-infra.sh` (run by pre-push) keeps
the check itself from going dark.

**A PHP-side expectation must hold on every gating PHP, not only the floor.** The transpiled PHP is version-stable
when it passes its arguments explicitly (`trimAscii` emits `trim($s, " \t\n\r\0\x0B\x0C")`), but `tests/lift_roundtrip.rs`
runs the ORIGINAL PHP source on whichever PHP the job installs, so a PHP default that changes between 8.5 and 8.6 reds
one of `gate` and `gate-php85` alone. First case: 8.6 added `\f` to `trim()`'s default set (DEC-588, ruled 2026-11-23: `trimAscii`
follows 8.6, and the round-trip fixture that leans on `\f` asserts the 8.5 split instead of skipping it). Compare
`scripts/dk php …` against `scripts/dk --php 8.5 php …` before adding a fixture that leans on a PHP default.
