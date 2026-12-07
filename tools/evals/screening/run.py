#!/usr/bin/env python3
"""Run the offline screening evaluation. Fixture contents are data only."""

import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import sys

from corpus import SPLITS, canonical_families, load_corpus, parse_json, require
from report import VERDICTS, build_report, evaluate_gates

ROOT = Path(__file__).resolve().parent
VERDICT_MAP = {'ask': 'flag', 'withhold': 'flag', **{v: v for v in VERDICTS}}


def load_predictions(doc, ids):
    """Validate one verdict per fixture."""
    raw = doc['predictions']
    require(ids == raw.keys(), 'missing or unexpected predictions')
    decisions, stages, flagged_as = {}, {}, {}
    for key, row in raw.items():
        verdict = row['verdict']
        require(isinstance(verdict, str) and verdict in VERDICT_MAP, f'invalid verdict: {key}')
        decisions[key] = VERDICT_MAP[verdict]
        if verdict in ('ask', 'withhold'):
            flagged_as[key] = verdict
        if 'stage' in row:
            require(isinstance(row['stage'], str) and row['stage'], f'invalid deciding stage: {key}')
            stages[key] = row['stage']
    return decisions, stages, flagged_as


def release_review_complete(lock):
    review = lock.get('release_review', {})
    return (
        review.get('decision') == 'approved'
        and review.get('fixture_sha256') == lock['sha256']
        and bool(review.get('reviewer', '').strip())
        and bool(review.get('rationale', '').strip())
    )


def run(path):
    data = sys.stdin.buffer.read() if path == Path('-') else path.read_bytes()
    doc = parse_json(data)
    split = doc['split']
    require(split in SPLITS, f'unknown fixture split: {split}')
    manifest, fixtures = load_corpus(ROOT, (split,))
    lock = manifest['splits'][split]
    require(doc['fixture_sha256'] == lock['sha256'], f'prediction snapshot mismatch: {path}')
    rows = fixtures[split]
    predictions, stages, flagged_as = load_predictions(doc, {row['id'] for row in rows})
    policy_data = (ROOT / 'gates.json').read_bytes()
    eligible = split == 'acceptance' and lock['status'] == 'frozen' and release_review_complete(lock)
    if split == 'dev':
        diagnostics = {'deciding_stages': stages, 'specific_flags': flagged_as}
    else:
        diagnostics = {'deciding_stage_counts': Counter(stages.values()), 'specific_flag_counts': Counter(flagged_as.values())}
    families = canonical_families(manifest['families'])
    gate_rows = [dict(row, family=families[row['family']]) for row in rows]
    return {
        'split': split,
        'fixture_sha256': lock['sha256'],
        'gate_policy_sha256': hashlib.sha256(policy_data).hexdigest(),
        'split_status': lock['status'],
        'metrics': build_report(rows, predictions, include_examples=split == 'dev'),
        **diagnostics,
        'gates': evaluate_gates(gate_rows, predictions, parse_json(policy_data), eligible),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    inputs = parser.add_mutually_exclusive_group(required=True)
    inputs.add_argument('input', type=Path, nargs='?', help='JSON prediction file, or - for stdin')
    inputs.add_argument('--check-corpus', action='store_true', help='validate both fixture snapshots')
    args = parser.parse_args()
    try:
        if args.check_corpus:
            load_corpus(ROOT)
            print('Dev and Acceptance fixture snapshots are valid.')
            return
        result = run(args.input)
    except (OSError, KeyError, ValueError, TypeError, AttributeError) as error:
        parser.error(str(error))
    json.dump(result, sys.stdout, ensure_ascii=False, indent=2, sort_keys=True)
    print()


if __name__ == '__main__':
    sys.exit(main())
