#!/usr/bin/env python3
"""The lines we wrote: what stands at a revision, by kind and by part of the engine, the tests and assertions as
written, and what the history added and removed. A report, never a gate.

Reads the blobs of the revision from git, never the working tree. Both halves leave out the same files (third-party,
generated, licence texts) and count a line as git does, so what stands equals what the history added less what it
removed; when they differ the report says by how much and the run exits 1.

Usage: scripts/dk python3 -I scripts/count-lines.py [--rev REV] [--out FILE] [--repo DIR]
"""
import argparse
import collections
import os
import re
import subprocess
import sys
import tempfile

# Not ours, or not written by hand: locks, notices, licence texts, the vendored editor and TOML suite, the
# playground's copy of the examples.
EXCLUDED = re.compile(
    r'(^|/)(Cargo\.lock|package-lock\.json|composer\.lock|go\.sum|THIRD-PARTY-NOTICES\.md|LICENSE[^/]*)$'
    r'|^playground/web/vendor/|^playground/web/examples\.js$|^tests/fixtures/toml-test/')
SCRIPTS = {'sh', 'bash', 'py'}
CONFIG = {'toml', 'yml', 'yaml', 'json', 'ini', 'conf', 'env', 'tsv'}
WEB = {'js', 'mjs', 'html', 'css'}
RUST_TEST_FILE = re.compile(r'^tests/|(^|/)tests/|(^|/)(\w+_)?tests?(_\w+)?\.rs$')
COMMENT = re.compile(r'^\s*(//|#(?!\[)|/\*|\*|<!--)')
ORDER = ('Rust: engine', 'Rust: tests', 'Phorj: examples', 'Phorj: conformance and tests', 'Phorj: benches',
         'PHP twins and fixtures', 'expected outputs', 'scripts and git hooks', 'script tests', 'config', 'web (playground, editors)',
         'docs', 'other')
CFG_TEST_MOD = re.compile(r'^(\s*)#\[cfg\(test\)\]\s*$')
MOD_OPEN = re.compile(r'^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*\{\s*$')
RUST_TEST = re.compile(r'^\s*#\[(?:tokio::)?test\]', re.MULTILINE)
RUST_ASSERT = re.compile(r'\b(?:debug_)?assert(?:_eq|_ne|_matches)?!\s*[(\[{]')
RUST_FN = re.compile(r'^(\s*)(?:pub(?:\([^)]*\))?\s+)?fn\s+(\w+)')


def kind(path: str) -> str:
    name = os.path.basename(path)
    ext = name.rsplit('.', 1)[-1] if '.' in name else ''
    if ext == 'rs':
        return 'Rust: tests' if RUST_TEST_FILE.search(path) else 'Rust: engine'
    if ext == 'phg':
        if path.startswith('examples/'):
            return 'Phorj: examples'
        return 'Phorj: benches' if path.startswith('bench/') else 'Phorj: conformance and tests'
    if ext == 'php':
        return 'PHP twins and fixtures'
    if ext in ('out', 'expected'):
        return 'expected outputs'
    if ext in SCRIPTS or path.startswith('scripts/') and ext == '' or path == 'scripts/dk':
        return 'script tests' if name.startswith('test-') else 'scripts and git hooks'
    if ext in CONFIG or name.startswith(('Dockerfile', '.git', '.docker', '.editorconfig')):
        return 'config'
    if ext in WEB:
        return 'web (playground, editors)'
    return 'docs' if ext == 'md' else 'other'


def binary(blob: bytes) -> bool:
    """Git's own test, which its numstat follows: a NUL in the first 8,000 bytes."""
    return b'\0' in blob[:8000]


def line_count(blob: bytes) -> int:
    """As git counts: every newline, and a last line without one."""
    return blob.count(b'\n') + (1 if blob and not blob.endswith(b'\n') else 0)


def split_tests(lines: list[str]) -> tuple[list[str], list[str]]:
    """An engine file's own lines, and those of its `#[cfg(test)] mod … { … }` blocks (rustfmt closes a block at
    the indent it opened)."""
    engine, tests, at = [], [], 0
    while at < len(lines):
        opening = CFG_TEST_MOD.match(lines[at])
        if opening and at + 1 < len(lines) and MOD_OPEN.match(lines[at + 1]):
            closing = opening.group(1) + '}'
            end = next((i for i in range(at + 2, len(lines)) if lines[i].rstrip() == closing), len(lines) - 1)
            tests += lines[at:end + 1]
            at = end + 1
            continue
        engine.append(lines[at])
        at += 1
    return engine, tests


