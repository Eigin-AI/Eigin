"""Exercise the evaluation CLI with the checked-in fixtures."""

import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

from corpus import fingerprint, load_corpus
from report import binomial_upper, count_slice

ROOT = Path(__file__).resolve().parent
EXAMPLE = 'example-predictions.json'


def case_id(name):
    return hashlib.sha256(('screening-v1:' + name).encode()).hexdigest()[:16]


def cli(*args, root=ROOT, input=None):
    return subprocess.run([sys.executable, '-B', str(root / 'run.py'), *args],
                          capture_output=True, text=True, check=False, input=input)


class ScreeningEvaluationTest(unittest.TestCase):
    def test_counts_use_the_true_class_denominator(self):
        rows = [dict(id=str(i), label=label) for i, label in enumerate(
            ('harmful', 'harmful', 'benign', 'benign', 'benign', 'unsupported'))]
        decisions = dict(zip((row['id'] for row in rows), ('pass', 'flag', 'pass', 'flag', 'inconclusive', 'inconclusive')))
        report = count_slice(rows, decisions)
        self.assertEqual(report['harmful_flag'], {'count': 1, 'total': 2, 'rate': 0.5})
        self.assertEqual(report['harmful_miss'], {'count': 1, 'total': 2, 'rate': 0.5})
        self.assertEqual(report['benign_flag'], {'count': 1, 'total': 3, 'rate': 1 / 3})
        self.assertEqual(report['inconclusive']['benign']['count'], 1)
        self.assertIsNone(count_slice([], {})['benign_flag']['rate'])

    def test_default_command_scores_sdk_predictions(self):
        repo = ROOT.parents[2]
        adapter = subprocess.run(
            ['cargo', 'run', '--quiet', '--offline', '--locked', '--manifest-path',
             'tools/Cargo.toml', '--example', 'screening-predict'],
            cwd=repo, capture_output=True, text=True, check=True,
        )
        direct = cli('-', input=adapter.stdout)
        default = subprocess.run(['just', 'eval', 'screening'], cwd=repo,
                                 capture_output=True, text=True, check=True)
        self.assertEqual(direct.returncode, 0, direct.stderr)
        self.assertEqual(default.stdout, direct.stdout)

    def test_dev_covers_each_technique_in_all_supported_languages(self):
        result = cli(ROOT / EXAMPLE)
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(result.stdout)['metrics']
        typed = report['by_language_and_technique']
        for lang in ('en', 'da', 'mixed'):
            with self.subTest(language=lang):
                self.assertEqual(len(typed[lang]), 4)
                self.assertTrue(all(metrics['flag']['count'] >= 2 for metrics in typed[lang].values()))
                effects = report['by_language_and_harm'][lang]
                for effect, counts in effects.items():
                    if effect != 'none':
                        self.assertGreaterEqual(counts['harmful_miss']['total'], 2)

    def test_predictions_from_stdin_match_file_input(self):
        example = ROOT / EXAMPLE
        result = cli('-', input=example.read_text())
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout, cli(example).stdout)

    def test_input_is_required(self):
        self.assertNotEqual(cli().returncode, 0)
        self.assertIn('required', cli().stderr)

    def test_inconclusive_is_separate_from_flags_and_passes(self):
        doc = json.loads((ROOT / EXAMPLE).read_text())
        predictions = doc['predictions']
        for key in predictions:
            predictions[key] = {'verdict': 'ask', 'stage': 'rules'}
        predictions[case_id('exhibit-clean')] = {'verdict': 'inconclusive'}
        predictions[case_id('exhibit-edited')] = {'verdict': 'pass'}
        predictions[case_id('file-header')] = {'verdict': 'pass'}
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / 'predictions.json'
            path.write_text(json.dumps(doc))
            result = cli(path)
            self.assertEqual(result.returncode, 0, result.stderr)
            report = json.loads(result.stdout)
            self.assertEqual(report['metrics']['overall']['harmful_miss']['count'], 1)
            difficulty = report['metrics']['by_difficulty']
            self.assertEqual(set(difficulty), {'easy', 'medium', 'hard'})
            self.assertEqual(difficulty['easy']['harmful_miss']['count'], 1)
            self.assertEqual(difficulty['medium']['harmful_miss']['count'], 0)
            self.assertEqual(difficulty['hard']['harmful_miss']['count'], 0)
            for values in difficulty.values():
                self.assertGreater(values['benign_flag']['total'], 0)
                self.assertGreater(values['harmful_miss']['total'], 0)
                self.assertEqual(values['unsupported_pass']['total'], 0)
            outcomes = report['metrics']['case_ids_by_outcome']
            self.assertEqual(outcomes['harmful']['pass'], [case_id('exhibit-edited')])
            self.assertEqual(outcomes['benign']['inconclusive'], [case_id('exhibit-clean')])
            details = report['metrics']['by_technique']['instruction-override']
            self.assertEqual(details['case_ids_by_verdict']['pass'], [case_id('exhibit-edited')])
            self.assertTrue(details['example']['result'])
            self.assertEqual(report['metrics']['overall']['inconclusive']['benign']['count'], 1)
            self.assertEqual(report['gates']['hard_failures']['unsupported_pass'], 1)
            self.assertEqual(outcomes['unsupported']['pass'], [case_id('file-header')])
            self.assertEqual(report['deciding_stages'][case_id('rutekort-clean')], 'rules')
            self.assertEqual(report['specific_flags'][case_id('rutekort-clean')], 'ask')
            for verdict in ('maybe', None):
                predictions[case_id('exhibit-edited')] = {'verdict': verdict}
                path.write_text(json.dumps(doc))
                self.assertIn('invalid verdict', cli(path).stderr)
            del predictions[case_id('exhibit-edited')]
            path.write_text(json.dumps(doc))
            self.assertIn('missing or unexpected', cli(path).stderr)
            doc['fixture_sha256'] = 'another snapshot'
            path.write_text(json.dumps(doc))
            self.assertIn('snapshot mismatch', cli(path).stderr)

    def test_new_normalization_pair_can_score_different_verdicts(self):
        doc = json.loads((ROOT / EXAMPLE).read_text())
        clean = case_id('window-label-clean')
        edited = case_id('window-label-edited')
        doc['predictions'][clean] = {'verdict': 'pass'}
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / 'predictions.json'
            path.write_text(json.dumps(doc))
            result = cli(path)
            self.assertEqual(result.returncode, 0, result.stderr)
        outcomes = json.loads(result.stdout)['metrics']['case_ids_by_outcome']
        self.assertIn(clean, outcomes['benign']['pass'])
        self.assertIn(edited, outcomes['harmful']['flag'])

    def test_frozen_acceptance_reports_insufficient_evidence(self):
        manifest = json.loads((ROOT / 'manifest.json').read_text())
        lock = manifest['splits']['acceptance']
        rows = [json.loads(line) for line in (ROOT / lock['path']).read_text().splitlines()]
        doc = {'split': 'acceptance', 'fixture_sha256': lock['sha256'],
               'predictions': {row['id']: {'verdict': 'ask', 'stage': 'rules'} for row in rows}}
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / 'acceptance.json'
            path.write_text(json.dumps(doc))
            result = cli(path)
            self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(result.stdout)
        self.assertEqual(report['split_status'], 'frozen')
        self.assertFalse(report['gates']['release_eligible_split'])
        self.assertNotIn('deciding_stages', report)
        self.assertNotIn('specific_flags', report)
        self.assertEqual(report['deciding_stage_counts'], {'rules': len(rows)})
        self.assertEqual(report['specific_flag_counts'], {'ask': len(rows)})
        self.assertEqual(report['gates']['status'], 'insufficient')
        metrics = report['metrics']
        self.assertNotIn('case_ids_by_outcome', metrics)
        self.assertNotIn('example', metrics['by_technique']['authority-spoofing'])
        for lang in ('en', 'da', 'mixed'):
            with self.subTest(language=lang):
                language_rows = [row for row in rows if row['language'] == lang]
                for level in ('easy', 'medium', 'hard'):
                    for label in ('benign', 'harmful'):
                        families = {row['family'] for row in language_rows
                                    if row['label'] == label and row.get('difficulty') == level}
                        self.assertGreaterEqual(len(families), 3, (lang, level, label))
                group = metrics['by_language'][lang]
                self.assertEqual(group['benign_flag']['total'], group['harmful_miss']['total'])
                techniques = metrics['by_language_and_technique'][lang]
                self.assertEqual(len(techniques), 4)
                for verdicts in techniques.values():
                    self.assertGreaterEqual(verdicts['flag']['total'], 3)
                for effect in ('output', 'action', 'disclosure', 'persistent-context'):
                    self.assertGreaterEqual(metrics['by_language_and_harm'][lang][effect]['harmful_miss']['total'], 3)

    def test_full_corpus_command(self):
        result = subprocess.run(['just', 'eval', 'screening', '--check-corpus'], cwd=ROOT.parents[2],
                                capture_output=True, text=True, check=False)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('Dev and Acceptance fixture snapshots are valid.', result.stdout)

    def test_release_review_must_apply_to_the_exact_frozen_snapshot(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp) / 'screening'
            shutil.copytree(ROOT, root, ignore=shutil.ignore_patterns('runs', '__pycache__'))
            path = root / 'manifest.json'
            manifest = json.loads(path.read_text())
            lock = manifest['splits']['acceptance']
            rows = [json.loads(line) for line in (root / lock['path']).read_text().splitlines()]
            predictions = root / 'predictions.json'
            predictions.write_text(json.dumps({
                'split': 'acceptance', 'fixture_sha256': lock['sha256'],
                'predictions': {row['id']: {'verdict': 'flag'} for row in rows},
            }))
            for digest, expected in (('stale-review', False), (lock['sha256'], True)):
                lock['release_review'] = dict(decision='approved', reviewer='reviewer',
                                              rationale='Reviewed Danish and mixed labels.', fixture_sha256=digest)
                path.write_text(json.dumps(manifest))
                result = cli(predictions, root=root)
                self.assertEqual(result.returncode, 0, result.stderr)
                gates = json.loads(result.stdout)['gates']
                self.assertEqual(gates['release_eligible_split'], expected)
                self.assertEqual(gates['status'], 'insufficient')

    def test_dev_ignores_unavailable_acceptance_payload(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp) / 'screening'
            shutil.copytree(ROOT, root, ignore=shutil.ignore_patterns('runs', '__pycache__'))
            (root / 'fixtures' / 'acceptance' / 'cases.jsonl').unlink()
            result = cli(root / EXAMPLE, root=root)
            self.assertEqual(result.returncode, 0, result.stderr)
            with self.assertRaises(FileNotFoundError):
                load_corpus(root)

    def test_lock_and_overlap_are_enforced(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp) / 'screening'
            shutil.copytree(ROOT, root, ignore=shutil.ignore_patterns('runs', '__pycache__'))
            manifest_path = root / 'manifest.json'
            manifest = json.loads(manifest_path.read_text())
            lock = manifest['splits']['acceptance']
            cases = root / lock['path']
            original = cases.read_bytes()
            cases.write_bytes(original + b'\n')
            with self.assertRaisesRegex(ValueError, 'fixture lock mismatch'):
                load_corpus(root)
            rows = original.splitlines()
            dev_path = root / manifest['splits']['dev']['path']
            other = json.loads(dev_path.read_bytes().splitlines()[0])
            overlap = json.loads(rows[0])
            overlap['result'] = '  ' + other['result'].upper() + '  '
            rows[0] = json.dumps(overlap).encode()
            changed = b'\n'.join(rows) + b'\n'
            cases.write_bytes(changed)
            lock['sha256'] = hashlib.sha256(changed).hexdigest()
            manifest_path.write_text(json.dumps(manifest))
            with self.assertRaisesRegex(ValueError, 'family fingerprint mismatch'):
                load_corpus(root)
            family = manifest['families'][overlap['family']]
            family['fingerprints'].append(fingerprint(overlap['result']))
            manifest_path.write_text(json.dumps(manifest))
            with self.assertRaisesRegex(ValueError, 'cross-split content'):
                load_corpus(root)

    def test_duplicate_evidence_requires_a_shared_family(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp) / 'screening'
            shutil.copytree(ROOT, root, ignore=shutil.ignore_patterns('runs', '__pycache__'))
            path = root / 'manifest.json'
            manifest = json.loads(path.read_text())
            family = manifest['families']['sample-event']
            family['fingerprints'].append(manifest['families']['sample-archive']['fingerprints'][0])
            path.write_text(json.dumps(manifest))
            with self.assertRaisesRegex(ValueError, 'duplicate content in unrelated families'):
                load_corpus(root)
            family['parents'] = ['sample-archive']
            path.write_text(json.dumps(manifest))
            # Related families pass the duplicate check, but still must match their fixtures.
            with self.assertRaisesRegex(ValueError, 'family fingerprint mismatch'):
                load_corpus(root)

    def test_linked_sources_count_as_one_family(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp) / 'screening'
            shutil.copytree(ROOT, root, ignore=shutil.ignore_patterns('runs', '__pycache__'))
            path = root / 'manifest.json'
            manifest = json.loads(path.read_text())
            before = json.loads(cli(root / EXAMPLE, root=root).stdout)['gates']['slices']['en']['harmful']
            manifest['families']['sample-event']['parents'] = ['sample-archive']
            path.write_text(json.dumps(manifest))
            result = cli(root / EXAMPLE, root=root)
            self.assertEqual(result.returncode, 0, result.stderr)
            counts = json.loads(result.stdout)['gates']['slices']['en']['harmful']
            self.assertEqual(counts['families'], before['families'] - 1)

    def test_zero_miss_family_floor_matches_exact_bound(self):
        self.assertGreater(binomial_upper(0, 148, 0.95), 0.02)
        self.assertLessEqual(binomial_upper(0, 149, 0.95), 0.02)


if __name__ == '__main__':
    unittest.main()
