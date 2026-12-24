#!/usr/bin/env bash
# Behaviour tests for the release workflows, run by scripts/git-hooks/pre-push. Two parts:
#   1. .github/workflows/release.yml: its own shell steps run here against fake binaries and a fake gh/git (one macOS
#      runner, four archives each holding the right binary, no publish over a missing archive or over a newer dev);
#   2. scripts/release-retry.sh and its workflow: a run is re-run only when GitHub gave a job no runner.
# The job lists in part 2 are the shapes the API returned for real runs. No network, no build; needs PyYAML and jq.
set -uo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
exec python3 - "$(cd "$HERE/.." && pwd)" <<'PY'
import json, os, re, subprocess, sys, tempfile
import yaml
ROOT = sys.argv[1]
passed = failed = 0
def check(ok, msg):
    global passed, failed
    passed, failed = passed + bool(ok), failed + (not ok)
    print(("  ok   — " if ok else "  FAIL — ") + msg)
def workflow(name):
    with open(f"{ROOT}/.github/workflows/{name}") as f: return yaml.safe_load(f)
def step(job, prefix): return next(s for s in job["steps"] if s.get("name", "").startswith(prefix))
def tool(d, name, body):
    os.makedirs(d + "/bin", exist_ok=True)
    with open(f"{d}/bin/{name}", "w") as f: f.write(body)
    os.chmod(f"{d}/bin/{name}", 0o755)
def bash(args, d, **env):
    e = dict(os.environ, PATH=d + "/bin:" + os.environ["PATH"], **env)
    return subprocess.run(["bash", *args], cwd=d, env=e, capture_output=True, text=True, timeout=60)
def calls(d):
    p = d + "/calls"
    return open(p).read() if os.path.exists(p) else ""

# ── 1. release.yml ─────────────────────────────────────────────────────────────────────────────────────────
wf = workflow("release.yml")
FOUR = {"phg-linux-x86_64.tar.gz", "phg-macos-x86_64.tar.gz", "phg-macos-aarch64.tar.gz", "phg-windows-x86_64.zip"}
build = wf["jobs"]["build"]
rows = build["strategy"]["matrix"]["include"]
def expr(s, row):  # the three expression forms the build steps use
    def sub(m):
        e = m.group(1).strip()
        if j := re.fullmatch(r"join\(matrix\.(\w+), '([^']*)'\)", e): return j[2].join(row[j[1]])
        if j := re.fullmatch(r"matrix\.(\w+)\[0\]", e): return row[j[1]][0]
        if j := re.fullmatch(r"matrix\.(\w+)", e): return str(row[j[1]])
        raise ValueError("expression this test does not model: " + e)
    return re.sub(r"\$\{\{(.*?)\}\}", sub, s)
# The macOS runner is an input of a manual start; a push and a published release have no inputs and take the default.
on = wf.get("on") or wf.get(True)
choice = ((on["workflow_dispatch"] or {}).get("inputs") or {}).get("macos_runner") or {}
pick = re.compile(r"\$\{\{ inputs\.macos_runner \|\| '([\w.-]+)' \}\}")
mac = [r for r in rows if pick.fullmatch(r["os"]) or r["os"].startswith("macos")]
check(len(mac) == 1, f"release.yml asks for one macOS runner (has {len(mac)})")
check(choice.get("options") == ["macos-26-intel", "macos-latest"], f"a manual start chooses the macOS runner ({choice.get('options')})")
default = pick.fullmatch(mac[0]["os"])
check(bool(default) and default[1] == choice.get("default") == "macos-26-intel", "a push builds on GitHub's Intel macOS runner")
made = set()
for row in rows:
    if row["os"].startswith("windows"):
        made.add(re.search(r'DestinationPath "([^"]+)"', expr(step(build, "Package (Windows)")["run"], row))[1])
        continue
    with tempfile.TemporaryDirectory() as d:
        tool(d, "strip", "#!/bin/sh\n")
        tool(d, "codesign", f'#!/bin/sh\ngrep -h . staging/phg >>"{d}/calls"\nexit 0\n')
        for t in re.findall(r"--target (\S+)", expr(step(build, "Build phg")["run"], row)):
            os.makedirs(f"{d}/target/{t}/release")
            open(f"{d}/target/{t}/release/phg", "w").write(t)
        for f in ("LICENSE-MIT", "LICENSE-APACHE", "README.md"): open(f"{d}/{f}", "w").write(f)
        p = bash(["-c", expr(step(build, "Package (Unix)")["run"], row)], d)
        check(p.returncode == 0, f"the package step works for {row['name']} {p.stderr.strip()[-200:]}")
        if row in mac:
            check("aarch64-apple-darwin" in calls(d), "the arm64 macOS binary's signature is checked after strip")
            tool(d, "codesign", "#!/bin/sh\nexit 1\n")
            check(bash(["-c", expr(step(build, "Package (Unix)")["run"], row)], d).returncode != 0, "an arm64 macOS binary with a broken signature stops the build")
        for a in sorted(x for x in os.listdir(d) if x.endswith(".tar.gz")):
            made.add(a)
            held = subprocess.run(["tar", "xzOf", a, "./phg"], cwd=d, capture_output=True, text=True).stdout
            _, system, arch = a.removesuffix(".tar.gz").split("-")
            check(held.startswith(arch) and {"linux": "linux", "macos": "darwin"}[system] in held, f"{a} holds the {held} binary")