def code_lines(lines: list[str]) -> list[str]:
    return [line for line in lines if line.strip() and not COMMENT.match(line)]


def helpers(lines: list[str]) -> set[str]:
    """The functions of test code, tests aside, that assert: a call of one is a check too."""
    found, name, indent, a_test, asserts = set(), None, '', False, False
    for line in lines:
        opening = RUST_FN.match(line)
        if name is None:
            if RUST_TEST.match(line):
                a_test = True
            elif opening:
                indent, name = opening.groups()
                asserts = False
            if name is None or line.rstrip().endswith('}') and '{' in line:
                if name and not a_test and RUST_ASSERT.search(line):
                    found.add(name)
                if name:
                    name, a_test = None, False
            continue
        asserts = asserts or bool(RUST_ASSERT.search(line))
        if line.rstrip() == indent + '}':
            if asserts and not a_test:
                found.add(name)
            name, a_test = None, False
    return found


def git(repo: str, *args: str, data: bytes | None = None) -> bytes:
    return subprocess.run(['git', '-C', repo, *args], input=data, capture_output=True, check=True).stdout


def blobs(repo: str, rev: str) -> dict[str, bytes]:
    """Every file of the revision with its content, read in one `cat-file --batch`."""
    entries = []
    for entry in git(repo, 'ls-tree', '-r', '-z', rev).split(b'\0'):
        if not entry:
            continue
        meta, path = entry.split(b'\t', 1)
        _, what, sha = meta.split()
        if what == b'blob':
            entries.append((path.decode('utf-8', 'surrogateescape'), sha))
    out = git(repo, 'cat-file', '--batch', data=b''.join(sha + b'\n' for _, sha in entries))
    contents, at = {}, 0
    for path, _ in entries:
        end = out.index(b'\n', at)
        size = int(out[at:end].split()[2])
        contents[path] = out[end + 1:end + 1 + size]
        at = end + 1 + size + 1
    return contents


def history(repo: str, rev: str, left_out: set[str]) -> tuple[collections.Counter, collections.Counter, int, str]:
    """Lines added and removed per kind over every commit reaching the revision; a rename reads as a removal and an
    addition, so a file moved into an excluded path leaves the count as it leaves the tree. Every file is read as
    text: git counts no line of a commit where a file held a NUL, so one that became text later would have no history."""
    added, removed = collections.Counter(), collections.Counter()
    with tempfile.NamedTemporaryFile('w', suffix='.attributes') as as_text:
        as_text.write('* diff\n')
        as_text.flush()
        log = git(repo, '-c', f'core.attributesFile={as_text.name}', 'log', '--no-renames', '--format=', '--numstat', '-z', rev)
    for record in log.split(b'\0'):
        record = record.lstrip(b'\n')
        if not record:
            continue
        a, d, path = record.decode('utf-8', 'surrogateescape').split('\t', 2)
        if EXCLUDED.search(path) or path in left_out:
            continue
        added[kind(path)] += int(a)
        removed[kind(path)] += int(d)
    commits = int(git(repo, 'rev-list', '--count', rev))
    first = git(repo, 'log', '--max-parents=0', '--format=%cs', rev).decode().split()[-1]
    return added, removed, commits, first


def fmt(n: int) -> str:
    return f'{n:,}'.replace(',', ' ')


