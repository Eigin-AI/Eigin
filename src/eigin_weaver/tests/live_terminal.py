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

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).parent))
from live_inbox import InboxCases
from live_inbox_actions import InboxActions
from live_pickup import PickupCases
from live_heartbeat import HeartbeatCases
from live_watch import WatchCases
from live_task_arrows import TaskArrows
from live_plain_tasks import PlainTasks
from live_outbox import OutboxCases
from live_emphasis import TaskEmphasis
from live_activity import ActivityCases
from live_routine import RoutineCases
from pty_frames import Frames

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


class LiveTerminal(RoutineCases, ActivityCases, TaskEmphasis, OutboxCases, PlainTasks, TaskArrows, InboxCases, InboxActions, PickupCases, HeartbeatCases, WatchCases, unittest.TestCase):
    binary = WEAVER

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
        self.command('git', 'init', '-q', '-b', 'main')
        self.master, self.slave = pty.openpty()
        self.addCleanup(os.close, self.master)
        self.addCleanup(os.close, self.slave)
        self.original = termios.tcgetattr(self.slave)

    def command(self, *args):
        subprocess.run(args, cwd=self.repo, env=self.env, check=True, capture_output=True)

    def record(self, name, *options, deadline='2020-01-02T03:04:05Z', event='ready'):
        self.command(WEAVER, 'record', '--track', 'weaver', '--id', name, '--owner', 'Ops',
                     '--next', 'Verify restart', '--event', event, '--deadline', deadline, *options)

    def fake_herdr(self, source):
        fd = os.open(self.home / 'herdr', os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o700)
        with os.fdopen(fd, 'w') as script:
            script.write(source)

    def start(self, width, height, *args):
        size = struct.pack('HHHH', height, width, 0, 0)
        fcntl.ioctl(self.slave, termios.TIOCSWINSZ, size)
        self.process = subprocess.Popen([WEAVER, 'start', *args], cwd=self.repo, env=self.env,
                                        stdin=self.slave, stdout=self.slave, stderr=self.slave)
        self.addCleanup(self.stop, self.process)

    def stop(self, process):
        if process.poll() is None:
            process.terminate()
            try:
                process.wait(timeout=3)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()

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
        # Do not feed the previous session's final frame to a smaller terminal.
        while select.select([self.master], [], [], 0)[0]:
            os.read(self.master, 65536)

    def test_noninteractive_rejection(self):
        result = subprocess.run([WEAVER, 'start'], cwd=self.repo, env=self.env, capture_output=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(b'interactive terminal', result.stderr)
        self.assertEqual(result.stdout, b'')

    def resize(self, width, height):
        size = struct.pack('HHHH', height, width, 0, 0)
        fcntl.ioctl(self.slave, termios.TIOCSWINSZ, size)
        self.process.send_signal(signal.SIGWINCH)

    def repaint(self, *words):
        # Wait for the next complete frame instead of matching unchanged terminal cells.
        height, width, _, _ = struct.unpack('HHHH', fcntl.ioctl(
            self.slave, termios.TIOCGWINSZ, bytes(8)))
        self.resize(width, height + 1 if height % 2 else height - 1)
        return self.expect(*words)

    def test_finished_results_reopen_without_changing_active_work(self):
        self.record('first')
        self.record('choice', event='Daniel decision: Ship now?', deadline='2099-01-01T00:00:00Z')
        self.record('phone')
        self.command(WEAVER, 'check')
        evidence = 'Ops checked both widths. ' + 'Saved output. ' * 35 + 'End proof.'
        self.command(WEAVER, 'disposition', '--id', 'phone', '--revision', '1', '--evidence', evidence, 'complete')
        bindings = self.home / 'viewer.json'
        bindings.write_text(json.dumps(dict(repository=str(self.repo / '.git'), track='weaver',
                                            tasks=[], titles={'phone': 'Phone layout'})))
        state = next(self.home.rglob('state.json'))
        original = state.read_bytes()
        for width, height in ((32, 10), (49, 13)):
            self.start(width, height, '--bindings', str(bindings))
            self.screen = Frames(self.master, (width, height))
            self.screen.wait(('f Finished', '2 choice NEEDS INPUT', 't tracks'))
            self.task_key(b'\x1b[Bf', '> Phone layout')
            self.task_key(b'\r', 'Evidence: Ops checked both widths.', 'scroll')
            self.task_key(b'\x1b[B' * 40, 'End proof.')
            self.task_key(b'\x1b', '> Phone layout')
            self.task_key(b'\x1b', '> 2 choice NEEDS INPUT')
            self.task_key(b'\r', 'Ship now?', 'i Open in Inbox')
            self.finish()
            self.assertEqual(state.read_bytes(), original)

    def test_plan_navigation_survives_read_errors_and_resize(self):
        self.record('review')
        other = self.track.parent / 'zeta'
        other.mkdir()
        (other / 'README.md').write_text(TRACK.replace('Weaver', 'Zeta'))
        state = next(self.home.rglob('state.json'))
        saved = state.read_bytes()
        self.start(49, 13)
        self.expect('Tasks')
        os.write(self.master, b't')
        self.expect('Zeta')
        os.write(self.master, b'\x1b[B\r')
        self.expect('No local task data')
        os.write(self.master, b't\x1b[A\r')
        self.expect('review')
        os.write(self.master, b'\r')
        self.expect('Waiting for: ready')
        os.write(self.master, b'\x1b')
        self.expect('t tracks')
        os.write(self.master, b'm')
        self.expect('Source unavailable')
        self.repaint('Goals & Plan')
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

    def test_startup_creates_only_empty_workspace(self):
        self.start(49, 13)
        self.expect('No local selection')
        self.finish()
        workspace, = self.home.glob('**/Eigin/Weaver/*')
        self.assertEqual(list(workspace.iterdir()), [])

    def test_recovery_keeps_shortcuts_and_narrow_status(self):
        self.record('review-' + 'long' * 12, '--hold', 'Needs input: retry or stop?')
        self.record('restart-' + 'long' * 12)
        self.command(WEAVER, 'check')
        state = next(self.home.rglob('state.json'))
        original = state.read_bytes()
        self.start(32, 10)
        self.expect('…', 'Needs input', 'Overdue')
        self.assertEqual(state.read_bytes(), original)
        state.write_text('{')
        self.expect('Cannot')
        recovered = json.loads(original)
        recovered['duties'].reverse()
        state.write_text(json.dumps(recovered))
        self.expect('Overdue')
        self.repaint('Needs input', 'Overdue')
        os.write(self.master, b'2')
        self.expect('Waiting for: ready')
        self.repaint('restart-' + 'long' * 12, 'Overdue')
        self.finish(b'\x03')
        self.assertEqual(json.loads(state.read_bytes()), recovered)

    def test_clock_advances_without_a_store_write(self):
        deadline = datetime.datetime.now(datetime.timezone.utc) + datetime.timedelta(seconds=3)
        self.record('wait', deadline=deadline.isoformat())
        self.start(49, 13)
        self.expect('Waiting')
        self.expect('Overdue', timeout=6)
        self.finish(None)

    def test_named_tasks_at_phone_and_desktop_widths(self):
        later = '2099-01-01T00:00:00Z'
        self.record('phone-review', deadline=later)
        self.record('monitor', '--hold', 'Obsolete check')
        self.record('choice', '--hold', 'Needs input: retry?')
        self.record('result', deadline=later)
        self.record('unsure', '--unknown-delivery', deadline=later)
        self.command(WEAVER, 'check', '--event', 'result:1:ready')
        bindings = self.home / 'viewer.json'
        config = dict(repository=str(self.repo / '.git'), track='weaver', tasks=[],
                      titles={'phone-review': 'Verify phone UI', 'monitor': 'Internal: monitor',
                              'choice': 'Choose scope', 'result': 'Review change'})
        bindings.write_text(json.dumps(config))
        state = next(self.home.rglob('state.json'))
        original = state.read_bytes()
        self.start(32, 10, '--bindings', str(bindings))
        self.screen = Frames(self.master, (32, 10))
        for size in ((32, 10), (49, 13), (120, 30)):
            if size != (32, 10):
                self.screen.reset(size)
                self.resize(*size)
            frame = self.screen.wait(('Tasks', 'Next: Verify restart', '1 Verify phone UI Waiting',
                                      '2 Internal: monitor Paused', '3 Choose scope Needs input',
                                      '4 Review change Review', '5 unsure Check send', 't tracks'))
            for clutter in ('Publishedgoal', 'Notices', 'Unbound', 'unknown',
                            'ready', 'Obsoletecheck', 'Orchestrator·Unavailable'):
                self.assertNotIn(clutter, frame.replace(' ', ''))
        self.task_key(b'1', 'Next:', 'Verify phone UI · Waiting', 'Waiting for: ready')
        self.task_key(b'\x1b', 't tracks', 'Internal: monitor')
        self.task_key(b'g', 'scroll', 'Published goal')
        self.finish()
        self.assertEqual(state.read_bytes(), original)

    def test_rebinding_an_outstanding_poll_does_not_transfer_the_old_intent(self):
        self.record('first')
        self.record('second')
        pin = dict(pane='pane', terminal='term', session='session')
        agent = dict(agent='pi', pane_id='pane', terminal_id='term',
                     agent_session=dict(agent='pi', kind='id', value='session'))
        for name, hint in [('old', 'Previous intent'), ('new', 'Current intent')]:
            (self.home / name).write_text(json.dumps(dict(agent, agent_status='working',
                                                         tokens=dict(weaver_activity=hint))))
        self.fake_herdr('''#!/bin/sh
[ "$*" = "agent get pane" ] || exit 1
if mkdir "$HOME/started" 2>/dev/null; then
    while [ ! -e "$HOME/release" ]; do sleep 0.01; done
    cat "$HOME/old"
else
    cat "$HOME/new"
fi
''')
        self.env.update(HERDR_ENV='1', PATH=f'{self.home}:/usr/bin:/bin')
        path = self.home / 'pins.json'
        def bind(task):
            config = dict(repository=str(self.repo / '.git'), track='weaver', ops=pin,
                          tasks=[dict(pin, task=task)], titles={task: 'Observed'})
            path.write_text(json.dumps(config))
        bind('first')
        self.start(49, 13, '--bindings', str(path))
        self.expect('1 Observed')
        deadline = time.monotonic() + 2
        while not (self.home / 'started').exists() and time.monotonic() < deadline:
            time.sleep(0.01)
        self.assertTrue((self.home / 'started').exists())
        bind('second')
        (self.home / 'release').touch()
        self.expect('Previous intent')  # Ops kept its association throughout.
        frame = self.repaint('Orchestrator · Working', 'Previous intent', '2 Observed Overdue')
        self.assertEqual(frame.count(b'Previous'), 1)
        self.expect('Current')
        self.repaint('2 Observed Running', 'Current intent')
        self.finish()

    def test_running_worker_does_not_hide_overdue_duty_in_details(self):
        self.record('timer')
        pin = dict(task='timer', pane='pane', terminal='term', session='session')
        agent = dict(agent='pi', pane_id='pane', terminal_id='term', agent_status='working',
                     agent_session=dict(agent='pi', kind='id', value='session'))
        (self.home / 'result').write_text(json.dumps(agent))
        self.fake_herdr('#!/bin/sh\n[ "$*" = "agent get pane" ] || exit 1\ncat "$HOME/result"\n')
        self.env.update(HERDR_ENV='1', PATH=f'{self.home}:/usr/bin:/bin')
        path = self.home / 'pins.json'
        path.write_text(json.dumps(dict(repository=str(self.repo / '.git'), track='weaver', tasks=[pin])))
        self.start(32, 10, '--bindings', str(path))
        self.expect('Runn')
        self.repaint('1 timer Running')
        os.write(self.master, b'1')
        self.expect('scroll')
        self.repaint('Overdue', 'Worker: Running')
        self.finish()

    def test_scrolled_details_reset_only_on_a_new_selected_revision(self):
        self.record('choice', event='Waiting ' * 36 + 'Near the end. Almost done. Last line')
        self.record('other')
        self.command(WEAVER, 'check')
        self.task_screen((32, 10), '1 choice Overdue')
        self.task_key(b'1', 'scroll')
        self.task_key(b'\x1b[B' * 24, 'Last line')
        def rearm(task, event):
            self.command(WEAVER, 'disposition', '--id', task, '--revision', '1',
                         '--evidence', 'Revised wait', 'wait', '--next', 'Verify restart',
                         '--event', event, '--deadline', '2099-01-01T00:00:00Z')
        rearm('other', 'ready')
        time.sleep(1.2)
        for height in (11, 10):
            self.screen.reset((32, height))
            self.resize(32, height)
            frame = self.screen.wait(('Near the end.', 'scroll'))
            self.assertNotIn('choice · Overdue', frame)
        rearm('choice', 'Daniel decision: Should we ship the phone layout now?')
        self.screen.wait(('NEEDS INPUT', 'i Open in Inbox', 'Should we ship the phone layout now?'))
        self.finish()

    def test_worker_progress_precedes_timer_but_not_human_or_result(self):
        self.record('followup')
        self.record('choice', '--hold', 'Needs input: Decide')
        self.record('uncertain', '--unknown-delivery')
        self.record('result', deadline='2099-01-01T00:00:00Z')
        self.command(WEAVER, 'check', '--event', 'result:1:ready')
        state = next(self.home.rglob('state.json'))
        saved = state.read_bytes()
        pins = []
        for task in ('followup', 'choice', 'uncertain', 'result'):
            pane = 'pane-' + task
            session = dict(agent='pi', kind='path', value=f'/synthetic/{task}.jsonl')
            info = dict(agent='pi', pane_id=pane, terminal_id='term', agent_session=session,
                        agent_status='working', tokens=dict(weaver_activity=session['value']))
            (self.home / pane).write_text(json.dumps(info))
            pins.append(dict(task=task, pane=pane, terminal='term', session_kind='path',
                             session=session['value']))
        self.fake_herdr('#!/bin/sh\n[ "$1 $2" = "agent get" ] || exit 1\ncat "$HOME/$3"\n')
        self.env.update(HERDR_ENV='1', PATH=f'{self.home}:/usr/bin:/bin')
        bindings = self.home / 'pins.json'
        bindings.write_text(json.dumps(dict(repository=str(self.repo / '.git'), track='weaver', tasks=pins)))
        self.start(32, 10, '--bindings', str(bindings))
        self.expect('Runn')
        expected = ('1 followup Running', '2 choice Needs input', '3 uncertain Check send', '4 result Review')
        for width, height in ((49, 13), (120, 30), (32, 10)):
            self.resize(width, height)
            self.expect(*expected)
        observed = self.home / 'pane-followup'
        info = json.loads(observed.read_text())
        for status, label in [('done', 'Check work'), ('idle', 'Worker idle')]:
            info['agent_status'] = status
            observed.write_text(json.dumps(info))
            self.expect(label.split()[-1][:3])
            self.repaint('1 followup ' + label, '4 result Review')
        os.write(self.master, b'1')
        self.expect('Herdr pane: pane-followup', 'scroll')
        frame = self.repaint('Herdr pane: pane-followup', 'Worker: Idle', 'Overdue')
        self.assertNotIn(b'jsonl', frame)
        self.assertNotIn(b'synthetic', frame)
        info['agent_session']['value'] = '/synthetic/changed.jsonl'
        observed.write_text(json.dumps(info))
        self.expect('Cannot check')
        frame = self.repaint('Cannot check worker activity', 'Overdue')
        self.assertNotIn(b'pane-followup', frame)
        self.finish()
        self.assertEqual(state.read_bytes(), saved)

    def test_decision_overrides_finished_worker_until_revision_changes(self):
        question = ('Should the phone layout show the full question first, or keep the status '
                    'and link to the complete question in the task details?')
        self.record('choice', event='Daniel decision: ' + question)
        self.command(WEAVER, 'check')
        pane = dict(agent='pi', pane_id='example', terminal_id='term', agent_status='done',
                    agent_session=dict(agent='pi', kind='path', value='/synthetic/run.jsonl'))
        (self.home / 'result').write_text(json.dumps(pane))
        self.fake_herdr('#!/bin/sh\n[ "$*" = "agent get example" ] || exit 1\ncat "$HOME/result"\n')
        self.env.update(HERDR_ENV='1', PATH=f'{self.home}:/usr/bin:/bin')
        bindings = self.home / 'pins.json'
        pin = dict(task='choice', pane='example', terminal='term',
                   session_kind='path', session=pane['agent_session']['value'])
        bindings.write_text(json.dumps(dict(repository=str(self.repo / '.git'), track='weaver', tasks=[pin])))
        self.start(32, 10, '--bindings', str(bindings))
        self.expect('1 choice NEEDS INPUT')
        os.write(self.master, b'1')
        self.expect('NEEDS INPUT', 'i Open in Inbox')
        os.write(self.master, b'\x1b[B' * 5)
        self.expect('reports done')
        os.write(self.master, b'\x1b')
        self.expect('tracks')
        for width, height in ((49, 13), (120, 30), (32, 10)):
            self.resize(width, height)
            self.expect('1 choice NEEDS INPUT')
        os.write(self.master, b'1')
        self.expect('i Open in Inbox', '↑↓')
        for width, height in ((49, 13), (120, 30), (32, 10)):
            self.resize(width, height)
            words = [question, 'NEEDS INPUT', 'i Open in Inbox', 'scroll']
            if width == 120:
                words.append('Worker reports done. Task open.')
            self.expect(*words)
        self.command(WEAVER, 'disposition', '--id', 'choice', '--revision', '1',
                     '--evidence', 'Revised wait', 'wait', '--next', 'Verify restart',
                     '--event', 'ready', '--deadline', '2099-01-01T00:00:00Z')
        self.expect('Waiting')
        self.resize(120, 30)
        frame = self.expect('Worker reports done. Task open.', 'choice · Waiting', 'Waiting for: ready')
        for old in (b'NEEDS INPUT', b'Open in Inbox', b'Should the phone'):
            self.assertNotIn(old, frame)
        self.finish()

    def test_decision_marker_preserves_holds_delivery_and_matching_events(self):
        event = 'Daniel decision: Proceed?'
        self.record('held', '--hold', 'Maintenance', event=event)
        self.record('send', '--unknown-delivery', event=event)
        self.record('notice', event=event)
        self.record('prose', event='Ask Daniel decision: Proceed?')
        self.record('empty', event='Daniel decision: ')
        self.command(WEAVER, 'check', '--event', 'notice:1:' + event)
        self.start(32, 10)
        frame = self.expect('1 held Paused', '2 send Check send', '3 notice Review',
                            '4 prose Overdue', '5 empty Overdue')
        self.assertNotIn(b'NEEDS INPUT', frame)
        self.finish()

    def test_title_scope_and_reload_without_worker_pins(self):
        self.record('original')
        path = self.home / 'titles.json'
        config = dict(repository=str(self.repo / '.git'), track='other', tasks=[],
                      titles={'original': 'Phone layout'})
        path.write_text(json.dumps(config))
        self.start(32, 10, '--bindings', str(path))
        self.expect('original')
        config['track'] = 'weaver'
        path.write_text(json.dumps(config))
        self.expect('Phone layout')
        config['titles']['original'] = 'Untrusted\ntext'
        path.write_text(json.dumps(config))
        self.expect('original')
        self.finish()

    def test_ops_line_tracks_only_verified_activity_and_preserves_selection(self):
        for number in range(1, 10):
            self.record(f'item-{number}', deadline='2099-01-01T00:00:00Z')
        session = dict(agent='pi', kind='path', value='/synthetic/ops/run.jsonl')
        agent = dict(agent='pi', pane_id='ops-pane', terminal_id='term', agent_session=session,
                     agent_status='working', tokens=dict(weaver_activity='Reviewing decisions'))
        result = self.home / 'result'
        result.write_text(json.dumps(dict(result=dict(agent=agent))))
        self.fake_herdr('#!/bin/sh\n[ "$*" = "agent get ops-pane" ] || exit 1\ncat "$HOME/result"\n')
        self.env.update(HERDR_ENV='1', PATH=f'{self.home}:/usr/bin:/bin')
        bindings = self.home / 'pins.json'
        ops = dict(pane='ops-pane', terminal='term', session_kind='path', session=session['value'])
        config = dict(repository=str(self.repo / '.git'), track='weaver', tasks=[], ops=ops)
        bindings.write_text(json.dumps(config))
        self.start(32, 10, '--bindings', str(bindings))
        self.screen = Frames(self.master, (32, 10))
        self.screen.wait(('Orchestrator · Working', '> 1 item-1'))
        frame = self.screen.wait(('Orchestrator · Working', 'Reviewing decisions', '> 1 item-1', '5 item-5', 't tracks'))
        self.assertNotIn('item-6', frame)
        self.assertNotIn('jsonl', frame)
        self.task_key(b'\x1b[B', '> 2 item-2')
        for status, label in [('idle', 'Idle'), ('blocked', 'Blocked'), ('done', 'Pending')]:
            agent['agent_status'] = status
            result.write_text(json.dumps(dict(result=dict(agent=agent))))
            frame = self.screen.wait(('Orchestrator · ' + label, '> 2 item-2'))
            self.assertNotIn('Reviewing', frame)
        agent['agent_status'] = 'working'
        result.write_text(json.dumps(dict(result=dict(agent=agent))))
        self.screen.wait(('Orchestrator · Working', 'Reviewing decisions'))
        session['value'] = '/synthetic/replaced/run.jsonl'
        result.write_text(json.dumps(dict(result=dict(agent=agent))))
        frame = self.screen.wait(('Orchestrator · Pending', '> 2 item-2'))
        self.assertNotIn('Reviewing', frame)
        self.task_key(b'9', 'item-9 · Waiting', 'Next: Verify restart')
        self.task_key(b'\x1b', 'Orchestrator · Pending', '> 9 item-9', 'item-8')
        self.finish()

    def test_intents_scroll_with_their_tasks_and_expire(self):
        pins = []
        for number in range(1, 6):
            name = f'job-{number}'
            self.record(name, deadline='2099-01-01T00:00:00Z')
            session = dict(agent='pi', kind='id', value=f'worker-{number}')
            hint = f'Inspecting {number}' + (' in a very long report with a hidden ending' if number == 1 else '')
            info = dict(agent='pi', pane_id=name, terminal_id='term', agent_session=session,
                        agent_status='working', tokens=dict(weaver_activity=hint, summary='Metadata'))
            (self.home / name).write_text(json.dumps(info))
            pins.append(dict(task=name, pane=name, terminal='term', session=session['value']))
        self.fake_herdr('#!/bin/sh\n[ "$1 $2" = "agent get" ] || exit 1\ncat "$HOME/$3"\n')
        self.env.update(HERDR_ENV='1', PATH=f'{self.home}:/usr/bin:/bin')
        bindings = self.home / 'pins.json'
        bindings.write_text(json.dumps(dict(repository=str(self.repo / '.git'), track='weaver', tasks=pins)))
        self.start(49, 13, '--bindings', str(bindings))
        self.expect('Inspecting 3')
        self.resize(32, 10)
        frame = self.expect('> 1 job-1 Running', 'Inspecting 1', '…', 'Inspecting 3', 't tracks')
        self.assertIn(b'\x1b[2m', frame)
        self.assertNotIn(b'ending', frame)
        self.assertNotIn(b'job-4', frame)
        self.assertNotIn(b'Metadata', frame)
        os.write(self.master, b'\x1b[B' * 4)
        self.expect('> 5 job-5')
        frame = self.repaint('> 5 job-5 Running', 'Inspecting 5', 't tracks')
        self.assertNotIn(b'job-2', frame)
        for width, height in ((49, 13), (120, 30)):
            self.resize(width, height)
            frame = self.expect('> 5 job-5 Running', 'Inspecting 5', 't tracks')
            self.assertIn(b'Inspecting', frame)
        self.assertIn(b'job-1', frame)
        # Goals & Plan precedes the two-line tasks. Row 6 separates them.
        self.assertIn(b'\x1b[7;3H', frame)
        self.assertNotIn(b'\x1b[6;', frame.replace(b'\x1b[6;1H\x1b[J', b''))
        observed = self.home / 'job-5'
        info = json.loads(observed.read_text())
        info['tokens'].pop('weaver_activity')
        observed.write_text(json.dumps(info))
        time.sleep(2.3)
        frame = self.repaint('> 5 job-5 Running', 't tracks')
        self.assertNotIn(b'Inspecting5', re.sub(rb'\x1b\[[0-9;?]*[a-zA-Z]', b'', frame).replace(b' ', b''))
        self.assertNotIn(b'Metadata', frame)
        info['tokens']['weaver_activity'] = 'Checking again'
        observed.write_text(json.dumps(info))
        self.expect('Checking again')
        info['agent_session']['value'] = 'replacement'
        observed.write_text(json.dumps(info))
        self.expect('Wait')
        frame = self.repaint('> 5 job-5 Waiting', 't tracks')
        self.assertNotIn(b'Checking', frame)
        self.finish()

    def test_path_activity_requires_current_opt_in(self):
        self.record('review', deadline='2099-01-01T00:00:00Z')
        session = dict(agent='pi', kind='path', value='/synthetic/one/run.jsonl')
        agent = dict(agent='pi', pane_id='example', terminal_id='term', agent_session=session,
                     agent_status='working', tokens=dict(weaver_activity=session['value']))
        (self.home / 'result').write_text(json.dumps(dict(result=dict(agent=agent))))
        self.fake_herdr('#!/bin/sh\n[ "$*" = "agent get example" ] || exit 1\ncat "$HOME/result"\n')
        self.env.update(HERDR_ENV='1', PATH=f'{self.home}:/usr/bin:/bin')
        bindings = self.home / 'pins.json'
        pin = dict(task='review', pane='example', terminal='term',
                   session_kind='path', session=session['value'])
        config = dict(repository=str(self.repo / '.git'), track='weaver', tasks=[pin])
        bindings.write_text(json.dumps(config))
        self.start(32, 10, '--bindings', str(bindings))
        self.expect('Runn')
        self.repaint('review', 'Running')
        os.write(self.master, b'1')
        self.expect('Worker: Running')
        frame = self.repaint('Worker: Running', 'Herdr pane: example')
        self.assertNotIn(b'synthetic', frame)
        self.assertNotIn(b'jsonl', frame)
        os.write(self.master, b'\x1b')
        self.expect('1 review', 'Running')
        # A kind-only replacement must invalidate both cached and in-flight activity.
        del pin['session_kind']
        bindings.write_text(json.dumps(config))
        self.expect('Wait')
        self.repaint('Waiting')
        pin['session_kind'] = 'path'
        bindings.write_text(json.dumps(config))
        self.expect('Runn')
        self.repaint('Running')
        pin['session'] = '/synthetic/two/run.jsonl'
        bindings.write_text(json.dumps(config))
        self.expect('Wait')
        self.repaint('Waiting')
        self.finish()

    def test_worker_timeout_and_replacement(self):
        self.record('test', deadline='2099-01-01T00:00:00Z')
        pin = dict(task='test', pane='example', terminal='term', session='session')
        bindings = self.home / 'pins.json'
        bindings.write_text(json.dumps(dict(repository=str(self.repo / '.git'),
                                            track='weaver', tasks=[pin], titles={'test': 'Verify phone UI'})))
        self.fake_herdr('''#!/bin/sh
[ "$*" = 'agent get example' ] || exit 1
if [ -f "$HOME/block" ]; then echo $$ > "$HOME/pid"; exec sleep 15; fi
if [ -f "$HOME/stall" ]; then sleep 4 & fi
cat "$HOME/result"
''')
        self.env.update(HERDR_ENV='1', PATH=f'{self.home}:/usr/bin:/bin')
        session = dict(agent='pi', kind='id', value='session')
        agent = dict(agent='pi', pane_id='example', terminal_id='term', agent_session=session,
                     agent_status='working', tokens=dict(weaver_activity='QA'))
        result = self.home / 'result'
        result.write_text(json.dumps(agent))
        self.start(120, 30, '--bindings', str(bindings))
        self.expect('Runn')
        self.repaint('Verify phone UI', 'Running')
        os.write(self.master, b'1')
        self.expect('Activity: QA', 'Next:')
        os.write(self.master, b'\x1b')
        self.expect('t tracks')
        agent['agent_status'] = 'blocked'
        result.write_text(json.dumps(agent))
        self.expect('Blocked')
        agent['agent_status'] = 'working'
        result.write_text(json.dumps(agent))
        self.expect('Runn')
        self.repaint('Verify phone UI', 'Running')
        stall = self.home / 'stall'
        stall.touch()
        self.expect('Wait', timeout=3.5)
        self.repaint('Waiting')
        stall.unlink()
        self.expect('Runn')
        self.repaint('Verify phone UI', 'Running')
        session['value'] = 'replacement'
        result.write_text(json.dumps(agent))
        self.expect('Wait')
        self.repaint('Waiting')
        os.write(self.master, b'1')
        self.expect('Cannot check worker activity')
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
