"""Read the Ratatui fixture's single-cell text frames without resizing the PTY."""
import os
import re
import select
import time


class Frames:
    def __init__(self, master, size):
        self.master = master
        self.pending = b''
        self.reset(size)

    def reset(self, size):
        width, height = size
        self.rows = [[' '] * width for _ in range(height)]
        self.current = None

    def apply(self, frame):
        # Ratatui writes changed runs at absolute row/column coordinates.
        if b'\x1b[2J' in frame:
            self.reset((len(self.rows[0]), len(self.rows)))
            frame = frame.rsplit(b'\x1b[2J', 1)[-1]
        frame = re.sub(rb'\x1b\[[0-9;]*m', b'', frame)
        for row, col, run in re.findall(rb'\x1b\[(\d+);(\d+)H([^\x1b]*)', frame):
            start = int(col) - 1
            value = run.decode()
            self.rows[int(row) - 1][start:start + len(value)] = value
        self.current = [''.join(row) for row in self.rows]

    def read(self, timeout):
        if not select.select([self.master], [], [], timeout)[0]:
            return
        self.pending += os.read(self.master, 65536)
        # Hide-cursor marks the end of each draw. Keep partial runs across reads.
        frames = self.pending.split(b'\x1b[?25l')
        self.pending = frames.pop()
        for frame in frames:
            self.apply(frame)

    def before_input(self):
        self.read(0)
        self.current = None

    def wait(self, words, title=False):
        end = time.monotonic() + 4
        while time.monotonic() < end:
            if self.current and self.matches(words, title):
                return ''.join(self.current)
            self.read(.1)
        raise AssertionError(f'Missing {words}: {self.current!r}')

    def matches(self, words, title):
        if title:
            return words[0] in self.current[0]
        text = ''.join(self.current).replace(' ', '')
        return all(word.replace(' ', '') in text for word in words)