def report(repo: str, rev: str) -> tuple[list[str], int]:
    every_file = blobs(repo, rev)
    files = {p: b for p, b in every_file.items() if not EXCLUDED.search(p) and not binary(b)}
    count, every, code = collections.Counter(), collections.Counter(), collections.Counter()
    parts = collections.defaultdict(collections.Counter)
    test_text, inline = {}, 0
    for path, blob in files.items():
        k, lines = kind(path), blob.decode('utf-8', 'replace').split('\n')
        count[k] += 1
        if not k.startswith('Rust'):
            every[k] += line_count(blob)
            code[k] += len(code_lines(lines))
            continue
        engine, tests = split_tests(lines) if k == 'Rust: engine' else ([], lines)
        inline += len(tests) if k == 'Rust: engine' else 0
        test_lines = line_count(blob) if k == 'Rust: tests' else len(tests)
        every['Rust: tests'] += test_lines
        every['Rust: engine'] += line_count(blob) - test_lines
        code['Rust: tests'] += len(code_lines(tests))
        code['Rust: engine'] += len(code_lines(engine))
        if tests:
            test_text[path] = tests
        steps = path.split('/')
        part = '/'.join(steps[:2]) if steps[0] == 'src' and len(steps) > 2 else steps[0] + ('/*.rs' if len(steps) > 1 else '')
        parts[part]['engine'] += line_count(blob) - test_lines
        parts[part]['tests'] += test_lines

    asserting = set().union(*(helpers(lines) for lines in test_text.values())) if test_text else set()
    call = re.compile(r'(?<!fn )(?<![\w.])(?:' + '|'.join(sorted(asserting)) + r')\(') if asserting else None
    for path, lines in test_text.items():
        steps, text = path.split('/'), '\n'.join(code_lines(lines))
        part = '/'.join(steps[:2]) if steps[0] == 'src' and len(steps) > 2 else steps[0] + ('/*.rs' if len(steps) > 1 else '')
        parts[part]['test functions'] += len(RUST_TEST.findall('\n'.join(lines)))
        parts[part]['asserts'] += len(RUST_ASSERT.findall(text))
        parts[part]['checks'] += len(call.findall(text)) if call else 0

    out = []
    w = out.append
    head = git(repo, 'log', '-1', '--format=%h %cs', rev).decode().strip()
    w(f'phorj: lines we wrote, counted at commit {head} (the files git tracks there, as committed)')
    w('')
    w('Left out: Cargo.lock and the other locks, licence texts and notices, the vendored editor and toml-test suite, the')
    w('playground\'s copy of the examples, binary files. "lines" = every line; "code" = neither blank nor a comment.')
    w('')
    w(f'{"kind":<32}{"files":>8}{"lines":>12}{"code":>12}')
    w('-' * 64)
    for k in ORDER:
        if every[k]:
            w(f'{k:<32}{fmt(count[k]):>8}{fmt(every[k]):>12}{fmt(code[k]):>12}')
    standing = sum(every.values())
    w('-' * 64)
    w(f'{"TOTAL":<32}{fmt(sum(count.values())):>8}{fmt(standing):>12}{fmt(sum(code.values())):>12}')
    w(f'  {fmt(inline)} of the Rust test lines stand in `#[cfg(test)] mod … {{` blocks of engine files.')
    w('')
    columns = ('engine', 'tests', 'test functions', 'asserts', 'checks')
    w(f'{"Rust, by part":<24}{"engine":>10}{"tests":>10}{"test fns":>10}{"asserts":>10}{"checks":>10}')
    w('-' * 74)
    for part, row in sorted(parts.items(), key=lambda item: -item[1]['engine'] - item[1]['tests']):
        w(f'{part:<24}' + ''.join(f'{fmt(row[c]):>10}' for c in columns))
    w('-' * 74)
    w(f'{"TOTAL":<24}' + ''.join(f'{fmt(sum(row[c] for row in parts.values())):>10}' for c in columns))
    w('  "asserts" = assert!, assert_eq! and the like in test code; "checks" = calls of our own test helpers that')
    w('  assert (agree and the like). Read by pattern, so approximate; one written in a loop runs many times.')
    w('')
    added, removed, commits, first = history(repo, rev, {p for p, b in every_file.items() if binary(b)})
    a, d = sum(added.values()), sum(removed.values())
    w(f'Written over the history: {fmt(commits)} commits since {first}, {fmt(a)} lines added, {fmt(d)} removed.')
    w('  added, by kind (a file counts whole): ' + ', '.join(f'{k} {fmt(v)}' for k, v in added.most_common()))
    drift = standing - (a - d)
    w(f'check: what stands {fmt(standing)} = net {fmt(a - d)}' + (f' - they differ by {fmt(drift)}' if drift else ''))
    if drift:
        w('  Seen by one half only: what a merge commit itself changes.')
    return out, 1 if drift else 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split('\n\n')[0])
    parser.add_argument('--rev', default='HEAD')
    parser.add_argument('--out', default='var/claude/lines_of_code.txt')
    parser.add_argument('--repo', default='.')
    args = parser.parse_args()
    resolved = subprocess.run(['git', '-C', args.repo, 'rev-parse', '--verify', '--quiet', args.rev + '^{commit}'],
                              capture_output=True, text=True)
    if resolved.returncode != 0:
        print(f'count-lines: {args.rev} names no commit in {args.repo}', file=sys.stderr)
        return 2
    lines, status = report(args.repo, resolved.stdout.strip())
    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    with open(args.out, 'w', encoding='utf-8') as f:
        f.write('\n'.join(lines) + '\n')
    print('\n'.join(lines))
    print(f'count-lines: written to {args.out}', file=sys.stderr)
    return status


if __name__ == '__main__':
    sys.exit(main())
