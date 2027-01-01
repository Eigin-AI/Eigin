"""Owner and attached views, with a disposable home and a read-only Herdr double."""
import fcntl
import json
import os
import secrets
import socket
from pathlib import Path
import subprocess as sp
import sys
import time
import threading
import unittest

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).parent))
import start_terminal as terminal
from start_coverage import AssignmentTests
from start_pending import PendingTests
from start_selected import SelectedTests


class ObservationFixture(terminal.Fixture):
    def setUp(self):
        super().setUp()
        self.directory = self.linked_workspace()
        self.bindings = self.directory / 'bindings.json'
        self.env['PATH'] = str(self.root) + ':/usr/bin:/bin'
        herdr = self.root / 'herdr'
        herdr.write_text('''#!/bin/sh
case "$*" in
  'agent list')
    echo "$PPID list" >> "$HOME/calls"
    if [ -p "$HOME/block" ]; then read -r line < "$HOME/block"; fi
    cat "$HOME/agents";;
  "pane read ${OPS_PANE:-ops} --source visible --lines 6 --raw")
    echo "$PPID editor" >> "$HOME/calls"
    if [ -f "$HOME/switch" ]; then mv "$HOME/switch" "$HOME/agents"; fi
    cat "$HOME/editor";;
  'agent get '*) exit 1;;
  *) echo unexpected >> "$HOME/calls"; exit 1;;
esac
''')
        herdr.chmod(0o700)
        self.ops = dict(pane='ops', terminal='original', session='private-ops')
        self.worker = dict(task='demo', pane='dev', terminal='other', session='private-worker')
        self.config = dict(repository=str(self.repo / '.git'), track=self.track,
                           ops=self.ops, tasks=[self.worker])
        self.save(self.config)
        self.agents()
        self.editor(' ' * 32)

    def save(self, data):
        self.bindings.write_text(json.dumps(data))
        self.bindings.chmod(0o600)

    def agents(self, worker='idle', session='private-worker', second=None):
        def row(pin, status, value):
            return dict(agent='pi', pane_id=pin['pane'], terminal_id=pin['terminal'],
                        cwd=str(self.repo), focused=True, agent_status=status,
                        agent_session=dict(agent='pi', kind='id', value=value))
        rows = [row(self.ops, 'idle', self.ops['session'])]
        if worker:
            rows.append(row(self.worker, worker, session))
            rows[-1]['cwd'] = str(self.link)
        if second:
            rows.append(row(self.second, second, self.second['session']))
        (self.root / 'agents').write_text(json.dumps(dict(result=dict(agents=rows))))

    def editor(self, text, path=None, model='(sub)', stage='Ops > Ops'):
        width = len(text) if text.isspace() else 32
        lines = ['─' * width, text, '─' * width, path or f'{self.repo} (main)', model, stage]
        (self.root / 'editor').write_text('\n'.join(lines))

    def workspace_files(self):
        return {p.name: p.read_bytes() for p in self.directory.iterdir() if p.is_file()}

    def silent_listener(self):
        lease = os.open(self.repo / '.git', os.O_RDONLY)
        self.addCleanup(os.close, lease)
        fcntl.flock(lease, fcntl.LOCK_EX | fcntl.LOCK_NB)
        self.runtime.mkdir(mode=0o700)
        legacy = socket.socket(socket.AF_UNIX)
        self.addCleanup(legacy.close)
        legacy.bind(str(self.endpoint))
        legacy.listen()
        listener = socket.socket(socket.AF_UNIX)
        listener.settimeout(4)
        listener.bind(str(self.runtime / 's2'))
        listener.listen()
        return listener


