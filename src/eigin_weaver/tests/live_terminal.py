"""Run the CLI under a private PTY. Never inherit a Herdr session or data root."""

import datetime
import fcntl
import json
import os
from pathlib import Path
import pty
import re
import select
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import time
import unittest

WEAVER = sys.argv.pop()
TRACK = """---
archived: false
milestones: [first, second]
---
# Weaver
**Goal:** Keep the next action visible even on a small screen.
| [First](milestones/first.md) | First purpose |
| [Second](milestones/second.md) | Second purpose |
"""


class LiveTerminal(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.home = Path(tmp.name).resolve()
        self.repo = self.home / 'repo'
        self.track = self.repo / '.weaver/tracks/weaver'
        milestones = self.track / 'milestones'
        milestones.mkdir(parents=True)
        (self.track / 'README.md').write_text(TRACK)
        (milestones / 'first.md').write_text('# Inspect alerts\n## Outcomes\n- [ ] See the status')
        (milestones / 'second.md').write_text('# Retain work\n## Outcomes\n- [x] Restart')
        self.env = dict(HOME=str(self.home), XDG_DATA_HOME=str(self.home / 'data'),
                        PATH='/usr/bin:/bin', TERM='xterm-256color', GIT_CONFIG_NOSYSTEM='1')
        self.command('git', 'init', '-q')
        self.master, self.slave = pty.openpty()
        self.addCleanup(os.close, self.master)
        self.addCleanup(os.close, self.slave)
        self.original = termios.tcgetattr(self.slave)

    def command(self, *args):
        subprocess.run(args, cwd=self.repo, env=self.env, check=True, capture_output=True)

    def record(self, name, *options, deadline='2020-01-02T03:04:05Z'):
        self.command(WEAVER, 'record', '--track', 'weaver', '--id', name, '--owner', 'Ops',
                     '--next', 'Verify restart', '--event', 'ready', '--deadline', deadline, *options)

    def start(self, width, height, *args):
        size = struct.pack('HHHH', height, width, 0, 0)
        fcntl.ioctl(self.slave, termios.TIOCSWINSZ, size)
        self.process = subprocess.Popen([WEAVER, 'live', *args], cwd=self.repo, env=self.env,
                                        stdin=self.slave, stdout=self.slave, stderr=self.slave)
        self.addCleanup(self.stop)

    def stop(self):
        if self.process.poll() is None:
            self.process.kill()
            self.process.wait()

    def expect(self, *words, timeout=4):
        # Ratatui emits only changed cells. Check newly drawn fragments between actions.
        deadline = time.monotonic() + timeout
        data = b''
        while time.monotonic() < deadline:
            if not select.select([self.master], [], [], 0.1)[0]:
                continue
            data += os.read(self.master, 65536)
            plain = re.sub(rb'\x1b\[[0-9;?]*[a-zA-Z]', b'', data).decode(errors='replace')
            if all(word.replace(' ', '') in plain.replace(' ', '') for word in words):
                return data
        self.fail(f'Missing {words}: {data[-600:]!r}')

    def finish(self, key=b'q'):
        if key:
            os.write(self.master, key)
        else:
            self.process.send_signal(signal.SIGTERM)
        self.assertEqual(self.process.wait(timeout=3), 0)
        self.assertEqual(termios.tcgetattr(self.slave), self.original)

    def test_noninteractive_rejection(self):
        result = subprocess.run([WEAVER, 'live'], cwd=self.repo, env=self.env, capture_output=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(b'interactive terminal', result.stderr)
        self.assertEqual(result.stdout, b'')

    def resize(self, width, height):
        size = struct.pack('HHHH', height, width, 0, 0)
        fcntl.ioctl(self.slave, termios.TIOCSWINSZ, size)
        self.process.send_signal(signal.SIGWINCH)

    def test_plan_navigation_survives_read_errors_and_resize(self):
        self.record('review')
        other = self.track.parent / 'zeta'
        other.mkdir()
        (other / 'README.md').write_text(TRACK.replace('Weaver', 'Zeta'))
        state = next(self.home.rglob('state.json'))
        saved = state.read_bytes()
        self.start(49, 13)
        self.expect('Overview')
        os.write(self.master, b't')
        self.expect('Zeta')
        os.write(self.master, b'\x1b[B\r')
        self.expect('No local task data')
        os.write(self.master, b't\x1b[A\r')
        self.expect('review')
        os.write(self.master, b'm')
        self.expect('Goals & Plan')
        os.write(self.master, b'm')
        self.expect('First')
        os.write(self.master, b'\r')
        self.expect('Outcomes')
        state.write_text('{')
        (self.track / 'README.md').write_text(TRACK.replace('first, second', 'second, first'))
        time.sleep(2.2)
        self.resize(32, 10)
        self.expect('Inspect alerts', 'See the status')
        state.write_bytes(saved)
        time.sleep(1.2)
        self.resize(120, 30)
        self.expect('Inspect alerts')
        (self.track / 'README.md').write_text(TRACK.replace('first, second', 'second'))
        self.expect('Second purpose')
        self.finish()

    def test_startup_creates_no_store(self):
        self.start(49, 13)
        self.expect('No local selection')
        self.finish()
        self.assertFalse(list(self.home.glob('**/Eigin/Weaver')))

    def test_recovery_keeps_shortcuts_and_narrow_status(self):
        self.record('review-' + 'long' * 12, '--hold', 'Needs input: retry or stop?')
        self.record('restart-' + 'long' * 12)
        self.command(WEAVER, 'check')
        state = next(self.home.rglob('state.json'))
        original = state.read_bytes()
        self.start(32, 10)
        self.expect('… · Needs input', 'Overdue !', 'Next:')
        self.assertEqual(state.read_bytes(), original)
        state.write_text('{')
        self.expect('Cannot')
        recovered = json.loads(original)
        recovered['duties'].reverse()
        state.write_text(json.dumps(recovered))
        self.expect('retry')
        os.write(self.master, b'2')
        self.expect('Overdue', 'Chat unavailable')
        self.finish(b'\x03')
        self.assertEqual(json.loads(state.read_bytes()), recovered)

    def test_clock_advances_without_a_store_write(self):
        deadline = datetime.datetime.now(datetime.timezone.utc) + datetime.timedelta(seconds=3)
        self.record('wait', deadline=deadline.isoformat())
        self.start(49, 13)
        self.expect('Waiting for ready')
        self.expect('Overdue', timeout=6)
        self.finish(None)

    def test_worker_timeout_and_replacement(self):
        self.record('test')
        pin = dict(task='test', pane='example', terminal='term', session='session')
        bindings = self.home / 'pins.json'
        bindings.write_text(json.dumps(dict(repository=str(self.repo / '.git'),
                                            track='weaver', tasks=[pin])))
        fake = self.home / 'herdr'
        fake.write_text('''#!/bin/sh
[ "$*" = 'agent get example' ] || exit 1
if [ -f "$HOME/block" ]; then echo $$ > "$HOME/pid"; exec sleep 15; fi
if [ -f "$HOME/stall" ]; then sleep 4 & fi
cat "$HOME/result"
''')
        fake.chmod(0o700)
        self.env.update(HERDR_ENV='1', PATH=f'{self.home}:/usr/bin:/bin')
        session = dict(agent='pi', kind='id', value='session')
        agent = dict(agent='pi', pane_id='example', terminal_id='term', agent_session=session,
                     agent_status='working', tokens=dict(weaver_activity='QA'))
        result = self.home / 'result'
        result.write_text(json.dumps(agent))
        self.start(120, 30, '--bindings', str(bindings))
        self.expect('Running', 'QA')
        os.write(self.master, b'1')
        self.expect('Now: QA', 'Next:')
        os.write(self.master, b'\x1b')
        self.expect('Overview')
        stall = self.home / 'stall'
        stall.touch()
        self.expect('Unavailable', timeout=3.5)
        stall.unlink()
        self.expect('Running')
        session['value'] = 'replacement'
        result.write_text(json.dumps(agent))
        self.expect('Unavailable')
        (self.home / 'block').touch()
        pid = self.home / 'pid'
        for _ in range(150):
            if pid.exists() and pid.read_text().strip():
                break
            time.sleep(0.02)
        child = int(pid.read_text())
        self.finish()
        with self.assertRaises(ProcessLookupError):
            os.kill(child, 0)


if __name__ == '__main__':
    unittest.main()
