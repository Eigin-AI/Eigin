"""Exercise assignment changes against the disposable observation owner."""
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import os
import socket
import subprocess as sp
import time

import start_terminal as terminal


class AssignmentTests:
    def cli(self, *args, data=b'', ok=True):
        result = sp.run([terminal.WEAVER, *args], input=data, capture_output=True,
                        cwd=self.link, env=self.env, timeout=10)
        self.assertNotIn(b'private-', result.stdout + result.stderr)
        self.assertEqual(result.returncode == 0, ok, result.stderr)
        return result.stdout

    def preview(self, mode, ok=True, data=None):
        return self.cli('coverage', 'preview', '--' + mode, ok=ok,
                        data=self.bindings.read_bytes() if data is None else data)

    def confirm(self, receipt, ok=True):
        return self.cli('coverage', 'confirm', data=receipt, ok=ok)

    def dispose(self, revision, *outcome):
        self.cli('check', '--event', f'demo:{revision}:done')
        self.cli('disposition', '--id', 'demo', '--revision', str(revision),
                 '--evidence', 'fixture decision', *outcome)

    def test_coverage_fences(self):
        owner = self.launch(self.repo, True)
        self.expect(owner, b'Owner')
        self.preview('workers', ok=False)
        os.write(owner.fd, b'q')
        self.exited(owner)
        owner = self.launch(self.repo, True, ['--observe'])
        self.expect(owner, b'idle under 60s')
        self.preview('solo', ok=False)
        swapped = dict(self.config, tasks=[dict(self.worker, session='replacement')])
        self.preview('workers', ok=False, data=json.dumps(swapped).encode())
        stale = self.preview('workers')
        self.save(swapped)
        self.agents(session='replacement')
        self.confirm(stale, ok=False)
        self.confirm(self.preview('workers'))
        self.save(dict(swapped, ops=dict(self.ops, session='replacement-ops')))
        self.preview('workers', ok=False)
        self.save(dict(self.config, tasks=[]))
        self.preview('solo', ok=False)
        self.save(swapped)
        stale = self.preview('workers')
        os.write(owner.fd, b'q')
        self.exited(owner)
        owner = self.launch(self.repo, True, ['--observe'])
        self.expect(owner, b'idle under 60s')
        self.confirm(stale, ok=False)
        os.write(owner.fd, b'q')
        self.exited(owner)

    def test_human_blocker(self):
        self.cli('record', '--track', 'weaver', '--id', 'self-host-585', '--owner', 'Ops',
                 '--next', 'Check', '--event', 'Daniel decision: What next?',
                 '--deadline', '2099-01-02T03:04:05Z', '--attempts', '0')
        owner = self.launch(self.repo, options=['--observe'])
        self.expect(owner, b'idle under 60s')
        block = json.loads(self.cli('heartbeat', 'block', '--revision', '1',
                                    '--question', 'What next?', '--why', 'No scope',
                                    '--recommend', 'Stop', '--resume', 'Choose scope'))
        self.expect(owner, b'human blocker unresolved')
        self.cli('heartbeat', 'release', '--id', block['blocker'])
        self.expect(owner, b'idle under 60s')
        receipt = self.preview('workers')
        self.cli('check', '--event', 'self-host-585:1:Daniel decision: What next?')
        self.cli('disposition', '--id', 'self-host-585', '--revision', '1',
                 '--evidence', 'answered', 'wait', '--next', 'Check',
                 '--event', 'Weaver Ops: next check', '--deadline', '2099-01-02T03:04:05Z')
        self.agents('working')
        self.expect(owner, b'worker working')
        self.confirm(receipt)
        owner.terminate()
        self.exited(owner)

    def test_stale_detail_socket(self):
        with self.silent_listener() as listener:
            with socket.socket(socket.AF_UNIX) as stale:
                stale.bind(str(self.runtime / 's3'))
            view = self.launch(self.link)
            with listener.accept()[0] as peer:
                peer.sendall(b'W2b' + int(time.time() * 1000).to_bytes(8, 'big'))
                self.expect(view, b'blocked')
                peer.sendall(b'!')
                self.exited(view)

    def during_sample(self, change):
        fifo = self.root / 'block'
        os.mkfifo(fifo)
        owner = self.launch(self.repo, options=['--observe'])
        self.expect(owner, b'checking')
        deadline = time.monotonic() + 4
        while time.monotonic() < deadline:
            try:
                writer = os.open(fifo, os.O_WRONLY | os.O_NONBLOCK)
                break
            except OSError:
                time.sleep(.01)
        else:
            self.fail('Missing sampler')
        with os.fdopen(writer, 'w') as pipe:
            change()
            fifo.unlink()
            pipe.write('continue\n')
        return owner

    def test_mid_sample_replacement(self):
        owner = self.during_sample(lambda: self.save(dict(self.config, tasks=[])))
        output = self.expect(owner, b'bindings changed')
        self.assertNotIn(b'idle', output)
        self.assertNotIn('editor', (self.root / 'calls').read_text())
        owner.terminate()
        self.exited(owner)

    def test_control_stream(self):
        owner = self.launch(self.repo, options=['--observe'])
        self.expect(owner, b'idle under 60s')
        with socket.socket(socket.AF_UNIX) as stalled:
            stalled.settimeout(3)
            stalled.connect(str(self.runtime / 'c'))
            stalled.sendall(b'w')
            self.assertEqual(stalled.recv(1), b'')
        with socket.socket(socket.AF_UNIX) as split:
            split.settimeout(3)
            split.connect(str(self.runtime / 'c'))
            split.sendall(b'w')
            time.sleep(.06)
            split.sendall(hashlib.sha256(self.bindings.read_bytes()).digest())
            with split.makefile('rb') as reply:
                self.confirm(reply.read(32).hex().encode())
        owner.terminate()
        self.exited(owner)

    def test_preview_observations(self):
        owner = self.launch(self.repo, options=['--observe'])
        self.expect(owner, b'idle under 60s')
        receipt = self.preview('workers')
        self.agents(session='replacement')
        self.expect(owner, b'check Herdr and pins')
        self.agents()
        self.confirm(receipt, ok=False)
        self.expect(owner, b'idle under 60s')
        self.agents('done')
        self.preview('workers')
        self.agents()
        self.expect(owner, b'review pending')
        self.save(dict(self.config, titles={'demo': 'Updated'}))
        self.expect(owner, b'bindings changed')
        self.dispose(1, 'wait', '--next', 'Review', '--event', 'done',
                     '--deadline', '2099-01-02T03:04:05Z')
        stale = self.preview('workers')
        self.dispose(2, 'complete')
        self.confirm(stale, ok=False)
        self.save(dict(self.config, tasks=[]))
        self.confirm(self.preview('solo'))
        self.expect(owner, b'solo')
        owner.terminate()
        self.exited(owner)

    def test_solo_preview_gap(self):
        self.save(dict(self.config, tasks=[]))
        owner = self.launch(self.repo, options=['--observe'])
        self.expect(owner, b'check bindings')
        receipt = self.preview('solo')
        header = self.repo / '.weaver/tracks/weaver/README.md'
        original = header.read_bytes()
        header.write_bytes(b'')
        self.expect(owner, b'check track state')
        header.write_bytes(original)
        self.confirm(receipt, ok=False)
        self.confirm(self.preview('solo'))
        self.expect(owner, b'solo')
        self.save(self.config)
        self.agents('done')
        self.preview('workers')
        self.agents()
        self.confirm(self.preview('workers'))
        self.expect(owner, b'review pending')
        view = self.launch(self.link, True, size=(32, 10))
        terminal.Frames(view.fd, (32, 10)).wait(['worker review due'])
        owner.terminate()
        self.exited(owner)
        self.exited(view)

    def test_rearm_under_blocker(self):
        self.cli('record', '--track', 'weaver', '--id', 'delivery', '--owner', 'Ops',
                 '--next', 'Review', '--unknown-delivery', '--event', 'check',
                 '--deadline', '2099-01-02T03:04:05Z')
        owner = self.launch(self.repo, options=['--observe'])
        self.expect(owner, b'unsafe')
        self.dispose(1, 'wait', '--next', 'Review', '--event', 'done',
                     '--deadline', '2099-01-02T03:04:05Z')
        self.expect(owner, b'worker rearmed')
        self.expect(owner, b'unsafe')
        self.dispose(2, 'complete')
        self.save(dict(self.config, tasks=[]))
        self.confirm(self.preview('solo'))
        self.expect(owner, 'solo · unsafe'.encode())
        owner.terminate()
        self.exited(owner)

    def test_unproven_completion(self):
        path, = self.root.rglob('state.json')
        state = json.loads(path.read_bytes())
        duty = state['duties'][0]
        duty['state'] = 'complete'
        path.write_text(json.dumps(state))
        owner = self.launch(self.repo, options=['--observe'])
        self.expect(owner, b'check bindings')
        self.save(dict(self.config, tasks=[]))
        self.preview('solo', ok=False)
        owner.terminate()
        self.exited(owner)

    def test_missing_and_skipped(self):
        owner = self.launch(self.repo, options=['--observe'])
        self.expect(owner, b'idle under 60s')
        path, = self.root.rglob('state.json')
        state = json.loads(path.read_bytes())
        self.save(dict(self.config, tasks=[]))
        missing = json.loads(path.read_bytes())
        missing['duties'][0]['id'] = 'another'
        path.write_text(json.dumps(missing))
        self.preview('solo', ok=False)
        duty = state['duties'][0]
        duty['state'] = 'complete'
        duty['progress'].update(revision=3, last=dict(revision=2, reason='skipped'))
        path.write_text(json.dumps(state))
        self.preview('solo', ok=False)
        owner.terminate()
        self.exited(owner)

    def test_assignment_cycle(self):
        self.assignment_cycle(False)

    def test_assignment_minute(self):
        self.assignment_cycle(True)

    def assignment_cycle(self, elapsed):
        solo = dict(self.config, tasks=[])
        self.save(solo)
        owner = self.launch(self.repo, options=['--observe'])
        self.expect(owner, b'check bindings')
        self.confirm(self.preview('solo'))
        self.expect(owner, b'solo')
        logs = self.launch(self.link)
        self.expect(logs, b'solo')
        view = self.launch(self.link, True)
        frames = terminal.Frames(view.fd, (100, 24))
        frames.wait(['Attached', 'solo'])
        self.save(self.config)
        self.agents('working')
        receipt = self.preview('workers')
        self.confirm(receipt)
        self.confirm(receipt, ok=False)
        self.expect(owner, b'worker working')
        frames.wait(['worker working'])
        self.agents()
        self.expect(owner, b'idle under 60s')
        self.agents('done')
        self.expect(owner, b'review pending')
        self.expect(logs, b'review pending')
        frames.wait(['review pending'])
        with socket.socket(socket.AF_UNIX) as legacy:
            legacy.settimeout(4)
            legacy.connect(str(self.runtime / 's2'))
            with legacy.makefile('rb') as stream:
                self.assertEqual(stream.read(3), b'W2b')
        self.agents()
        self.confirm(self.preview('workers'))
        frames.wait(['review pending'])
        self.dispose(1, 'wait', '--next', 'Review', '--event', 'done',
                     '--deadline', '2099-01-02T03:04:05Z')
        self.expect(owner, b'worker rearmed')
        self.expect(owner, b'idle under 60s')
        self.agents('done')
        self.expect(owner, b'review pending')
        self.dispose(2, 'complete')
        self.expect(owner, b'confirm coverage')
        self.save(solo)
        self.agents(None)
        receipt = self.preview('solo')
        if elapsed:
            self.verify_minute(owner, logs, frames, receipt)
        else:
            self.confirm(receipt)
            self.expect(owner, b'solo')
            frames.wait(['solo', 'idle under 60s'])
        owner.terminate()
        self.exited(owner)
        self.exited(view)
        self.exited(logs)

    def verify_minute(self, owner, logs, frames, receipt):
        with socket.socket(socket.AF_UNIX) as samples, ThreadPoolExecutor(3) as pool:
            samples.settimeout(8)
            samples.connect(str(self.runtime / 's3'))
            with samples.makefile('rb') as stream:
                self.assertEqual(stream.read(2), b'W3')
                views = [pool.submit(log_minute, self, proc) for proc in (owner, logs)]
                views.append(pool.submit(dashboard_minute, frames))
                self.confirm(receipt)
                start = first_solo_sample(stream)
                for view in views:
                    self.assertGreaterEqual(view.result() - start, 60)


def log_minute(fixture, proc):
    fixture.assertNotIn(b'private-', fixture.expect(proc, b'idle verified 60s+', timeout=75))
    return time.monotonic()


def dashboard_minute(frames):
    frames.wait(['solo', 'idle under 60s'])
    deadline = time.monotonic() + 75
    while time.monotonic() < deadline:
        frames.read(.05)
        if frames.matches(['solo', 'idle verified 60s+'], title=False):
            return time.monotonic()
    raise AssertionError('Missing dashboard minute')


def first_solo_sample(stream):
    while True:
        code = stream.read(1)
        if not code:
            raise AssertionError('Owner disconnected')
        if code in (b'+', b'-'):
            continue
        at = int.from_bytes(stream.read(8), 'big') / 1000
        if code == b'M':
            raise AssertionError('Premature minute')
        if code == b'S':
            # Convert the first fresh sample's wall timestamp to monotonic time.
            return time.monotonic() - (time.time() - at)
