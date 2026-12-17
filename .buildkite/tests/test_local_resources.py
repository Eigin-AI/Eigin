"""Exercise the shared queue with real processes and disposable caches."""

import os
import signal
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import patch

SCRIPTS = Path(__file__).resolve().parents[1] / 'scripts'
sys.path.insert(0, str(SCRIPTS))
import local_resources as resources


class StorageTests(unittest.TestCase):
    def setUp(self):
        home = self.enterContext(tempfile.TemporaryDirectory())
        self.enterContext(patch.dict(os.environ, HOME=home, EIGIN_CI_CACHE_GIB='1', EIGIN_CI_RESERVE_GIB='1'))
        self.builds = resources.root() / 'build'
        self.builds.mkdir(parents=True)

    def test_oldest_first_then_oversize_and_symlink_safety(self):
        outside = resources.root() / 'unrelated'
        outside.mkdir()
        (self.builds / 'link').symlink_to(outside)
        for age, name in enumerate(('relay', 'sdk', 'ios')):
            path = self.builds / name
            path.mkdir()
            os.utime(path, (age, age))
        with patch.object(resources.subprocess, 'check_output', return_value=b'524288 cache'):
            resources.trim()
            self.assertFalse((self.builds / 'relay').exists())
            self.assertTrue((self.builds / 'sdk').exists())
            self.assertTrue((self.builds / 'ios').exists())
        with patch.object(resources.subprocess, 'check_output', return_value=b'2097152 cache'):
            resources.trim()
        self.assertEqual(list(self.builds.iterdir()), [self.builds / 'link'])
        self.assertTrue(outside.is_dir())

    def test_reserve_shortfall_stops_before_checkout(self):
        with patch.object(resources.shutil, 'disk_usage') as usage:
            usage.return_value.free = resources.GIB // 2
            with self.assertRaisesRegex(resources.SpaceError, '512 MiB'):
                with resources.snapshot(self.builds / 'relay'):
                    self.fail('started a check without free space')

    def test_invalid_budget_preserves_cache(self):
        cache = self.builds / 'relay'
        cache.mkdir()
        with patch.dict(os.environ, EIGIN_CI_CACHE_GIB='-1'):
            with self.assertRaisesRegex(ValueError, 'EIGIN_CI_CACHE_GIB'):
                with resources.slot(False):
                    self.fail('accepted invalid budget')
        self.assertTrue(cache.exists())


# A surviving worker makes the next exclusive mkdir fail.
WORKER = '''
from pathlib import Path
import os, time
root = Path.home()
active = root / 'active'
active.mkdir()
try:
    (root / f"started-{os.environ['CALLER']}").touch()
    while not (root / 'release').exists():
        time.sleep(0.02)
    time.sleep(0.05)
finally:
    active.rmdir()
'''


