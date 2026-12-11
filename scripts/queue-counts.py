#!/usr/bin/env python3
"""G5 of scripts/doc-guards.sh: the DEFECT QUEUE of docs/plans/SLICE-STATE.md keeps its own counts true.

Two checks, both hard (disk-and-docs plan 2026-12-10, row 8):
  * every section header that states a count (`**A. Wrong behaviour (53)**`, `P0 (13 open; ...)`) equals the
    number of table rows under it, up to the next header;
  * no row graded CLOSED stays in the live queue: a closed row moves verbatim to docs/plans/DEFECTS-CLOSED.md
    (the queue's Upkeep rule).
The headers had drifted by up to 28 rows before the 2026-12-10 archive because nothing checked them.

Usage: queue-counts.py [SLICE-STATE.md]   exit 0 = consistent, 1 = a finding, 2 = no DEFECT QUEUE section.
"""
import re
import sys

HEAD = re.compile(r'^(\*\*[A-E]\. [^(]*\()(\d+)(\).*)$|^(P0 \(|P1 \(|P2 and P3 \()(\d+)(.*)$')


def is_row(line):
    return (line.startswith('| ') and line.rstrip().endswith('|')
            and not line.startswith('| Entry') and not line.startswith('|---'))


def grade(line):
    cells = [c.strip() for c in line.split('|')]
    return cells[3] if len(cells) > 3 else ''


def check(lines):
    """Return a list of finding strings for the DEFECT QUEUE in `lines`, or None when there is no queue."""
    try:
        q0 = next(i for i, l in enumerate(lines) if l.startswith('## DEFECT QUEUE'))
    except StopIteration:
        return None
    q1 = next((i for i in range(q0 + 1, len(lines)) if lines[i].startswith('## ')), len(lines))
    out = []
    for k in range(q0, q1):
        line = lines[k]
        if is_row(line) and grade(line).startswith('CLOSED'):
            out.append(f'line {k + 1}: a CLOSED row is still in the live queue '
                       f'(move it to docs/plans/DEFECTS-CLOSED.md): {line[:80]}')
        m = HEAD.match(line)
        if not m:
            continue
        stated = int(m.group(2) or m.group(5))
        n = 0
        for l2 in lines[k + 1:q1]:
            if HEAD.match(l2) or (l2.startswith('**') and not l2.startswith('**E')) or l2.startswith('## '):
                break
            if is_row(l2):
                n += 1
        if n != stated:
            out.append(f'line {k + 1}: header states {stated} but {n} row(s) follow it: {line[:60]}')
    return out


def main():
    path = sys.argv[1] if len(sys.argv) > 1 else 'docs/plans/SLICE-STATE.md'
    with open(path, encoding='utf-8') as f:
        lines = f.read().split('\n')
    found = check(lines)
    if found is None:
        print(f'[doc-guards] G5 FAIL: {path} has no "## DEFECT QUEUE" section', file=sys.stderr)
        return 2
    for msg in found:
        print(f'[doc-guards] G5 FAIL: {path} {msg}', file=sys.stderr)
    return 1 if found else 0


if __name__ == '__main__':
    sys.exit(main())
