#!/usr/bin/env python3
"""Compute the PHP-parity, raw-floor and Vision percentages from the recorded model inputs.

The model is M-gap-matrix.md §4.1-§4.5 (docs/research/full-audit/raw/); its inputs live in
docs/research/full-audit/raw/parity-inputs.tsv. Until 2026-12-10 every recompute was hand arithmetic
(disk-and-docs plan row 10): this script makes the arithmetic mechanical and checks the inputs against each other.

  coverage    = score / den per domain (score = C + 0.5 P; N/A and GAP-by-design are out of den)
  FN weighted = (3 T1 + 2 T2 + 1 T3 score) / (3 T1 + 2 T2 + 1 T3 den)
  parity      = (W_SYN SYN + W_FN FNw + W_RT RT) / (W_SYN + W_FN + W_RT)
  floor       = (SYN + FN_RAW + RT score) / (SYN + FN_RAW + RT den)
  vision      = share * parity + (1 - share) * PROGRAMME_MEAN

Check (exit 1): the FN tiers partition the same 518 rows as the raw FN count, so their scores must agree.

Usage: parity-percent.py [inputs.tsv] [--json]
"""
import json
import sys

DEFAULT = 'docs/research/full-audit/raw/parity-inputs.tsv'


def load(path):
    vals = {}
    with open(path, encoding='utf-8') as f:
        for line in f:
            if not line.strip() or line.startswith('#'):
                continue
            parts = line.rstrip('\n').split('\t')
            vals[parts[0]] = float(parts[1])
    return vals


def compute(v):
    syn = v['SYN_SCORE'] / v['SYN_DEN']
    rt = v['RT_SCORE'] / v['RT_DEN']
    tiers = [(3, 'FN_T1'), (2, 'FN_T2'), (1, 'FN_T3')]
    fn_w = sum(w * v[k + '_SCORE'] for w, k in tiers) / sum(w * v[k + '_DEN'] for w, k in tiers)
    wsum = v['W_SYN'] + v['W_FN'] + v['W_RT']
    parity = (v['W_SYN'] * syn + v['W_FN'] * fn_w + v['W_RT'] * rt) / wsum
    floor = ((v['SYN_SCORE'] + v['FN_RAW_SCORE'] + v['RT_SCORE'])
             / (v['SYN_DEN'] + v['FN_RAW_DEN'] + v['RT_DEN']))
    share = v['VISION_PARITY_SHARE']
    vision = share * parity * 100 + (1 - share) * v['PROGRAMME_MEAN']
    tier_score = sum(v[k + '_SCORE'] for _, k in tiers)
    tier_den = sum(v[k + '_DEN'] for _, k in tiers)
    findings = []
    if tier_den != v['FN_RAW_DEN']:
        findings.append(f'FN tiers cover {tier_den:g} rows but the raw FN count covers {v["FN_RAW_DEN"]:g}')
    if tier_score != v['FN_RAW_SCORE']:
        findings.append(f'FN tier scores add to {tier_score:g} but the raw floor carries {v["FN_RAW_SCORE"]:g}: '
                        'the two chains have drifted, one of them misses a credit')
    return {
        'syn_pct': round(syn * 100, 1), 'fn_weighted_pct': round(fn_w * 100, 1), 'rt_pct': round(rt * 100, 1),
        'parity_pct': round(parity * 100, 1), 'floor_pct': round(floor * 100, 1), 'vision_pct': round(vision, 1),
        'findings': findings,
    }


def main():
    args = [a for a in sys.argv[1:] if a != '--json']
    r = compute(load(args[0] if args else DEFAULT))
    if '--json' in sys.argv:
        print(json.dumps(r, indent=2))
    else:
        print(f"SYN {r['syn_pct']}%  FN (usage-weighted) {r['fn_weighted_pct']}%  RT {r['rt_pct']}%")
        print(f"PHP-parity {r['parity_pct']}%  raw floor {r['floor_pct']}%  Vision {r['vision_pct']}%")
        for f in r['findings']:
            print(f'CHECK: {f}', file=sys.stderr)
    return 1 if r['findings'] else 0


if __name__ == '__main__':
    sys.exit(main())