class Observation(ObservationFixture):
    def test_editor_evidence(self):
        blank = ' ' * 32
        for path in ('~/Repositories/eigin (main)', f'{self.repo}-copy (main)',
                     f'{self.repo} (main) (other)', f'{self.link} (main)',
                     f'{self.repo} (other) • Check project status',
                     '~/main/../main (main)', '~//main (main)', '~/main/ (main)'):
            with self.subTest(path=path):
                self.editor(blank, path)
                owner = self.launch(self.repo, options=['--observe'])
                self.assertNotIn(b'idle under', self.expect(owner, b'blocked'))
                view = self.launch(self.link, options=['--observe'])
                self.assertNotIn(b'idle under', self.expect(view, b'blocked'))
                self.reap(view)
                self.reap(owner)
        self.editor(blank)
        agents = json.loads((self.root / 'agents').read_text())
        ops = agents['result']['agents'][0]
        ops['agent_session']['value'] = 'replacement'
        (self.root / 'switch').write_text(json.dumps(agents))
        owner = self.launch(self.repo, options=['--observe'])
        self.assertNotIn(b'idle under', self.expect(owner, b'unavailable: check Herdr and pins'))
        self.assertFalse((self.root / 'switch').exists())
        calls = (self.root / 'calls').read_text().splitlines()
        probes = [line.split()[1] for line in calls if line.startswith(f'{owner.pid} ')]
        self.assertEqual(probes[:3], ['list', 'editor', 'list'])
        ops['agent_session']['value'] = self.ops['session']
        ops['permission_pending'] = True
        (self.root / 'agents').write_text(json.dumps(agents))
        self.assertNotIn(b'idle under', self.expect(owner, b'blocked'))
        self.agents()
        self.expect(owner, b'idle under 60s')

    def test_legacy_view(self):
        owner = self.launch(self.repo, True, ['--observe'])
        self.expect(owner, b'idle under 60s')
        with socket.socket(socket.AF_UNIX) as legacy:
            legacy.settimeout(4)
            legacy.connect(str(self.endpoint))
            with legacy.makefile('rb') as events:
                self.assertEqual(events.read(3), b'W1+')
                self.agents('working')
                self.expect(owner, b'worker working')
                os.write(owner.fd, b'q')
                self.assertEqual(events.read(1), b'!')
        self.exited(owner)

    def test_invalid_endpoints(self):
        with self.silent_listener():
            for path in [self.endpoint, self.runtime / 's2']:
                saved = path.rename(self.runtime / 'saved')
                try:
                    missing = self.launch(self.link)
                    self.assertNotEqual(missing.wait(timeout=2.5), 0)
                    self.assertNotIn(b'Weaver started', missing.stdout.read())
                    path.write_text('untouched')
                    rejected = self.launch(self.link)
                    self.assertNotEqual(rejected.wait(timeout=1), 0)
                    self.assertIn(b'Unsafe Weaver socket', rejected.stdout.read())
                    self.assertEqual(path.read_text(), 'untouched')
                finally:
                    saved.replace(path)

    def test_batched_status(self):
        with self.silent_listener() as listener:
            view = self.launch(self.link)
            with listener.accept()[0] as peer:
                now = int(time.time() * 1000)
                fresh = now.to_bytes(8, 'big')
                stale = (now - 10000).to_bytes(8, 'big')
                peer.sendall(b'W2i' + fresh + b'i' + fresh + b'x' + fresh + b'i' + fresh + b'm' + stale)
                self.expect(view, b'idle under 60s')
                self.assertNotIn(b'idle under', self.expect(view, b'unsafe'))
                self.expect(view, b'idle under 60s')
                self.assertNotIn(b'idle verified', self.expect(view, b'owner silent'))
                peer.sendall(b'!')
                self.exited(view)

    def test_silent_owner(self):
        # A silent socket keeps the lease without running a sender or suspending a process.
        with self.silent_listener() as listener:
            view = self.launch(self.link, True)
            with listener.accept()[0] as peer:
                peer.sendall(b'W2m' + int(time.time() * 1000).to_bytes(8, 'big') + b'+')
                self.expect(view, b'idle verified 60s+')
                self.expect(view, b'unavailable: owner silent', timeout=9)
                os.write(view.fd, b'q')
                self.exited(view)

    def test_cancel_read(self):
        fifo = self.root / 'block'
        os.mkfifo(fifo)
        owner = self.launch(self.repo, True, ['--observe'])
        deadline = time.monotonic() + 4
        while True:
            try:
                writer = os.open(fifo, os.O_WRONLY | os.O_NONBLOCK)
                break
            except OSError:
                if time.monotonic() > deadline:
                    self.fail('No outstanding agent read')
                time.sleep(.01)
        self.addCleanup(os.close, writer)
        os.write(owner.fd, b'q')
        self.assertEqual(owner.wait(timeout=.45), 0)
        with self.assertRaises(BrokenPipeError):
            os.write(writer, b'x')
        restarted = self.launch(self.repo, True)
        self.expect(restarted, b'Owner')
        os.write(restarted.fd, b'q')
        self.exited(restarted)

    def test_second_worker(self):
        sp.run([terminal.WEAVER, 'record', '--track', 'weaver', '--id', 'second',
                '--owner', 'Developer', '--next', 'Review', '--event', 'done',
                '--deadline', '2099-01-02T03:04:05Z'], cwd=self.repo, env=self.env, check=True)
        owner = self.launch(self.repo, True, ['--observe'])
        self.expect(owner, b'unavailable: check bindings')
        os.write(owner.fd, b'q')
        self.exited(owner)
        self.second = dict(task='second', pane='dev2', terminal='other2', session='second')
        self.save(dict(self.config, tasks=[self.worker, self.second]))
        owner = self.launch(self.repo, True, ['--observe'])
        self.expect(owner, b'unavailable: check Herdr and pins')
        self.agents(second='working')
        self.expect(owner, b'worker working')
        self.agents(second='idle')
        self.expect(owner, b'idle under 60s')
        os.write(owner.fd, b'q')
        self.exited(owner)

    def check_off(self, proc, size, role, action):
        screen = terminal.Frames(proc.fd, size)
        state = 'Native read-only · off' if size[0] >= 49 else 'Obs'
        screen.wait([role, action, state, 'off', 'demo'])
        footer = screen.current[-1].rstrip()
        self.assertIn(role, footer)
        self.assertIn(action, footer)
        self.assertIn(state, footer)
        self.assertTrue(footer.endswith(' off'))
        self.assertLessEqual(len(footer), size[0])
        self.assertIn('Outbox', screen.current[-2])
        self.assertIn('demo', ''.join(screen.current[:-2]))

    def test_off(self):
        for size in [(32, 7), (32, 10), (49, 13)]:
            owner = self.launch(self.repo, True, size=size)
            self.check_off(owner, size, 'Owner', 'Ctrl-C stops')
            view = self.launch(self.link, True, size=size)
            self.check_off(view, size, 'Attached', 'Ctrl-C detaches')
            logs = self.launch(self.link)
            self.expect(logs, 'Native observation · off · no sends'.encode())
            os.write(owner.fd, b'q')
            for proc in (owner, view, logs):
                self.exited(proc)
        headless = self.launch(self.repo)
        self.expect(headless, 'Native observation · off · no sends'.encode())
        self.endpoint.unlink()
        self.assertNotEqual(headless.wait(timeout=3), 0)

    def test_compact_dashboards(self):
        for size in [(32, 10), (49, 13)]:
            with self.subTest(size=size):
                self.agents()
                owner = self.launch(self.repo, True, ['--observe'], size)
                primary = terminal.Frames(owner.fd, size)
                idle = {32: 'workers idle <60s', 49: 'idle under 60s'}[size[0]]
                primary.wait(['Owner', idle, 'workers'])
                view = self.launch(self.link, True, size=size)
                attached = terminal.Frames(view.fd, size)
                for worker, status in [('idle', idle),
                                       (None, 'workers Herdr/pins'),
                                       ('working', 'worker working')]:
                    self.agents(worker)
                    for screen, role, action in [(primary, 'Owner', 'Ctrl-C stops Weaver'),
                                                 (attached, 'Attached', 'Ctrl-C detaches')]:
                        screen.wait([status])
                        self.assertIn(role, screen.current[-2])
                        self.assertIn(action, screen.current[-2])
                        self.assertIn('read-only', screen.current[-1].lower())
                        self.assertIn(status, screen.current[-1])
                        self.assertIn('demo', ''.join(screen.current[:-2]))
                        self.assertTrue(all(len(line) <= size[0] for line in screen.current))
                os.write(view.fd, b'q')
                self.exited(view)
                os.write(owner.fd, b'q')
                self.exited(owner)

    def test_transitions(self):
        override = self.root / 'view.json'
        override.write_text(json.dumps(dict(self.config, tasks=[])))
        override.chmod(0o600)
        self.agents('working')
        owner = self.launch(self.repo, True, ['--observe', '--bindings', override])
        logs = self.launch_after_owner(owner)
        # Keep draining the PTY while assertions read the attached log stream.
        def drain():
            try:
                while os.read(owner.fd, 65536):
                    pass
            except OSError:
                pass
        threading.Thread(target=drain, daemon=True).start()
        self.expect(logs, b'worker working')
        self.agents(None)
        self.expect(logs, b'unavailable: check Herdr and pins')
        self.editor('private-draft')
        self.agents()
        self.assertNotIn(b'private-', self.expect(logs, b'blocked'))
        self.agents(session='replacement')
        self.expect(logs, b'unavailable: check Herdr and pins')
        self.editor(' ' * 32)
        self.agents()
        self.expect(logs, b'idle under 60s')
        self.save(dict(self.config, tasks=[]))
        self.expect(logs, b'bindings changed; restart')
        os.write(owner.fd, b'q')
        self.exited(owner)
        self.exited(logs)

    def launch_after_owner(self, owner):
        self.expect(owner, b'Owner')
        return self.launch(self.link, options=['--observe'])

    def test_consent_and_coverage(self):
        owner = self.launch(self.repo, True)
        view = self.launch_after_owner(owner)
        self.expect(view, b'View attached')
        os.write(owner.fd, b'q')
        self.exited(owner)
        self.exited(view)
        for config in [dict(self.config, tasks=[]), dict(self.config, ops=None),
                       dict(self.config, repository=str(self.link)),
                       dict(self.config, tasks=[self.worker, self.worker]),
                       dict(self.config, tasks=[dict(self.worker, task='missing')]),
                       dict(self.config, tasks=[dict(self.ops, task='demo')])]:
            self.save(config)
            owner = self.launch(self.repo, True, ['--observe'])
            self.expect(owner, b'unavailable: check bindings')
            os.write(owner.fd, b'q')
            self.exited(owner)
        self.assertFalse((self.root / 'calls').exists())

    def test_private_defaults(self):
        self.bindings.unlink()
        for state in ['missing', 'public', 'symlink', 'duplicate']:
            if state == 'public':
                self.save(self.config)
                self.bindings.chmod(0o644)
            elif state == 'symlink':
                self.bindings.chmod(0o600)
                target = self.bindings.rename(self.root / 'private-pins')
                self.bindings.symlink_to(target)
            elif state == 'duplicate':
                self.bindings.unlink()
                self.bindings.write_text('{"ops":null,' + json.dumps(self.config)[1:])
                self.bindings.chmod(0o600)
            owner = self.launch(self.repo, True, ['--observe'])
            self.expect(owner, b'unavailable: check bindings')
            os.write(owner.fd, b'q')
            self.exited(owner)
        self.assertFalse((self.root / 'calls').exists())

    def test_uncertain(self):
        sp.run([terminal.WEAVER, 'record', '--track', 'weaver', '--id', 'delivery',
                '--owner', 'Ops', '--next', 'Read', '--event', 'done', '--unknown-delivery',
                '--deadline', '2099-01-02T03:04:05Z'], cwd=self.repo, env=self.env, check=True)
        owner = self.launch(self.repo, True, ['--observe'])
        self.expect(owner, b'Native read-only \xc2\xb7 unsafe')
        os.write(owner.fd, b'q')
        self.exited(owner)


