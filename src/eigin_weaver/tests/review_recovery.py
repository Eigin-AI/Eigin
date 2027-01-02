"""Exercise the elected owner and attached log view with isolated fake participants."""
import hashlib
import json
import os
from pathlib import Path
import select
import signal
import subprocess as sp
import sys
import tempfile
import time
import unittest

WEAVER = str(Path(sys.argv.pop()).resolve())
PREVIOUS = None
if '--previous' in sys.argv:
    index = sys.argv.index('--previous')
    PREVIOUS = str(Path(sys.argv.pop(index + 1)).resolve())
    sys.argv.pop(index)
DEADLINE = '2099-01-01T00:00:00Z'
RECORD = ['record', '--track', 'mobile', '--id', 'demo', '--owner', 'Dev', '--next', 'Review',
          '--event', 'ready', '--deadline', DEADLINE, '--attempts', '2']
REARM = ['wait', '--next', 'Continue', '--event', 'ready', '--deadline', DEADLINE]


class Recovery(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.repo = self.root / 'repo'
        self.env = dict(HOME=str(self.root), GIT_CONFIG_NOSYSTEM='1', PATH=f'{self.root}:/usr/bin:/bin')
        sp.run(['git', 'init', '-q', '-b', 'main', self.repo], cwd=self.root, env=self.env, check=True)
        track = self.repo / '.weaver/tracks/mobile'
        track.mkdir(parents=True)
        (track / 'README.md').write_text('---\narchived: false\nmilestones: []\n---\n')
        self.workspace = Path(self.cli('start', '--print-dir').strip())
        self.assertIn(self.root, self.workspace.parents)
        self.state = self.workspace / 'state.json'
        scope = hashlib.sha256(os.fsencode(self.repo / '.git')).hexdigest()
        runtime = Path('/tmp') / f'weaver-{os.geteuid()}-{scope}'
        self.assertFalse(runtime.exists())
        self.addCleanup(self.cleanup_runtime, runtime)
        fake = self.root / 'herdr'
        fake.write_text('''#!/bin/sh
case "$*" in
  'agent list')
    cat "$HOME/rows"
    if test -f "$HOME/after-list"; then mv "$HOME/after-list" "$HOME/rows"; fi
    echo sampled >> "$HOME/polls";;
  'pane read ops --source visible --lines 6 --raw')
    if test -f "$HOME/swap"; then mv "$HOME/swap" "$HOME/rows"; fi
    cat "$HOME/footer";;
  *) echo unexpected >> "$HOME/unexpected"; exit 1;;
esac
''')
        fake.chmod(0o700)
        edge = '─' * 40
        (self.root / 'footer').write_text(f'{edge}\n{" " * 40}\n{edge}\n{self.repo} (main)\n(model)\nOps > Ops\n')
        self.agents('idle')

    def cleanup_runtime(self, path):
        for name in ['s', 's2', 's3', 's4', 'c']:
            (path / name).unlink(missing_ok=True)
        if path.exists():
            path.rmdir()
        self.assertFalse((self.root / 'unexpected').exists())

    def cli(self, *args, ok=True):
        result = sp.run([WEAVER, *args], cwd=self.repo, env=self.env, capture_output=True,
                        timeout=5, text=True, stdin=sp.DEVNULL)
        self.assertEqual(result.returncode == 0, ok, result.stderr)
        return result.stdout

    def agents(self, status, worker='dev'):
        ops = dict(pane='ops', terminal='ops', session='ops')
        dev = dict(pane='dev', terminal='dev', session=worker)
        bindings = self.workspace / 'bindings.json'
        if not bindings.exists() or worker != 'dev':
            bindings.write_text(json.dumps(dict(repository=str(self.repo / '.git'), track='mobile',
                                                ops=ops, tasks=[dict(dev, task='demo')])))
            bindings.chmod(0o600)
        rows = [dict(pane_id=p['pane'], terminal_id=p['terminal'], agent='pi', cwd=str(self.repo),
                     agent_status=s, agent_session=dict(agent='pi', kind='id', value=p['session']),
                     focused=True, permission_pending=False) for p, s in [(ops, 'idle'), (dev, status)]]
        tmp = self.root / 'next'
        tmp.write_text(json.dumps(dict(result=dict(agents=rows))))
        tmp.replace(self.root / 'rows')

    def start(self, *options):
        proc = sp.Popen([WEAVER, 'start', '--headless', *options], cwd=self.repo, env=self.env,
                        stdin=sp.DEVNULL, stdout=sp.PIPE, stderr=sp.STDOUT)
        self.addCleanup(proc.stdout.close)
        self.addCleanup(self.stop, proc)
        proc.pending = b''
        return proc

    def stop(self, proc):
        if proc.poll() is None:
            proc.kill()
            proc.wait(timeout=5)

    def expect(self, proc, token):
        end = time.monotonic() + 9
        while token not in proc.pending:
            if not select.select([proc.stdout], [], [], max(0, end - time.monotonic()))[0]:
                break
            data = os.read(proc.stdout.fileno(), 8192)
            if not data:
                break
            proc.pending += data
        self.assertIn(token, proc.pending)
        prior, _, proc.pending = proc.pending.partition(token)
        return prior

    def pair(self, record=True):
        flags = ['--observe', '--record-reviews'] if record else ['--observe']
        owner = self.start(*flags)
        self.expect(owner, b'owner')
        view = self.start()
        self.expect(view, b'already running')
        return owner, view

    def wait_polls(self, n):
        polls = self.root / 'polls'
        target = polls.stat().st_size + n * len('sampled\n')
        end = time.monotonic() + 8
        while polls.stat().st_size < target:
            self.assertLess(time.monotonic(), end)
            time.sleep(.05)

    def test_observe_alone_never_creates_a_review(self):
        self.cli(*RECORD, '--recover-reviews')
        before = self.state.read_bytes()
        self.agents('working')
        pair = self.pair(record=False)
        for proc in pair:
            self.expect(proc, b'worker working')
        self.agents('done')
        for proc in pair:
            prior = self.expect(proc, b'reconcile worker review')
            self.assertNotIn(b'review worker result', prior)
        self.agents('idle')
        self.wait_polls(2)
        self.assertEqual(self.state.read_bytes(), before)

    def test_replacement_does_not_inherit_review(self):
        self.cli(*RECORD, '--recover-reviews')
        self.agents('working')
        pair = self.pair()
        self.expect(pair[0], b'worker working')
        self.agents('done')
        self.expect(pair[0], b'@1 review worker result')
        for proc in pair:
            self.stop(proc)
        saved = self.state.read_bytes()
        self.agents('idle', worker='new-session')
        pair = self.pair()
        for proc in pair:
            prior = self.expect(proc, b'@1 reconcile worker review')
            self.assertNotIn(b'review worker result', prior)
        self.assertEqual(self.state.read_bytes(), saved)
        self.cli('check', '--event', 'demo:1:ready')
        for proc in pair:
            self.expect(proc, b'@1 review saved notice')

    def test_idle_between_work_and_done_breaks_transition(self):
        self.cli(*RECORD, '--recover-reviews')
        self.agents('done')
        done = (self.root / 'rows').read_bytes()
        self.agents('working')
        pair = self.pair()
        self.expect(pair[0], b'worker working')
        (self.root / 'swap').write_bytes(done)
        self.agents('idle')
        for proc in pair:
            self.expect(proc, b'reconcile worker review')
        self.assertEqual(json.loads(self.state.read_bytes())['reviews']['observed'], [])

    def test_new_notice_before_owner_sees_disposition(self):
        self.cli(*RECORD, '--recover-reviews')
        self.agents('working')
        pair = self.pair()
        self.expect(pair[0], b'worker working')
        self.agents('done')
        for proc in pair:
            self.expect(proc, b'@1 review worker result')
        receipt = json.loads(self.state.read_bytes())['reviews']['observed'][0]['token']
        pair[0].send_signal(signal.SIGSTOP)
        try:
            self.cli('disposition', '--id', 'demo', '--revision', '1', '--evidence', 'checked',
                     '--receipt', receipt, *REARM)
            self.cli('check', '--event', 'demo:2:ready')
            self.agents('working')
        finally:
            pair[0].send_signal(signal.SIGCONT)
        for proc in pair:
            before = self.expect(proc, b'worker working')
            self.assertIn(b'worker rearmed', before)
            self.assertIn(b'@2 review saved notice', before)
        self.agents('done')
        for proc in pair:
            self.expect(proc, b'@2 review worker result')

    def test_coverage_only_finish_cannot_grant_idle(self):
        self.cli(*RECORD, '--recover-reviews')
        saved = self.state.read_bytes()
        pair = self.pair()
        for proc in pair:
            self.expect(proc, b'idle under 60s')
        idle = (self.root / 'rows').read_bytes()
        self.agents('done')
        (self.root / 'after-list').write_bytes(idle)
        sp.run([WEAVER, 'coverage', 'preview', '--workers'], cwd=self.repo, env=self.env,
               input=(self.workspace / 'bindings.json').read_bytes(), check=True,
               capture_output=True, timeout=10)
        for proc in pair:
            self.expect(proc, b'reconcile worker review')
        self.assertEqual(self.state.read_bytes(), saved)

    if PREVIOUS:
        def test_previous_reader_refuses_v4(self):
            self.cli(*RECORD, '--recover-reviews')
            saved = self.state.read_bytes()
            for args in [['status'], ['check', '--event', 'demo:1:ready']]:
                result = sp.run([PREVIOUS, *args], cwd=self.repo, env=self.env,
                                capture_output=True, timeout=5, stdin=sp.DEVNULL)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(b'invalid Weaver snapshot', result.stderr)
                self.assertEqual(self.state.read_bytes(), saved)

    def test_explicit_opt_in(self):
        self.cli(*RECORD)
        self.cli('hold', '--id', 'demo', '--revision', '1', '--reason', 'pause')
        self.cli('release', '--id', 'demo', '--revision', '2')
        self.assertEqual(json.loads(self.state.read_bytes())['version'], 3)
        before = self.state.read_bytes()
        another = ['other' if arg == 'demo' else arg for arg in RECORD]
        self.cli(*another, '--recover-reviews', ok=False)
        self.cli('start', '--headless', '--observe', '--record-reviews', ok=False)
        self.assertEqual(self.state.read_bytes(), before)

    def test_shown_review_survives_kill_and_stop(self):
        self.cli(*RECORD, '--recover-reviews')
        self.assertEqual(json.loads(self.state.read_bytes())['version'], 4)
        self.cli('start', '--headless', '--record-reviews', ok=False)
        self.agents('working')
        pair = self.pair()
        for proc in pair:
            self.expect(proc, b'worker working')
        self.agents('done')
        for proc in pair:
            self.expect(proc, b'@1 review worker result')
        saved = self.state.read_bytes()
        receipt = json.loads(saved)['reviews']['observed'][0]['token']
        self.assertIn(receipt, self.cli('status'))
        self.cli('hold', '--id', 'demo', '--revision', '1', '--reason', 'pause', ok=False)
        self.assertIsNone(json.loads(saved)['duties'][0]['progress']['pending'])
        self.agents('idle')
        self.wait_polls(2)
        self.stop(pair[0])
        self.stop(pair[1])
        pair = self.pair(record=False)
        for proc in pair:
            self.expect(proc, b'@1 review worker result')
        self.cli('start', '--headless', '--observe', '--record-reviews', ok=False)
        self.assertEqual(self.state.read_bytes(), saved)
        pair[0].terminate()
        self.assertEqual(pair[0].wait(timeout=5), 0)
        self.stop(pair[1])
        self.agents('done')
        pair = self.pair()
        for proc in pair:
            self.expect(proc, b'@1 review worker result')
        self.cli('check', '--event', 'demo:1:ready')
        decision = ['disposition', '--id', 'demo', '--revision', '1', '--evidence', 'inspected']
        self.cli(*decision, *REARM, ok=False)
        self.cli(*decision, '--receipt', receipt, *REARM, ok=False)
        self.cli(*decision, '--receipt', receipt, '--also-notice', *REARM)
        self.cli(*decision, '--receipt', receipt, '--also-notice', *REARM, ok=False)
        for proc in pair:
            self.expect(proc, b'worker rearmed')
            self.assertNotIn(b'@2', self.expect(proc, b'reconcile worker review'))
        self.stop(pair[0])
        self.stop(pair[1])
        pair = self.pair()
        for proc in pair:
            self.assertNotIn(b'@2', self.expect(proc, b'reconcile worker review'))
        self.assertEqual(json.loads(self.state.read_bytes())['reviews']['observed'], [])
        self.agents('working')
        self.wait_polls(1)
        self.agents('done')
        for proc in pair:
            self.expect(proc, b'@2 review worker result')
        fresh = json.loads(self.state.read_bytes())['reviews']['observed'][0]['token']
        self.assertNotEqual(fresh, receipt)
        decision = ['disposition', '--id', 'demo', '--revision', '2', '--evidence', 'checked']
        self.cli(*decision, '--receipt', receipt, 'complete', ok=False)
        self.cli(*decision, '--receipt', fresh, 'complete')
        self.assertNotIn('receipt:', self.cli('status'))


if __name__ == '__main__':
    unittest.main()
