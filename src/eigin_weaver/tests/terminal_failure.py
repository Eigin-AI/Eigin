"""Run the terminal guard in a child test process, away from the real terminal."""

import os
import pty
import subprocess
import sys
import termios


def check_restoration(mode):
    master, slave = pty.openpty()
    try:
        before = termios.tcgetattr(slave)
        subprocess.run([sys.argv[1], '--exact', 'live::tests::terminal_restores_on_error_and_unwind',
                        '--nocapture'], env={'WEAVER_TEST_TERMINAL_FAILURE': mode}, stdin=slave,
                       stdout=slave, stderr=slave, timeout=5, check=True)
        after = termios.tcgetattr(slave)
        # macOS can mark pending input when switching back to canonical mode.
        after[3] &= ~getattr(termios, 'PENDIN', 0)
        assert after == before, (mode, before, after)
        output = os.read(master, 8192)
        assert b'\x1b[?1049h' in output and b'\x1b[?1049l' in output, output
    finally:
        os.close(master)
        os.close(slave)


if __name__ == '__main__':
    for failure in ('error', 'panic'):
        check_restoration(failure)
