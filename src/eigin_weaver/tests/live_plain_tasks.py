"""Engineer-facing task screens, independent of status output and local storage."""
import json
import time

from live_emphasis import StyledFrames
from pty_frames import Frames

PHONES = [(32, 10), (49, 13)]
RIGHT, LEFT, DOWN = b'\x1b[C', b'\x1b[D', b'\x1b[B'


class PlainTasks:
    def assert_plain(self, frame):
        compact = frame.replace(' ', '')
        for text in ['ownerunverified', 'Worker:Unbound', 'Noverifiedworker', 'Orchestrator·Unavailable',
                     'Owner:', 'rev1', 'Opentasknotices', 'Follow-up:', 'Deadline:', 'External·']:
            self.assertNotIn(text, compact)

    def test_plain_task_next_and_decision(self):
        self.record('review', deadline='2099-01-02T03:04:05Z')
        self.record('choice', event='Daniel decision: Which day?')
        before = self.cli('status')
        for size in PHONES:
            self.task_screen(size, '> 1 review', '2 choice NEEDS INPUT')
            self.assert_plain(''.join(self.screen.current))
            self.screen.wait(('Next: Verify restart',))
            self.assert_plain(self.task_key(RIGHT, 'review · Waiting', 'Next: Verify restart', 'Waiting for: ready'))
            self.task_key(LEFT, '> 1 review')
            self.assert_plain(self.task_key(DOWN, '> 2 choice', 'Open Inbox to reply'))
            self.assert_plain(self.task_key(RIGHT, 'NEEDS INPUT: Which day?', 'i Open in Inbox'))
            self.finish()
        self.assertEqual(self.cli('status'), before)
        self.assertEqual(self.replies('read'), [])

    def test_plain_task_uncertainty_and_review(self):
        self.record('send', '--unknown-delivery', event='Daniel decision: Secret?')
        self.record('review', event='ready')
        self.command(self.binary, 'check', '--event', 'review:1:ready')
        before = self.cli('status')
        for size in PHONES:
            self.task_screen(size, 'Check send', 'Check before resending')
            frame = self.task_key(RIGHT, 'Delivery is unclear', 'Check before resending')
            self.assert_plain(frame)
            for hidden in ['Secret?', 'Open in Inbox', 'Verify restart']:
                self.assertNotIn(hidden.replace(' ', ''), frame.replace(' ', ''))
            self.task_key(LEFT, '> 1 send')
            self.task_key(DOWN, '> 2 review')
            self.assert_plain(self.task_key(RIGHT, 'Review the update', 'Next: Verify restart'))
            self.finish()
        self.assertEqual(self.cli('status'), before)

    def test_plain_task_held_warning(self):
        self.record('choice', '--hold', 'Needs input: Original?', '--unknown-delivery')
        self.record('pause', '--hold', 'Maintenance', '--unknown-delivery')
        self.record('normal', '--hold', 'Maintenance')
        self.record('answer', '--hold', 'Needs input: Safe question?')
        before = self.cli('status')
        for size in PHONES:
            self.start(*size)
            self.screen = StyledFrames(self.master, size)
            self.screen.wait(('> 1 choice', 'Check before resending', 'i Inbox (1)'))
            self.task_key(DOWN * 2, '> 3 normal Paused', '4 answer Needs input')
            self.check_held_warning('1 choice')
            self.check_held_warning('2 pause')
            self.task_key(b'i', 'Inbox (1)', 'Safe question?', 'Task 4')
            self.task_key(RIGHT, 'Safe question?', 'r Reply')
            self.finish()
        self.assertEqual(self.cli('status'), before)
        self.assertEqual(self.replies('read'), [])

    def check_held_warning(self, task):
        row, = [i for i, line in enumerate(self.screen.current) if task in line]
        line = self.screen.current[row]
        self.assertNotIn('>', line)
        self.assertIn('Held · Check send', line)
        self.assert_style_at(row, 'Check send')
        self.task_key(task[0].encode(), 'Delivery is unclear', 'Check before resending')
        frame = self.task_key(b'ir\r', 'Held · Check send', 'Delivery is unclear')
        for hidden in ['r Reply', 'Open in Inbox', 'Enter save', 'Original?', 'Needs input']:
            self.assertNotIn(hidden, frame)
        self.task_key(LEFT, 'i Inbox (1)')

    def assert_style_at(self, row, warning):
        col = self.screen.current[row].index(warning)
        for offset, char in enumerate(warning):
            if char != ' ':
                self.assertEqual(self.screen.attributes[row, col + offset], {1})

    def test_plain_task_wake_problems(self):
        self.record('review')
        path = self.home / 'activity'
        scope = self.inspect_track()['scope']
        for size in PHONES:
            for status, age, line in [('active', 0, 'Work in progress'), ('uncertain', 0, 'Check before resending'),
                                      ('active', 25, 'Activity pending')]:
                path.write_text(json.dumps(dict(scope=scope, at=time.time()-age, status=status, seconds=0)))
                path.chmod(0o600)
                self.start(*size, '--heartbeat', str(path))
                self.screen = Frames(self.master, size)
                self.assert_plain(self.screen.wait((line, '> 1 review')))
                self.finish()