check(made == FOUR, f"the four archives are built: {sorted(made)}")

publish = step(wf["jobs"]["publish-dev"], "Recreate")["run"]
def run_publish(drop=None, state="behind"):
    with tempfile.TemporaryDirectory() as d:
        os.makedirs(d + "/assets")
        for a in FOUR - {drop}: open(f"{d}/assets/{a}", "w").write("x")
        # state: how dev stands against this commit; "missing" = no dev tag, which the real gh answers with a 404
        answer = 'echo "gh: Not Found (HTTP 404)" >&2; exit 1' if state == "missing" else f"echo {state}"
        tool(d, "gh", f'#!/bin/sh\ncase "$*" in *compare*) {answer};; *) echo "gh $*" >>"{d}/calls";; esac\n')
        tool(d, "git", f'#!/bin/sh\necho "git $*" >>"{d}/calls"\n')
        p = bash(["-c", publish], d, GITHUB_SHA="a" * 40, GITHUB_REPOSITORY="o/r")
        return p.returncode, calls(d)
for state in ("behind", "identical", "diverged", "missing"):
    rc, c = run_publish(state=state)
    check(rc == 0 and c.count("assets/phg-") == 4, f"dev {state}: the four archives are published")
rc, c = run_publish(state="ahead")
check(rc == 0 and not c, "dev already holds a newer commit: nothing is touched")
for a in sorted(FOUR):
    rc, c = run_publish(drop=a)
    check(rc != 0 and not c, f"without {a} the old dev release stays")

# ── 2. release-retry ───────────────────────────────────────────────────────────────────────────────────────
def job(name, conclusion, runner, steps): return {"name": name, "conclusion": conclusion, "runner_id": runner, "steps": [{}] * steps}
SKIPPED = job("publish dev prerelease", "skipped", None, 0)
NO_RUNNER = [job("phg-linux-x86_64", "success", 1000023456, 10), job("phg-macos", "cancelled", 0, 0), SKIPPED]  # 51627287494
GREEN = [job("phg-linux-x86_64", "success", 1000023456, 10), job("phg-macos", "success", 1000023463, 10)]
BROKEN = [job("phg-linux-x86_64", "failure", 1000023456, 8), SKIPPED]
BOTH = [job("phg-linux-x86_64", "failure", 1000023456, 8), job("phg-macos", "cancelled", 0, 0), SKIPPED]
STOPPED = [job("phg-macos", "cancelled", 1000023463, 4), SKIPPED]
# The fake API: a re-run starts the next attempt, which reads as running once and then ends as attempts[n] says.
FAKE_GH = r'''#!/usr/bin/env python3
import json, subprocess, sys
D = sys.path[0] + "/.."
s = json.load(open(D + "/state"))
args = sys.argv[1:]
url = next(a for a in args if a.startswith("repos/"))
if url.endswith("/rerun-failed-jobs"):
    open(D + "/calls", "a").write("rerun\n")
    if s["refuse"]: sys.exit("gh: HTTP 403")
    s["n"] += 1; s["reads"] = 0
    json.dump(s, open(D + "/state", "w")); sys.exit(0)
if "/jobs" in url: out = {"jobs": s["attempts"][s["n"] - 1][1]}
elif url.endswith("/commits/master"): out = {"sha": s["master"]}
else:
    s["reads"] += 1; json.dump(s, open(D + "/state", "w"))
    done = s["n"] == s["first"] or s["reads"] > 1
    out = dict(s["run"], status="completed" if done else "in_progress", conclusion=s["attempts"][s["n"] - 1][0] if done else None, run_attempt=s["n"])
sys.exit(subprocess.run(["jq", "-r", args[args.index("--jq") + 1]], input=json.dumps(out), text=True).returncode)
'''
def retry(attempts, first=1, master="a" * 40, refuse=False, **run):
    base = {"event": "push", "head_branch": "master", "head_sha": "a" * 40, "path": ".github/workflows/release.yml"}
    with tempfile.TemporaryDirectory() as d:
        tool(d, "gh", FAKE_GH)
        json.dump({"attempts": attempts, "n": first, "first": first, "reads": 0, "master": master, "refuse": refuse, "run": dict(base, **run)}, open(d + "/state", "w"))
        p = bash([ROOT + "/scripts/release-retry.sh", "42"], d, GITHUB_REPOSITORY="o/r", RELEASE_RETRY_POLL_SECONDS="0")
        return calls(d).count("rerun"), p.returncode, (p.stdout + p.stderr).strip()[-160:]
