"""Routine check-ins stay in the CLI while Tasks shows actionable work."""
import time

from live_task_arrows import DOWN, LEFT, RIGHT
from live_watch import publish
from pty_frames import Frames


PHONES = [(32, 10), (49, 13)]
TASK = 'self-host-585'
TIMER = 'Weaver Ops: next check'
QUESTION = 'Daniel decision: Which release?'
FUTURE = '2099-01-02T03:04:05Z'
PAST = '2020-01-02T03:04:05Z'


class RoutineCases:
    def change_wait(self, rev, event):
        self.cli('check', '--at', '2100-01-01T00:00:00Z')
        self.cli('disposition', '--id', TASK, '--revision', str(rev), '--evidence', 'Observed',
                 'wait', '--next', 'Review', '--event', event, '--deadline', FUTURE)

    def verify_timer_only(self):
        before = self.cli('status')
        self.assertIn(TIMER.encode(), before)
        for size in PHONES:
            self.task_screen(size, 'No open tasks', '> Goals & Plan', 'i Inbox (0)')
            self.assertNotIn(TASK, ''.join(self.screen.current))
            self.task_key(b'1', 'No open tasks')
            self.task_key(RIGHT, '> Goal', 'Constraints')
            self.task_key(LEFT, '> Goals & Plan')
            self.task_key(b'i', 'No questions waiting')
            self.task_key(LEFT, 'No open tasks')
            self.finish()
        self.assertEqual(self.cli('status'), before)

    def test_routine_wait_overdue_deadline_and_event(self):
        self.record(TASK, '--attempts', '2', event=TIMER, deadline=PAST)
        self.assertIn(b'State: overdue', self.cli('status'))
        self.verify_timer_only()
        self.cli('check', '--ops', 'idle')
        self.assertIn(b'Pending: Deadline', self.cli('status'))
        self.verify_timer_only()
        self.change_wait(1, TIMER)
        self.verify_timer_only()
        self.cli('check', '--event', f'{TASK}:2:{TIMER}')
        for size in PHONES:
            self.task_screen(size, '> 1 self-host-585 Review', 'Review the update')
            self.task_key(RIGHT, 'Review the update')
            self.finish()

    def test_routine_decision_and_stale_draft(self):
        self.record(TASK, '--attempts', '0', event=TIMER)
        for i, size in enumerate(PHONES):
            rev = 1 + 2 * i
            self.task_screen(size, 'No open tasks')
            self.change_wait(rev, QUESTION)
            self.screen.wait(('> 1 self-host-585 NEEDS INPUT', 'i Inbox (1)'))
            self.task_key(RIGHT, 'Which release?', 'i Open in Inbox')
            self.task_key(b'i', 'r Reply')
            self.task_key(b'rFriday', 'Enter save', 'Friday')
            self.change_wait(rev + 1, TIMER)
            self.screen.wait(('Changed · draft kept', 'Friday'))
            self.task_key(b'\r', 'Changed · draft kept', 'Friday')
            self.task_key(b'\x1b', 'No open tasks', 'i Inbox (0)')
            self.task_key(b'd', 'read only', 'Friday', f'rev {rev + 1}')
            self.task_key(b'\x1b', 'No open tasks')
            self.assertEqual(self.replies('read'), [])
            self.finish()

    def test_routine_numbers_and_selection(self):
        self.record(TASK, event=TIMER)
        self.record('other', event=TIMER, deadline=FUTURE)
        self.record('second', deadline=FUTURE)
        for i, size in enumerate(PHONES):
            rev = 1 + 4 * i
            self.task_screen(size, '> 1 other Waiting', '2 second Waiting')
            self.task_key(DOWN, '> 2 second')
            self.change_wait(rev, QUESTION)
            self.screen.wait(('> 2 second', '3 self-host-585 NEEDS INPUT'))
            self.task_key(b'3', 'Which release?')
            self.change_wait(rev + 1, TIMER)
            self.screen.wait(('Weaver / Tasks', '1 other', '2 second', 'Inbox (0)'))
            self.task_key(b'3', 'Weaver / Tasks', '> Goals & Plan')
            self.task_key(DOWN, '> 1 other')
            self.task_key(b'1', 'other · Waiting')
            self.change_wait(rev + 2, QUESTION)
            self.screen.wait(('other · Waiting',))
            self.task_key(LEFT, '> 1 other', '3 self-host-585 NEEDS INPUT')
            self.change_wait(rev + 3, TIMER)
            self.screen.wait(('> 1 other', 'Inbox (0)'))
            self.task_key(DOWN + RIGHT, 'second · Waiting')
            self.finish()

    def visible_routine(self, label):
        for size in PHONES:
            self.task_screen(size, '> 1 self-host-585 ' + label)
            self.finish()

    def test_routine_near_match(self):
        self.record(TASK, event=TIMER + ' ')
        self.visible_routine('Overdue')

    def test_routine_other_owner(self):
        self.cli('record', '--track', 'weaver', '--id', TASK, '--owner', 'ops', '--next', 'Verify',
                 '--event', TIMER, '--deadline', FUTURE)
        self.visible_routine('Waiting')

    def test_routine_other_track(self):
        other = self.track.parent / 'zeta'
        other.mkdir()
        (other / 'README.md').write_text((self.track / 'README.md').read_text().replace('Weaver', 'Zeta'))
        self.cli('record', '--track', 'zeta', '--id', TASK, '--owner', 'Ops', '--next', 'Verify',
                 '--event', TIMER, '--deadline', FUTURE)
        self.visible_routine('Waiting')

    def test_routine_hold(self):
        self.record(TASK, '--hold', 'Maintenance', event=TIMER)
        self.visible_routine('Paused')

    def test_routine_uncertain(self):
        self.record(TASK, '--unknown-delivery', event=TIMER)
        self.visible_routine('Check send')

    def test_routine_track_warning(self):
        self.record(TASK, '--attempts', '0', event=TIMER)
        health = self.home / 'activity'
        scope = self.inspect_track()['scope']
        for size in PHONES:
            publish(health, dict(scope=scope, at=time.time(), status='uncertain', seconds=0))
            self.start(*size, '--heartbeat', str(health))
            self.screen = Frames(self.master, size)
            self.screen.wait(('No open tasks', 'Check before resending', '> Goals & Plan'))
            self.finish()

    def test_routine_worker_warnings(self):
        self.record(TASK, event=TIMER)
        self.fake_herdr('#!/bin/sh\n[ "$*" = "agent get pane" ] || exit 1\ncat "$HOME/result"\n')
        self.env.update(HERDR_ENV='1', PATH=f'{self.home}:/usr/bin:/bin')
        pin = dict(task=TASK, pane='pane', terminal='term', session='session')
        bindings = self.home / 'pins'
        publish(bindings, dict(repository=str(self.repo / '.git'), track='weaver', tasks=[pin]))
        agent = dict(agent='pi', pane_id='pane', terminal_id='term',
                     agent_session=dict(agent='pi', kind='id', value='session'))
        for size in PHONES:
            publish(self.home / 'result', dict(agent, agent_status='blocked'))
            self.start(*size, '--bindings', str(bindings))
            self.screen = Frames(self.master, size)
            self.screen.wait(('1 self-host-585 Blocked',))
            publish(self.home / 'result', dict(agent, agent_status='idle'))
            self.screen.wait(('No open tasks',))
            publish(self.home / 'result', dict(agent, agent_status='done'))
            self.screen.wait(('1 self-host-585 Check work',))
            self.finish()