class QueueTests(unittest.TestCase):
    def setUp(self):
        self.home = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.callers = []
        self.addCleanup(self.stop_callers)

    def stop_callers(self):
        (self.home / 'release').touch()
        for process in self.callers:
            if process.poll() is None:
                process.terminate()
            process.wait(timeout=10)

    def start(self, index, *flags, worker=WORKER):
        worktree = self.home / str(index)
        (worktree / '.buildkite/scripts').mkdir(parents=True)
        (worktree / '.buildkite/scripts/check-versions.py').write_text(worker)
        (worktree / '.gitignore').write_text('.ci/\nlogs/\n')
        for args in (['init', '-q'], ['add', '.'], ['-c', 'user.name=CI', '-c', 'user.email=ci@example.test',
                                                  'commit', '-qm', 'base']):
            subprocess.run(['git', *args], cwd=worktree, check=True)
        (worktree / 'LICENSES').mkdir()
        (worktree / 'LICENSES/input').touch()
        output = self.enterContext((self.home / f'log-{index}').open('w'))
        # Stub tool detection and the suite only; exercise the real CLI and snapshots.
        code = f'''import sys, runpy
sys.path.insert(0, {str(SCRIPTS)!r})
import local_native
local_native.native_identity = lambda check: 'fake'
runpy.run_module('local_ci', run_name='__main__')'''
        process = subprocess.Popen([sys.executable, '-c', code, '--base', 'HEAD', *flags], cwd=worktree,
                                   stdout=output, stderr=subprocess.STDOUT,
                                   env=dict(os.environ, HOME=str(self.home), CALLER=str(index), EIGIN_CI_RESERVE_GIB='1'))
        self.callers.append(process)
        return process

    def wait_for(self, condition):
        deadline = time.monotonic() + 10
        while not condition():
            if time.monotonic() > deadline:
                self.fail([p.read_text() for p in self.home.glob('log-*')])
            time.sleep(0.02)

    def test_five_requests_complete_without_overlapping_workers(self):
        callers = [self.start(i) for i in range(5)]
        self.wait_for(lambda: len(list(self.home.glob('started-*'))) == 1)
        (self.home / 'release').touch()
        for index, process in enumerate(callers):
            status = process.wait(timeout=15)
            log = (self.home / f'log-{index}').read_text()
            self.assertEqual(status, 0, log)
            self.assertIn('Queue time:', log)
            self.assertTrue((self.home / f'started-{index}').exists())

    def test_interrupt_during_spawn_stops_the_new_process(self):
        spawn = subprocess.Popen
        started = []

        def interrupt(*args, **kwargs):
            process = spawn(*args, **kwargs)
            started.append(process)
            signal.raise_signal(signal.SIGINT)
            return process

        with patch.object(subprocess, 'Popen', side_effect=interrupt), self.assertRaises(KeyboardInterrupt):
            resources.run_worker([sys.executable, '-c', 'import time; time.sleep(20)'],
                                 stderr=subprocess.DEVNULL)
        self.assertIsNotNone(started[0].poll())

    def test_repeated_interrupts_cannot_release_a_stubborn_worker(self):
        worker = """import os, signal, time
from pathlib import Path
signal.signal(signal.SIGINT, signal.SIG_IGN)
(Path.home() / 'pid').write_text(str(os.getpid()))
time.sleep(30)
"""
        first = self.start(0, worker=worker)
        pid_file = self.home / 'pid'
        self.wait_for(lambda: pid_file.exists() and pid_file.read_text())
        second = self.start(1)
        self.wait_for(lambda: 'Waiting for local CI' in (self.home / 'log-1').read_text())
        first.send_signal(signal.SIGINT)
        time.sleep(0.5)
        first.terminate()
        self.assertEqual(first.wait(timeout=10), 130)
        with self.assertRaises(ProcessLookupError):
            os.kill(int(pid_file.read_text()), 0)
        (self.home / 'release').touch()
        self.assertEqual(second.wait(timeout=10), 0)

    def test_cancellation_releases_slot(self):
        first = self.start(0)
        self.wait_for(lambda: (self.home / 'started-0').exists())
        others = [self.start(i) for i in range(1, 5)]
        self.wait_for(lambda: all('Waiting for local CI' in (self.home / f'log-{i}').read_text() for i in range(1, 5)))
        self.assertEqual(self.start(5, '--plan').wait(timeout=5), 0)
        self.assertFalse((self.home / '5/.ci').exists())
        waiter = others.pop()
        waiter.terminate()
        self.assertEqual(waiter.wait(timeout=5), 130)
        self.assertIsNone(first.poll())
        first.terminate()
        self.assertEqual(first.wait(timeout=10), 130)
        self.wait_for(lambda: len(list(self.home.glob('started-*'))) == 2)
        (self.home / 'release').touch()
        for index, process in enumerate(others, 1):
            self.assertEqual(process.wait(timeout=10), 0, (self.home / f'log-{index}').read_text())
            self.assertTrue((self.home / str(index) / '.ci/versions.pass').is_file())
        self.assertFalse((self.home / '0/.ci/versions.pass').exists())
