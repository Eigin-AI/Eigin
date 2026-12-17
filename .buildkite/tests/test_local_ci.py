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
import local_native
import local_resources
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
        self.enterContext(patch.dict(os.environ, HOME=str(self.state.resolve()), EIGIN_CI_RESERVE_GIB='1'))
        local_resources.root().mkdir(parents=True)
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

    def test_native_relay_and_postgres_share_builds_but_require_live_tools(self):
        script = Path('.buildkite/scripts/check-linux.py')
        script.parent.mkdir(parents=True)
        script.with_name('linux-images.sh').write_text('POSTGRES_IMAGE=fake')
        script.write_text("""import os, sys
from pathlib import Path
assert os.environ['CARGO_BUILD_JOBS'] == '2'
marker = Path(os.environ['CARGO_TARGET_DIR']).parent / 'marker'
if sys.argv[1] == 'relay':
    marker.touch()
else:
    assert marker.exists()
    assert os.environ['DATABASE_URL'] == 'postgres://postgres:postgres@127.0.0.1:32123/postgres'
    assert os.environ['POOL_TEST_DATABASE_URL'] == os.environ['DATABASE_URL']
""")
        self.git('add', '.')
        self.git('-c', 'user.name=CI', '-c', 'user.email=ci@example.test', 'commit', '-qm', 'runner')
        self.source.write_text('change')
        bin_dir = self.state.resolve() / 'bin'
        bin_dir.mkdir()
        for cmd in ('git', 'bash', 'du'):
            (bin_dir / cmd).symlink_to(shutil.which(cmd))
        for cmd in ('docker', 'rustc'):
            tool = bin_dir / cmd
            tool.write_text('#!/bin/sh\necho "$@" >> "$HOME/calls"\necho 127.0.0.1:32123\n')
            tool.chmod(0o755)
        env = {**os.environ, 'PATH': str(bin_dir), 'EIGIN_CI_JOBS': '2'}

        def cli():
            return subprocess.run([sys.executable, local_ci.__file__, '--base', 'HEAD'],
                                  capture_output=True, text=True, env=env)

        first = cli()
        self.assertEqual(first.returncode, 0, first.stdout + first.stderr)
        self.assertIn('rm --force --volumes', (self.state / 'calls').read_text())
        self.assertFalse(Path('.ci/build').exists())
        self.assertIn('postgres: reused', cli().stdout)
        (bin_dir / 'docker').unlink()
        failed = cli()
        self.assertNotEqual(failed.returncode, 0)
        self.assertIn('docker info', failed.stdout)
        self.assertIn('Incomplete: postgres', failed.stdout)

    def test_postgres_cleanup_on_cancellation_and_removal_failure(self):
        scripts = Path('.buildkite/scripts')
        scripts.mkdir(parents=True)
        (scripts / 'linux-images.sh').write_text('POSTGRES_IMAGE=fake')
        docker = self.state.resolve() / 'docker'
        docker.write_text('''#!/bin/sh
case "$1" in
    port) echo 127.0.0.1:32123;;
    rm) echo "$@" >> "$HOME/cleanup"; exit "${REMOVE_STATUS:-0}";;
esac
''')
        docker.chmod(0o755)
        with patch.dict(os.environ, PATH=str(docker.parent) + os.pathsep + os.environ['PATH']), \
                open(os.devnull, 'wb') as output:
            with self.assertRaises(KeyboardInterrupt):
                with local_native.postgres(Path.cwd(), output):
                    raise KeyboardInterrupt
            self.assertIn('rm --force --volumes', (self.state / 'cleanup').read_text())
            os.environ['REMOVE_STATUS'] = '1'
            with self.assertRaisesRegex(SystemExit, 'Postgres cleanup failed'):
                with local_native.postgres(Path.cwd(), output):
                    pass

    def test_ci_regression_pass_depends_on_rust_and_rsync(self):
        rustc = self.state.resolve() / 'rustc'
        with patch.dict(os.environ, PATH=str(rustc.parent) + os.pathsep + os.environ['PATH']), \
                patch.object(local_ci, 'execute') as run:
            for version in ('one', 'one', 'two'):
                rustc.write_text(f'#!/bin/sh\necho {version}\n')
                rustc.chmod(0o755)
                local_ci.check_one('ci-tests', 'test', self.state, False, False)
            self.assertEqual(run.call_count, 2)
            (rustc.parent / 'rsync').symlink_to(rustc)
            local_ci.check_one('ci-tests', 'test', self.state, False, False)
            self.assertEqual(run.call_count, 3)

    def test_cached_ios_requires_rustup(self):
        with patch.object(local_ci.platform, 'system', return_value='Darwin'), \
                patch.object(local_ci, 'select_xcode', return_value='Xcode 26.3 Build version 17C529'), \
                patch.object(local_ci.subprocess, 'check_output', side_effect=['{"runtimes": []}', '0.61.0']*4), \
                patch.object(local_ci, 'validate_runtimes', return_value={}), \
                patch.object(local_ci, 'fingerprint', return_value='inputs'), \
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
        (scripts / 'check-linux.py').write_text('import sys; print("detail", flush=True); sys.exit("reason")')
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

    def test_ios_pass_survives_eviction_but_requires_verified_build_pins(self):
        pins = Path('src/eigin_ios/Package.resolved')
        pins.parent.mkdir(parents=True)
        pins.write_text('locked')
        cache = local_resources.root() / 'build/ios-test'

        def build(check, workspace, directory, log):
            resolution = directory / 'xcode' / local_ci.RESOLUTION
            resolution.parent.mkdir(parents=True)
            resolution.write_text('wrong' if invalid else 'locked')

        with patch.object(local_ci, 'identity', return_value='runner'), \
                patch.object(local_ci, 'build_path', return_value=cache), \
                patch.object(local_ci, 'run_native', side_effect=build) as run:
            expected = local_ci.fingerprint('worktree', '', all_inputs=True)
            invalid = True
            with self.assertRaisesRegex(ValueError, 'resolution differs'):
                local_ci.check_one('ios', 'test', self.state, False, False, expected)
            self.assertFalse((self.state / 'ios.pass').exists())
            shutil.rmtree(cache)
            invalid = False
            local_ci.check_one('ios', 'test', self.state, False, False, expected)
            shutil.rmtree(cache)
            local_ci.check_one('ios', 'test', self.state, False, False, expected)
            self.assertEqual(run.call_count, 2)

    def test_expensive_suites_reuse_passes_until_inputs_or_age_change(self):
        resolution = Path('src/eigin_ios/Package.resolved')
        resolution.parent.mkdir(parents=True)
        resolution.write_text('resolved packages')
        for check in ('sdk', 'ios'):
            record = self.state / (check + '.pass')
            with self.subTest(check=check), patch.object(local_ci, 'identity', return_value='runner') as identity, \
                    patch.object(local_ci, 'select_xcode', return_value='Xcode 26.3 Build version 17C529'), \
                    patch.object(local_ci, 'execute') as run:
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