starved, green, broken = ("failure", NO_RUNNER), ("success", GREEN), ("failure", BROKEN)
def expect(reruns, code, msg, *a, **k):
    n, rc, out = retry(*a, **k)
    check(n == reruns and rc == code, f"{msg}: {reruns} re-run(s), exit {code} (got {n}, {rc}: {out!r})")
expect(1, 0, "no runner, then green", [starved, green])
expect(2, 0, "no runner twice, then green", [starved, starved, green])
expect(2, 0, "never a runner: it stops at attempt 3", [starved, starved, starved, green])
expect(1, 0, "no runner, then a real build error", [starved, broken, green])
expect(0, 0, "a third attempt is not re-run", [starved, starved, starved, green], first=3)
expect(0, 0, "a green run", [green])
expect(0, 0, "a real build error", [broken, green])
expect(0, 0, "a real build error beside a job with no runner", [("failure", BOTH), green])
expect(0, 0, "a job stopped while it ran", [("failure", STOPPED), green])
expect(0, 0, "a run cancelled by hand", [("cancelled", NO_RUNNER), green])
expect(0, 0, "master has moved on", [starved, green], master="b" * 40)
expect(0, 0, "a run of another branch", [starved, green], head_branch="claude/x")
expect(0, 0, "a published release", [starved, green], event="release")
expect(0, 0, "another workflow called release", [starved, green], path=".github/workflows/x.yml")
expect(1, 1, "GitHub refuses the re-run", [starved, green], refuse=True)

try:
    w = workflow("release-retry.yml")
    on = w.get("on") or w.get(True)
    j = w["jobs"]["retry"]
    text = open(f"{ROOT}/.github/workflows/release-retry.yml").read()
    check(on == {"workflow_run": {"workflows": [wf["name"]], "types": ["completed"], "branches": ["master"]}}, "the retry starts when the release workflow ends on master")
    check(w["permissions"] == {"actions": "write", "contents": "read"} and "permissions" not in j, "its token can only re-run workflows and read the repository")
    check(all("ref" not in (s.get("with") or {}) for s in j["steps"]), "it runs master's script, never the triggering commit's")
    check(all("$" + "{{" not in s.get("run", "") for s in j["steps"]), "no event field is written into a shell command")
    check(any("scripts/release-retry.sh" in s.get("run", "") for s in j["steps"]), "it calls scripts/release-retry.sh")
    check("secrets." not in text, "it uses no stored secret")
    # GitHub keeps one waiting run per group and cancels the others: a shared group could drop a newer push's retry
    check("github.event.workflow_run.id" in w["concurrency"]["group"] and w["concurrency"]["cancel-in-progress"] is False, "each release run has its own concurrency group")
except FileNotFoundError as e:
    check(False, f"release-retry.yml: {e}")
print(f"\n{passed} passed, {failed} failed")
sys.exit(1 if failed or not passed else 0)
PY
