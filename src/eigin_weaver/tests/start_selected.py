"""Selected-track observation with disposable owners and linked views."""
import json
from start_coverage import AssignmentTests
from start_pending import PendingTests, history, save


class SelectedTests:
    cli = AssignmentTests.cli
    dispose = AssignmentTests.dispose
    preview = AssignmentTests.preview
    confirm = AssignmentTests.confirm
    question = PendingTests.question
    reply = PendingTests.reply
    prepare_question = PendingTests.prepare_question
    save_answer = PendingTests.save_answer
    queue = PendingTests.queue
    during_sample = AssignmentTests.during_sample
    test_mid_sample_replacement = AssignmentTests.test_mid_sample_replacement

    def test_independent_owners(self):
        other = type(self)('test_independent_owners')
        self.addCleanup(other.doCleanups)
        other.setUp()
        other.ops.update(pane='other-ops', terminal='different', session='other-session')
        other.env['OPS_PANE'] = other.ops['pane']
        for f in (self, other):
            f.save(f.config)
            f.agents('working')
            f.owner = f.launch(f.repo, options=['--observe'])
            f.expect(f.owner, b'worker working')
            f.view = f.launch(f.link)
            f.expect(f.view, b'worker working')
        for f in (self, other):
            f.agents('done')
            for proc in (f.owner, f.view):
                if b'review worker result' not in f.expect(proc, b'review pending'):
                    f.expect(proc, b'review worker result')
            f.agents()
            f.dispose(1, 'wait', '--next', 'Review', '--event', 'done',
                      '--deadline', '2099-01-02T03:04:05Z')
            for proc in (f.owner, f.view):
                f.expect(proc, b'worker rearmed')
                f.expect(proc, b'idle under 60s')
            f.confirm(f.preview('workers'))
            self.assertFalse((f.repo / '.pi').exists())
        tracks = self.repo / '.weaver/tracks'
        (tracks / other.track).mkdir()
        (tracks / other.track / 'README.md').write_bytes((tracks / self.track / 'README.md').read_bytes())
        for mismatch in (dict(self.config, repository=other.config['repository']),
                         dict(self.config, track=other.track),
                         dict(self.config, tasks=[dict(self.worker, task='missing')])):
            self.save(mismatch)
            self.preview('workers', ok=False)

    def test_missing_at_startup(self):
        path = self.directory / 'state.json'
        missing = path.rename(self.directory / 'missing')
        owner = self.launch(self.repo, options=['--observe'])
        self.expect(owner, b'check bindings')
        missing.rename(path)
        self.save(dict(self.config, tasks=[]))
        self.preview('solo', ok=False)
        self.save(self.config)
        self.confirm(self.preview('workers'))
        self.expect(owner, b'idle under 60s')

    def test_selection_recovery(self):
        path = self.directory / 'state.json'
        state = json.loads(path.read_text())
        track = self.repo / '.weaver/tracks' / self.track / 'README.md'
        alternative = track.parents[1] / 'another' / 'README.md'
        alternative.parent.mkdir()
        alternative.write_bytes(track.read_bytes())
        owner = self.during_sample(lambda: save(path, dict(state, track='another')))
        self.assertNotIn(b'idle', self.expect(owner, b'check track state'))
        save(path, state)
        self.expect(owner, b'idle under 60s')
        for change in (path.unlink,
                       lambda: track.write_text(alternative.read_text().replace('false', 'true'))):
            change()
            self.expect(owner, b'check track state')
            track.write_bytes(alternative.read_bytes())
            save(path, state)
            self.expect(owner, b'idle under 60s')

        receipt = self.preview('workers')
        save(path, dict(state, track='another'))
        self.save(dict(self.config, track='another'))
        self.confirm(receipt, ok=False)
        self.preview('workers', ok=False)

    def test_reply_during_sample(self):
        self.question()
        self.prepare_question()
        owner = self.during_sample(self.save_answer)
        self.assertNotIn(b'idle', self.expect(owner, b'blocked'))
        self.expect(owner, b'manual review only')

    def test_local_work(self):
        self.question()
        key = self.reply().encode()
        owner = self.launch(self.repo, options=['--observe'])
        self.expect(owner, b'blocked')
        self.assertIn(key, self.expect(owner, b'manual review only'))
        history(self, after=99)
        self.queue()
        pending = self.cli('pending')
        self.assertIn(key, pending)
        self.assertNotIn(b'Goals', pending)
        self.assertNotIn(b'before enrollment cutoff', pending)

    def test_held_and_uncertain(self):
        self.cli('record', '--track', self.track, '--id', 'paused', '--owner', 'Ops',
                 '--next', 'Wait', '--event', 'check', '--deadline', '2099-01-02T03:04:05Z',
                 '--hold', 'Paused')
        self.assertIn(b'hold', self.cli('pending'))
        owner = self.launch(self.repo, options=['--observe'])
        self.expect(owner, b'blocked')
        self.cli('record', '--track', self.track, '--id', 'delivery', '--owner', 'Ops',
                 '--next', 'Wait', '--event', 'check', '--deadline', '2099-01-02T03:04:05Z',
                 '--unknown-delivery')
        self.expect(owner, b'unsafe')
        self.assertIn(b'unknown delivery', self.cli('pending'))

    def test_deferred_follow(self):
        self.cli('record', '--track', self.track, '--id', 'self-host-585', '--owner', 'Ops',
                 '--next', 'Wait', '--event', 'Weaver Ops: next check',
                 '--deadline', '2020-01-02T03:04:05Z', '--attempts', '1')
        owner = self.launch(self.repo, options=['--observe'])
        self.expect(owner, b'blocked')
        output = self.cli('pending')
        self.assertIn(b'review overdue wait', output)
        self.assertIn(b'defer: manual review only', output)
        self.assertNotIn(b'First:', output)
