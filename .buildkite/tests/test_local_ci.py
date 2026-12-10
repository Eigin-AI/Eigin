"""Exercise MR selection and local pass reuse with real worktree changes."""

import os
import shutil
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / '.buildkite' / 'scripts'))
import local_ci
from ci_selection import selected
from local_inputs import changed, copy_checkout


class LocalCITests(unittest.TestCase):
    def setUp(self):
        previous = Path.cwd()
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        os.chdir(temp.name)
        self.addCleanup(os.chdir, previous)
        self.state = Path('state')
        self.state.mkdir()
        self.git('init', '-q')
        self.source = Path('src/eigin_relay/source')
        self.source.parent.mkdir(parents=True)
        self.source.write_text('initial')
        Path('.gitignore').write_text((ROOT / '.gitignore').read_text() + '\n/state/\n/logs/\n')
        self.git('add', '.')
        self.git('-c', 'user.name=CI', '-c', 'user.email=ci@example.test', 'commit', '-qm', 'base')

    def git(self, *args):
        subprocess.run(['git', *args], check=True)

    def test_baselines_follow_suite_inputs(self):
        for path, baselines in [
            ('docs/src/introduction.md', set()), ('.buildkite/README.md', set()),
            ('LICENSES/uniffi/MPL-2.0.txt', {'versions'}), ('tools/tests/releases.rs', {'versions'}),
            ('src/eigin_relay/src/main.rs', set()), ('package-lock.json', {'versions'}),
            ('src/eigin_ios/project.yml', {'ci-tests', 'versions'}),
            ('.buildkite/tests/test_versions.py', {'ci-tests', 'versions'}),
        ]:
            with self.subTest(path=path):
                self.assertEqual({'ci-tests', 'versions'}.intersection(selected({path})), baselines)
        self.assertFalse(selected({'docs/src/introduction.md', '.buildkite/README.md'}))
        self.assertEqual(set(selected(None)), set(local_ci.CHECKS))

    def test_tools_path_dependency_edit_invalidates_versions(self):
        for crate in ('eigin_prompt_template', 'eigin_screening'):
            module = Path(f'src/eigin_sdk/crates/{crate}/src/parser.rs')
            module.parent.mkdir(parents=True)
            module.write_text('initial')
            before = local_ci.fingerprint('versions', 'runner')
            module.write_text('edited module')
            self.assertIn('versions', selected({str(module)}))
            self.assertNotEqual(before, local_ci.fingerprint('versions', 'runner'))

    def test_cached_postgres_requires_timer(self):
        script = Path('.buildkite/scripts/run-linux-tests.sh')
        script.parent.mkdir(parents=True)
        script.write_text('exit 0')
        self.git('add', '.')
        self.git('-c', 'user.name=CI', '-c', 'user.email=ci@example.test', 'commit', '-qm', 'runner')
        self.source.write_text('change')
        bin_dir = self.state.resolve() / 'bin'
        bin_dir.mkdir()
        for cmd in ('git', 'bash'):
            (bin_dir / cmd).symlink_to(shutil.which(cmd))
        for cmd in ('docker', 'gtimeout'):
            tool = bin_dir / cmd
            tool.write_text('#!/bin/sh\necho runner')
            tool.chmod(0o755)
        env = {**os.environ, 'PATH': str(bin_dir), 'HOME': str(self.state.resolve())}
        def cli():
            return subprocess.run([sys.executable, local_ci.__file__, '--base', 'HEAD'],
                                  capture_output=True, text=True, env=env)
        first = cli()
        self.assertEqual(first.returncode, 0, first.stdout + first.stderr)
        self.assertTrue(Path('.ci/postgres.pass').is_file())
        self.assertTrue(Path('.ci/build/postgres').is_dir())
        self.assertFalse((self.state / '.cache/eigin-local-ci').exists())
        self.assertIn('postgres: reused', cli().stdout)
        (bin_dir / 'gtimeout').unlink()
        failed = cli()
        self.assertNotEqual(failed.returncode, 0)
        self.assertIn('Install GNU coreutils', failed.stdout)
        self.assertIn('Incomplete: postgres', failed.stdout)

    def test_cached_ios_requires_rustup(self):
        with patch.object(local_ci.platform, 'system', return_value='Darwin'), \
                patch.object(local_ci, 'select_xcode', return_value='Xcode 26.3 Build version 17C529'), \
                patch.object(local_ci.subprocess, 'check_output', side_effect=['{"runtimes": []}', '0.61.0']*4), \
                patch.object(local_ci, 'validate_runtimes', return_value={}), \
                patch.object(local_ci, 'fingerprint', return_value='inputs'), \
                patch.object(local_ci, 'pass_key', return_value='resolved-key'), \
                patch.object(local_ci.shutil, 'which', return_value='/bin/rustup') as which, \
                patch.object(local_ci, 'execute') as run:
            local_ci.check_one('ios', 'test', self.state, False, False)
            local_ci.check_one('ios', 'test', self.state, False, False)
            which.return_value = None
            with self.assertRaisesRegex(ValueError, 'Install rustup'):
                local_ci.check_one('ios', 'test', self.state, False, False)
            self.assertEqual(run.call_count, 1)

    def test_version_sync_inputs_select_ios_and_expire_its_pass(self):
        for path in ('package-lock.json', 'src/eigin_cli/Cargo.lock', 'src/eigin_relay/Cargo.lock',
                     'src/eigin_relay/Cargo.toml', 'src/eigin_cli/Cargo.toml'):
            with self.subTest(path=path):
                file = Path(path)
                file.parent.mkdir(parents=True, exist_ok=True)
                file.write_text('before')
                before = local_ci.fingerprint('ios', 'runner')
                file.write_text('after')
                self.assertIn('ios', selected({path}))
                self.assertNotEqual(before, local_ci.fingerprint('ios', 'runner'))

    def test_docs_only_cli_succeeds_without_external_runners(self):
        doc = Path('docs/src/introduction.md')
        doc.parent.mkdir(parents=True)
        doc.write_text('prose')
        result = subprocess.run([sys.executable, local_ci.__file__, '--base', 'HEAD'],
                                capture_output=True, text=True,
                                env={**os.environ, 'HOME': str(self.state.resolve())})
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('No local CI checks required.', result.stdout)

    def test_failure_logs_survive_disposable_checkout(self):
        self.source.write_text('change')
        scripts = Path('.buildkite/scripts')
        scripts.mkdir(parents=True)
        (scripts / 'run-linux-tests.sh').write_text('echo detail; echo reason >&2; exit 7')
        expected = local_ci.fingerprint('worktree', '', all_inputs=True)
        report = local_ci.RunReport(False)
        with patch.object(local_ci, 'identity', return_value='runner'), self.assertRaises(subprocess.CalledProcessError):
            local_ci.check_one('relay', 'test', self.state, False, False, expected, report)
        self.assertEqual((report.directory / 'relay.log').read_text(), 'detail\nreason\n')
        self.assertIn(str(report.directory / 'relay.log'), (report.directory / 'summary.log').read_text())

    def test_selection_and_snapshot_include_dirty_and_untracked_paths(self):
        renamed = Path('src/eigin_sdk/new')
        renamed.parent.mkdir(parents=True)
        self.source.rename(renamed)
        self.git('add', '-A')
        renamed.write_text('unstaged')
        Path('justfile').touch()
        Path('.env').write_text('private')
        self.assertEqual(changed('HEAD'), {str(self.source), str(renamed), 'justfile'})
        self.assertEqual(set(selected(changed('HEAD'))), set(local_ci.CHECKS))
        self.assertIsNone(changed('unavailable-target'))
        before = local_ci.fingerprint('worktree', '', all_inputs=True)
        Path('.ci').mkdir()
        Path('.ci/relay.pass').touch()
        self.assertEqual(local_ci.fingerprint('worktree', '', all_inputs=True), before)
        with tempfile.TemporaryDirectory() as temp:
            dest = Path(temp) / 'checkout'
            copy_checkout(dest)
            self.assertFalse((dest / self.source).exists())
            self.assertFalse((dest / '.env').exists())
            self.assertFalse((dest / '.ci').exists())
            self.assertEqual((dest / renamed).read_text(), 'unstaged')
            self.assertTrue((dest / 'justfile').is_file())

    def check(self, force=False):
        local_ci.check_one('relay', 'test', self.state, False, force)

    def test_reuses_only_matching_successful_inputs(self):
        with patch.object(local_ci, 'identity', return_value='runner') as identity, patch.object(local_ci, 'execute') as run:
            self.check()
            Path('README.md').touch()
            self.check()
            self.assertEqual(run.call_count, 1)
            self.source.write_text('changed')
            self.check()
            identity.return_value = 'new runner'
            self.check()
            (self.state / 'relay.pass').write_bytes(b'\xff')
            self.check()
            self.check(force=True)
            self.assertEqual(run.call_count, 5)

    def test_expensive_suites_reuse_passes_until_inputs_or_age_change(self):
        resolution = self.state / 'build/ios/17C529/workspace' / local_ci.RESOLUTION
        def run_suite(check, *_):
            if check == 'ios':
                resolution.parent.mkdir(parents=True, exist_ok=True)
                resolution.write_text('resolved packages')

        for check in ('sdk', 'ios'):
            record = self.state / (check + '.pass')
            with self.subTest(check=check), patch.object(local_ci, 'identity', return_value='runner') as identity, \
                    patch.object(local_ci, 'select_xcode', return_value='Xcode 26.3 Build version 17C529'), \
                    patch.object(local_ci, 'execute', side_effect=run_suite) as run:
                def check_one(force=False):
                    local_ci.check_one(check, 'test', self.state, False, force)

                check_one()
                first_stamp = record.stat().st_mtime_ns
                Path('notes.md').touch()
                check_one()
                self.assertEqual(run.call_count, 1)
                self.assertEqual(record.stat().st_mtime_ns, first_stamp)
                os.utime(record, (1, 1))
                check_one()
                check_one(force=True)
                identity.return_value = 'changed toolchain'
                check_one()
                source = Path('src/eigin_sdk/lib.rs')
                source.parent.mkdir(parents=True, exist_ok=True)
                source.write_text(check)
                check_one()
                self.assertEqual(run.call_count, 5)
                if check == 'ios':
                    resolution.write_text('different dependency')
                    check_one()
                    resolution.unlink()
                    check_one()
                    self.assertEqual(run.call_count, 7)

    def test_failed_or_interrupted_force_run_invalidates_previous_pass(self):
        with patch.object(local_ci, 'identity', return_value='runner'), patch.object(local_ci, 'execute') as run:
            for failure in (KeyboardInterrupt(), subprocess.CalledProcessError(1, 'test')):
                self.check()
                run.side_effect = failure
                with self.assertRaises(type(failure)):
                    self.check(force=True)
                self.assertFalse((self.state / 'relay.pass').exists())
                run.side_effect = None

    def test_edits_during_execution_leave_no_cached_pass(self):
        with patch.object(local_ci, 'identity', return_value='runner'), patch.object(
                local_ci, 'execute', side_effect=lambda *_: self.source.write_text('edited during tests')):
            with self.assertRaisesRegex(ValueError, 'Inputs changed'):
                self.check()
        self.assertFalse((self.state / 'relay.pass').exists())
