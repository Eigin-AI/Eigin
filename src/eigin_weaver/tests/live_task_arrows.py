"""Task navigation on complete frames at both phone sizes."""
import os

from pty_frames import Frames

RIGHT, LEFT, DOWN, UP = (b'\x1b[' + key for key in (b'C', b'D', b'B', b'A'))


class TaskArrows:
    def task_screen(self, size, *words):
        self.start(*size)
        self.screen = Frames(self.master, size)
        self.screen.wait(words)

    def task_key(self, key, *words):
        self.screen.before_input()
        os.write(self.master, key)
        return self.screen.wait(words)

    def test_task_arrows_direct_and_back(self):
        self.record('first')
        self.record('second', event='Long wait ' * 35 + 'End of wait')
        self.record('third')
        state = next(self.home.rglob('state.json'))
        before = state.read_bytes()
        for size in [(32, 10), (49, 13)]:
            self.task_screen(size, '> 1 first')
            self.task_key(DOWN, '> 2 second')
            for key, back in [(RIGHT, LEFT), (b'\r', b'\x1b'), (b'2', LEFT)]:
                frame = self.task_key(key, 'second · Overdue', 'Next: Verify restart', '↑↓ scroll', '← Esc')
                self.assertNotIn('Viewdetails', frame.replace(' ', ''))
                self.task_key(DOWN * 16, 'End of wait')
                self.task_key(back, '> 2 second', '→', '↵', 'f Finished')
            self.task_key(UP, '> 1 first')
            self.finish()
            self.assertEqual(state.read_bytes(), before)

    def test_task_arrows_preserve_reply_editor_and_inbox_origin(self):
        self.record('first')
        self.record('choice', event='Daniel decision: Which day?')
        for size in [(32, 10), (49, 13)]:
            self.task_screen(size, '> 1 first')
            self.task_key(DOWN, '> 2 choice')
            self.task_key(RIGHT, 'Which day?', 'i Open in Inbox')
            self.task_key(b'i', 'r Reply')
            self.task_key(b'rMonday', 'Enter save', 'Monday')
            self.task_key(RIGHT + LEFT + UP + DOWN + b'!', 'Monday!', 'Enter save')
            self.task_key(b'\x1b', 'Draft kept')
            self.task_key(b'o', 'choice · Overdue', '← Esc')
            self.task_key(LEFT, '> 2 choice')
            self.task_key(b'i\r', 'r Reply')
            self.task_key(b'o', 'choice · Overdue', '← Esc')
            self.task_key(LEFT, 'r Reply', 'Which day?')
            self.task_key(b'r', 'Monday!', 'Enter save')
            self.task_key(b'\x1b', 'Draft kept')
            self.finish()
            self.assertEqual(self.replies('read'), [])

    def test_track_arrows_without_structured_plan(self):
        for size in [(32, 10), (49, 13)]:
            self.task_screen(size, '> Weaver')
            self.task_key(RIGHT, '> Goals & Plan')
            menu = self.task_key(RIGHT, '> Goal', 'Constraints', 'Strategy', 'Milestones')
            self.assertNotIn('Outline', menu)
            for entry in ['Goal', 'Constraints', 'Strategy', 'Milestones']:
                if entry != 'Goal':
                    self.task_key(DOWN, '> ' + entry)
                self.task_key(RIGHT, entry, 'No structured checkpoint')
                frame = self.task_key(b'pmay', entry, 'No structured checkpoint')
                for prose in ['First', 'Second', 'Restart', 'Keep the next action', 'Outline']:
                    self.assertNotIn(prose.replace(' ', ''), frame.replace(' ', ''))
                self.task_key(LEFT, '> ' + entry)
            self.task_key(LEFT, '> Goals & Plan')
            self.task_key(LEFT, '> Weaver')
            self.finish()