class PortableOwner(ObservationFixture):
    checkout = 'project ' + secrets.token_hex(4)
    task = 'task-' + secrets.token_hex(4)
    abbreviated = False

    def setUp(self):
        super().setUp()
        self.git('-C', self.repo, 'symbolic-ref', 'HEAD', 'refs/heads/topic/editor')
        for pin in (self.ops, self.worker):
            for field in ('pane', 'terminal', 'session'):
                pin[field] = field + secrets.token_hex(6)
        self.env['OPS_PANE'] = self.ops['pane']
        self.worker['task'] = self.task
        self.save(self.config)
        self.agents(session=self.worker['session'])
        path = f'~/{self.repo.name}' if self.abbreviated else self.repo
        title = 'Review open tasks' if self.abbreviated else 'Check project status'
        usage = ('↑9k ↓201 R15k CH81% $1.034 5%/128k (auto)      (local) alt-model • high'
                 if self.abbreviated else
                 '↑42k ↓7k R101k CH96.4% $0.082 (sub) 18.6%/272k (auto)                  '
                 '(openai) gpt-6.3-astra • medium')
        progress = '3/8' if self.abbreviated else '2/4'
        self.editor(' ' * 154, f'{path} (topic/editor) • {title}', usage,
                    f'⚙️ Ops > Ops ✅ {progress}')
        self.assertFalse((self.repo / '.pi').exists())
        self.assertFalse((self.link / '.pi').exists())

    def test_elapsed_minute(self):
        before = self.workspace_files()
        start = time.monotonic()
        owner = self.launch(self.repo, options=['--observe'])
        self.expect(owner, b'idle under 60s')
        view = self.launch(self.link, True, ['--observe'])
        frames = terminal.Frames(view.fd, (100, 24))
        frames.wait(['Attached', 'Native read-only', 'idle under 60s'])
        if self.track != 'weaver':
            path = self.directory / 'state.json'
            missing = path.rename(self.directory / 'missing')
            self.expect(owner, b'check track state')
            start = time.monotonic()
            missing.rename(path)
            self.expect(owner, b'idle under 60s')
        output = self.expect(owner, b'idle verified 60s+', timeout=75)
        self.assertGreaterEqual(time.monotonic() - start, 60)
        self.assertNotIn(b'idle under', output)
        self.assertNotIn(b'private-', output)
        frames.wait(['Attached', 'idle verified 60s+'])
        calls = (self.root / 'calls').read_text().splitlines()
        self.assertEqual({line.split()[0] for line in calls}, {str(owner.pid)})
        self.assertGreater(calls.count(f'{owner.pid} editor'), 10)
        # Lose only the disposable endpoint; the headless owner must release its lease.
        self.endpoint.unlink()
        self.assertNotEqual(owner.wait(timeout=3), 0)
        self.exited(view)
        restarted = self.launch(self.link, True, ['--observe'])
        terminal.Frames(restarted.fd, (100, 24)).wait(['Owner', 'idle under 60s'])
        restarted.terminate()
        self.exited(restarted)
        self.assertEqual(self.workspace_files(), before)


class HomeOwner(PortableOwner):
    track = 'track-' + secrets.token_hex(4)
    checkout = 'other ' + secrets.token_hex(4)
    task = 'job-' + secrets.token_hex(4)
    abbreviated = True


class Selected(SelectedTests, ObservationFixture):
    def setUp(self):
        self.track = "track-" + secrets.token_hex(6)
        super().setUp()


class Assignments(PendingTests, AssignmentTests, ObservationFixture):
    pass


if __name__ == '__main__':
    unittest.main()
