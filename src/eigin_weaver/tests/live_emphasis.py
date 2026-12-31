"""Check actual terminal attributes on the single-cell Tasks fixtures."""
import json
import re

from pty_frames import Frames


class StyledFrames(Frames):
    def reset(self, size):
        super().reset(size)
        self.attributes = {}
        self.style = set()

    def sgr(self, sequence):
        for value in sequence.split(b';'):
            self.attribute(int(value or 0))

    def attribute(self, code):
        resets = {0: (1, 2, 4), 22: (1, 2), 24: (4,), 39: (), 49: ()}
        if code in resets:
            self.style.difference_update(resets[code])
        elif code in (1, 2, 4):
            self.style.add(code)
        else:
            raise AssertionError(f'Unexpected color, background or effect: SGR {code}')

    def apply(self, frame):
        super().apply(frame)
        if b'\x1b[2J' in frame:
            frame = frame.rsplit(b'\x1b[2J', 1)[-1]
        # Absolute cursor positions and SGR transitions can split one text run.
        for args, command, run in re.findall(rb'\x1b\[([0-9;?]*)([a-zA-Z])([^\x1b]*)', frame):
            if command == b'H':
                row, col = (int(n) - 1 for n in args.split(b';'))
            elif command == b'm':
                self.sgr(args)
            for _ in run.decode():
                self.attributes[row, col] = self.style.copy()
                col += 1


class StyleChecks:
    def assert_style(self, word, expected):
        row, = [i for i, line in enumerate(self.screen.current) if word in line]
        col = self.screen.current[row].index(word)
        for offset, char in enumerate(word):
            if not char.isspace():
                self.assertEqual(self.screen.attributes[row, col + offset], expected, (word, row, col + offset))
        return row, col


class TaskEmphasis(StyleChecks):
    def emphasis_bindings(self):
        pins = []
        for name, hint in [('build', 'Checking the layout before a very long review of the changes'),
                           ('sync', 'Reading /private/session.jsonl')]:
            session = dict(agent='pi', kind='id', value=f'session-{name}')
            info = dict(agent='pi', pane_id=name, terminal_id='term', agent_session=session,
                        agent_status='working', tokens=dict(weaver_activity=hint, summary='Private summary'))
            (self.home / name).write_text(json.dumps(info))
            pins.append(dict(task=name, pane=name, terminal='term', session=session['value']))
        self.fake_herdr('#!/bin/sh\n[ "$1 $2" = "agent get" ] || exit 1\ncat "$HOME/$3"\n')
        self.env.update(HERDR_ENV='1', PATH=f'{self.home}:/usr/bin:/bin')
        bindings = self.home / 'pins.json'
        titles = {'build': 'Build the full application for a very long title', 'sync': 'Sync changes'}
        bindings.write_text(json.dumps(dict(repository=str(self.repo / '.git'), track='weaver',
                                            tasks=pins, titles=titles)))
        return bindings

    def test_task_emphasis(self):
        for name in ['build', 'sync', 'later']:
            self.record(name, deadline='2099-01-02T03:04:05Z')
        self.record('choose', event='Daniel decision: Private question?')
        self.record('send', '--unknown-delivery')
        self.record('late')
        bindings = self.emphasis_bindings()
        for size in [(32, 10), (49, 13)]:
            self.start(*size, '--bindings', str(bindings))
            self.screen = StyledFrames(self.master, size)
            self.screen.wait(('Checking the layout', 'Sync changes Running', '5 send Check send'))
            self.check_emphasis(size)
            self.task_key(b'\x1b[B', '> 2 Sync changes')
            self.assert_style('Build the', {1})
            self.assert_style('Sync changes', {1, 4})
            self.assert_style('Checking the layout', {2})
            self.task_key(b'\x1b[B' * 2, '> 4 choose')
            self.assert_style('choose', {1, 4})
            self.assert_style('NEEDS INPUT', {1})
            self.task_key(b'\x1b[B' * 2, '> 6 late')
            self.assert_style('Overdue', {1})
            self.assert_style('Check send', {1})
            self.finish()

    def check_emphasis(self, size):
        self.assert_style('> 1', {1})
        row, column = self.assert_style('Build the', {1, 4})
        sync, _ = self.assert_style('Sync changes', {1})
        self.assert_style('Waiting', {2})
        self.assert_style('NEEDS INPUT', {1})
        self.assert_style('Check send', {1})
        self.check_running(row, size[0])
        self.check_running(sync, size[0])
        self.assertEqual(self.assert_style('Checking the layout', {2}), (row + 1, column))
        self.assertIn('…', self.screen.current[row])
        self.assertTrue(self.screen.current[row + 1].endswith('…'))
        self.check_private_hint(sync)

    def check_running(self, row, width):
        start = self.screen.current[row].index('Running')
        self.assertEqual(start + len('Running'), width)
        for i in range(start, width):
            self.assertEqual(self.screen.attributes[row, i], {2})

    def check_private_hint(self, row):
        lines = self.screen.current
        following = next(line for line in lines[row + 1:] if line.strip())
        self.assertIn('3 later', following)
        for hidden in ['Private', 'jsonl', 'session-', 'Reading']:
            self.assertNotIn(hidden, ''.join(lines))
