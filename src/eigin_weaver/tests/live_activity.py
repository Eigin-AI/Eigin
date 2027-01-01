"""Tasks display gaps with disposable bindings and private samples."""
import json
import time
from pathlib import Path

from live_watch import publish
from pty_frames import Frames


PHONES = [(32, 10), (49, 13)]
OPS = 'Orchestrator · Pending'
GAP = 'Activity pending'


class ActivityCases:
    def activity_setup(self):
        self.record('review', '--unknown-delivery')
        self.scope = self.inspect_track()['scope']
        self.health = self.home / 'activity'
        self.pins = self.home / 'pins'
        self.result = self.home / 'result'
        self.fake_herdr('#!/bin/sh\n[ "$*" = "agent get ops" ] || exit 1\ncat "$HOME/result"\n')
        self.env.update(HERDR_ENV='1', PATH=f'{self.home}:/usr/bin:/bin')
        self.bind_ops('one')

    def bind_ops(self, session):
        ops = dict(pane='ops', terminal='term', session=session)
        publish(self.pins, dict(repository=str(self.repo / '.git'), track='weaver', tasks=[], ops=ops))

    def observe_ops(self, session, status='working'):
        identity = dict(agent='pi', kind='id', value=session)
        publish(self.result, dict(agent='pi', pane_id='ops', terminal_id='term', agent_session=identity,
                                  agent_status=status, tokens=dict(weaver_activity='Reading notes')))

    def sample_activity(self, status, age=0):
        publish(self.health, dict(scope=self.scope, at=time.time()-age, status=status, seconds=4))

    def start_activity(self, size):
        self.start(*size, '--bindings', str(self.pins), '--heartbeat', str(self.health))
        self.screen = Frames(self.master, size)
        self.screen.wait(('> 1 review',))
        self.assertIn(GAP, ''.join(self.screen.current))
        self.assertIn(OPS, ''.join(self.screen.current))
        self.pending_activity()

    def pending_activity(self):
        frame = self.screen.wait((OPS, GAP, 'Check send'))
        for label in ('Cannot check', 'Reading notes', 'Working', 'Idle for', 'Work in progress'):
            self.assertNotIn(label, frame)

    def test_default_activity_revalidates_on_restart(self):
        self.activity_setup()
        workspace = Path(self.cli('start', '--print-dir').decode().strip())
        self.health = workspace / 'heartbeat.json'
        self.pins = workspace / 'bindings.json'
        self.bind_ops('one')
        original = (workspace / 'state.json').read_bytes()
        for size in PHONES:
            self.observe_ops('replacement')
            self.sample_activity('idle', age=25)
            self.start(*size)
            self.screen = Frames(self.master, size)
            self.pending_activity()
            self.observe_ops('one')
            self.sample_activity('active')
            self.screen.wait(('Orchestrator · Working', 'Reading notes', 'Work in progress'))
            self.finish()
            self.assertEqual((workspace / 'state.json').read_bytes(), original)

    def test_activity_startup_gap_recovery_and_replacement(self):
        self.activity_setup()
        for size in PHONES:
            self.bind_ops('one')
            self.observe_ops('one')
            self.health.unlink(missing_ok=True)
            self.start_activity(size)
            self.sample_activity('active')
            self.screen.wait(('Orchestrator · Working', 'Reading notes', 'Work in progress'))
            self.sample_activity('idle', age=25)
            self.observe_ops('replacement')
            self.pending_activity()
            self.bind_ops('replacement')
            self.sample_activity('idle')
            self.screen.wait(('Orchestrator · Working', 'Idle for 4s'))
            self.bind_ops('three')
            self.sample_activity('unknown')
            self.pending_activity()
            self.observe_ops('three', 'blocked')
            self.sample_activity('safety')
            self.screen.wait(('Orchestrator · Blocked', 'Check delayed for safety'))
            self.finish()

    def test_activity_warnings_are_immediate(self):
        self.activity_setup()
        self.decision()
        for size in PHONES:
            self.bind_ops('one')
            self.sample_activity('unknown')
            self.start_activity(size)
            self.sample_activity('uncertain')
            self.screen.wait(('Check before resending', 'Check send'))
            publish(self.pins, {})
            publish(self.health, dict(scope='other', at=time.time(), status='active', seconds=0))
            self.screen.wait(('Cannot read activity settings', 'Cannot check activity'))
            self.sample_activity('active')
            self.screen.wait(('Work in progress',))
            self.health.chmod(0o644)
            self.screen.wait(('Cannot check activity',))
            self.sample_activity('unknown')
            self.cli(*self.block_args())
            self.screen.wait(('Blocked · Inbox', 'NEEDS INPUT', 'Check send'))
            self.cli('heartbeat', 'release', '--id', self.inspect_track()['blocker'])
            self.finish()
