"""Exercise the local handoff with the real terminal and CLI, without a live adapter."""

import fcntl
import json
import os
from pathlib import Path
import pty
import select
import signal
import struct
import subprocess as sp
import sys
import tempfile
import termios
import time
import unittest

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).parent))
from pty_frames import Frames
from live_progress import ProgressCases
from live_milestone_emphasis import MilestoneEmphasis
from live_checkpoint import CheckpointCases
from live_outcome import OutcomeCases
from live_track_arrows import TrackArrows
from live_direction_feedback import DirectionFeedback

WEAVER = sys.argv.pop()
DOC = '''---
archived: false
milestones: [first]
---
# Weaver
**Goal:** Keep work moving.
**Success:** Return to one decision.
**Next:** Agree a change.
**Why:** Check the priority.
**Then:** Carry it forward.
**Later:** Verify the effect.
'''


class Exchange(MilestoneEmphasis, DirectionFeedback, TrackArrows, OutcomeCases, CheckpointCases, ProgressCases, unittest.TestCase):
    binary = WEAVER

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.home = Path(temp.name).resolve()
        self.repo = self.home / 'viewer'
        self.doc = self.repo / '.weaver/tracks/weaver/README.md'
        self.doc.parent.mkdir(parents=True)
        self.doc.write_text(DOC)
        self.doc.with_name('findings.md').write_text('**Track finding:** Old priority retired.')
        self.env = dict(HOME=str(self.home), XDG_DATA_HOME=str(self.home / 'data'),
                        PATH='/usr/bin:/bin', TERM='xterm-256color', GIT_CONFIG_NOSYSTEM='1')
        sp.run(['git', 'init', '-q'], cwd=self.repo, env=self.env, check=True)
        self.operator = self.home / 'operator'
        self.operator.mkdir()
        self.ops_env = dict(self.env, GIT_DIR=str(self.repo / '.git'), GIT_WORK_TREE=str(self.operator))

    def cli(self, *args, data=None, fail=False):
        result = sp.run([WEAVER, 'discussion', *args], input=json.dumps(data) if data else None,
                        cwd=self.operator, env=self.ops_env, text=True, capture_output=True, timeout=4)
        if fail:
            self.assertNotEqual(result.returncode, 0, args)
            return result.stderr
        self.assertEqual(result.returncode, 0, result.stderr)
        return json.loads(result.stdout)

    def open(self, width=49, height=13, *, with_task=False):
        if with_task:
            sp.run([WEAVER, 'record', '--track', 'weaver', '--id', 'phone-review',
                    '--owner', 'Ops', '--next', 'Review wording', '--event', 'report',
                    '--deadline', '2099-01-01T00:00:00Z'],
                   cwd=self.repo, env=self.env, check=True, capture_output=True, timeout=4)
        self.viewer((width, height), 'Weaver / Tasks' if with_task else 'Tracks')

    def start_viewer(self, size, initial, *options, frame_type=Frames):
        width, height = size
        self.master, slave = pty.openpty()
        self.addCleanup(os.close, self.master)
        self.addCleanup(os.close, slave)
        self.size = width, height
        self.resize(width, height)
        self.process = sp.Popen([WEAVER, 'start', *options], cwd=self.repo, env=self.env,
                                stdin=slave, stdout=slave, stderr=slave)
        self.addCleanup(self.stop, self.process)
        # Resizing while m is queued can make the resize guard discard it.
        self.frames = frame_type(self.master, size)
        self.expect_title(initial)

    def viewer(self, size, initial, *options):
        self.start_viewer(size, initial, *options)
        self.keys('m')
        self.expect_title('Goals & Plan')

    def stop(self, process):
        if process.poll() is None:
            process.terminate()
            try:
                process.wait(timeout=3)
            except sp.TimeoutExpired:
                process.kill()
                process.wait()

    def resize(self, width, height):
        fcntl.ioctl(self.master, termios.TIOCSWINSZ, struct.pack('HHHH', height, width, 0, 0))

    def resize_live(self, width, height):
        self.frames.before_input()
        if self.size != (width, height):
            self.frames.reset((width, height))
        self.size = width, height
        self.resize(width, height)
        self.process.send_signal(signal.SIGWINCH)

    def keys(self, keys):
        self.frames.before_input()
        os.write(self.master, keys.encode())

    def expect(self, *words):
        return self.frames.wait(words)

    def expect_title(self, title):
        return self.frames.wait([title], title=True)

    def assert_size(self, size):
        geometry = fcntl.ioctl(self.master, termios.TIOCGWINSZ, bytes(8))
        height, width, _, _ = struct.unpack('HHHH', geometry)
        self.assertEqual((width, height), size)
        self.assertEqual(self.size, size)

    def redraw(self, word):
        # Wait for the next complete draw, including when a poll leaves its text unchanged.
        self.frames.current = None
        return self.expect(word)

    def close(self, master=None, process=None):
        master = master or self.master
        process = process or self.process
        os.write(master, b'q')
        deadline = time.monotonic() + 3
        while process.poll() is None and time.monotonic() < deadline:
            if select.select([master], [], [], .05)[0]:
                os.read(master, 65536)
        self.assertEqual(process.wait(timeout=1), 0)

    def wait_status(self, status):
        for _ in range(50):
            record = self.cli('read')['current']
            if record and record['status'] == status:
                return record
            self.frames.read(.04)
        self.fail(f'Expected {status}, got {record}, {self.frames.current!r}')

    def send(self, feedback):
        self.keys('\r' + feedback + '\r')
        return self.wait_status('queued')['request']

    def ack(self, request, status='received', **kwargs):
        return self.cli('ack', '--request', request, '--status', status, **kwargs)

    def propose(self, request, next_step, **kwargs):
        return self.cli('propose', '--request', request,
                        data=dict(goal='Keep work moving.', next=next_step, reason='Check understanding.'), **kwargs)

    def test_other_checkout_cannot_replace_active_request(self):
        self.open()
        first = self.send('Original request')
        self.close()
        other = self.operator / '.weaver/tracks/weaver'
        other.mkdir(parents=True)
        (other / 'README.md').write_text(DOC.replace('priority', 'different priority'))
        (other / 'findings.md').write_bytes(self.doc.with_name('findings.md').read_bytes())
        self.repo = self.operator
        self.env = self.ops_env
        self.open()
        self.expect('Source changed')
        self.keys('\rReplacement\r')
        self.expect('Active request: use checkout')
        self.assertEqual(self.cli('pending')['pending']['request'], first)
        self.keys('\x1b')
        self.expect('Discuss')
        self.close()

    def test_task_arrows_never_send_or_confirm_direction(self):
        arrows = '\x1b[C\x1b[D\x1b[B\x1b[A'
        self.open(32, 10)
        for size in [(32, 10), (49, 13)]:
            self.resize_live(*size)
            self.expect_title('Goals & Plan')
            self.keys('rKeep' + arrows + ' draft')
            self.expect('Keep draft')
            self.assertIsNone(self.cli('pending')['pending'])
            self.keys('\x1b')
            self.expect('h History')
            self.keys('r')
            self.expect('Keep draft')
            self.keys('\r')
            sent = self.wait_status('queued')
            self.assertEqual(sent['feedback'], 'Keep draft')
            self.ack(sent['request'])
            self.propose(sent['request'], f'Review at {size[0]}.')
            self.expect('not agreed')
            self.keys('a')
            self.expect('wording only')
            before = self.cli('read')
            self.keys(arrows)
            self.expect('wording only')
            self.assertEqual(before, self.cli('read'))
            self.keys('y')
            self.wait_status('accepted')
            self.expect('Agreed')
        self.close()

    def test_resize_blocks_hidden_input_and_cancels_confirmation(self):
        self.open()
        self.keys('\rVisible')
        self.expect('Visible')
        self.resize_live(15, 8)
        self.expect('q quit')
        self.keys('hidden\r')
        time.sleep(.15)
        self.resize_live(49, 13)
        self.expect('Visible')
        self.assertIsNone(self.cli('pending')['pending'])
        self.keys('\r')
        sent = self.wait_status('queued')
        self.assertEqual(sent['feedback'], 'Visible')
        self.ack(sent['request'])
        self.propose(sent['request'], 'Review again.')
        self.expect('Review again.')
        self.keys('a')
        self.expect('wording only')
        self.resize_live(49, 3)
        self.expect('q quit')
        self.keys('ay')
        time.sleep(.15)
        self.resize_live(50, 13)
        self.expect('Resized')
        self.keys('y')
        self.redraw('not agreed')
        self.assertEqual(self.cli('read')['current']['status'], 'proposed')
        self.close()

    def test_inbox_preserves_unsent_goal_draft(self):
        self.open(32, 10, with_task=True)
        self.keys('\rKeep this draft')
        self.expect('Your feedback')
        self.keys('\x1b')
        self.expect('History')
        self.keys('\x1b')
        self.assert_tasks()
        self.keys('i')
        self.expect('No questions waiting')
        self.keys('\x1b')
        self.assert_tasks()
        self.keys('m\r')
        self.expect('Your feedback', 'Keep this draft')
        self.keys('\x1b')
        self.expect('History')
        self.close()

    def test_invisible_paste_keeps_draft(self):
        self.open()
        self.keys('\rKeep')
        self.expect('Your feedback')
        self.keys('\x1b[200~discard\u2066this\x1b[201~')
        self.expect('Use plain text')
        self.keys(' this\r')
        self.assertEqual(self.wait_status('queued')['feedback'], 'Keep this')
        self.close()

    def test_invalid_baseline_is_rejected(self):
        self.open()
        self.send('Initial')
        self.close()
        path = next(self.home.rglob('state.json'))
        record = json.loads(path.read_text())
        thread = record['thread']
        original = thread['current']
        thread['current'] = dict(original, base=dict(original['base'], next='Wrong'))
        path.write_text(json.dumps(record))
        self.assertIn('Invalid discussion baseline', self.cli('read', fail=True))
        thread['history'] = [original]
        thread['current'] = dict(original, version=2, base_version=1, request='second')
        path.write_text(json.dumps(record))
        self.assertIn('Invalid discussion baseline', self.cli('read', fail=True))

    def test_near_capacity_refuses_new_round_before_delivery(self):
        self.open()
        first = self.send('Initial')
        self.close()
        path = next(self.home.rglob('state.json'))
        record = json.loads(path.read_text())
        thread = record['thread']
        template = thread['current']
        def encoded(value):
            return json.dumps(value, separators=(',', ':')).encode()
        # Leave room for another request but not its maximum escaped reply.
        remaining = 4 * 1024 * 1024 - len(encoded(record))
        while remaining > 16000:
            version = len(thread['history']) + 1
            old = dict(template, version=version, request=str(version), feedback='x' * 4096)
            thread['history'].append(old)
            remaining -= len(encoded(old)) + 1
        template['version'] = len(thread['history']) + 1
        path.write_bytes(encoded(record))
        self.open()
        self.keys('\rReplacement\r')
        self.expect('Discussion full')
        self.assertEqual(self.cli('pending')['pending']['request'], first)
        self.keys('\x1b')
        self.expect('Discuss')
        self.close()

    def fresh_frame(self, footer):
        return self.redraw(footer).replace(' ', '')

    def assert_tasks(self):
        frame = self.fresh_frame('t tracks')
        self.assertIn('Weaver/Tasks', frame)
        self.assertIn('1phone-reviewWaiting', frame)
        self.assertNotIn('Publishedgoal:', frame)

    def home_frame(self):
        frame = self.fresh_frame('h History')
        self.assertIn('iFull', frame)
        self.assertNotIn('Success:', frame)
        self.assertNotIn('Later:', frame)
        self.assertEqual(frame.count('Goal:'), 1)
        self.assertEqual(frame.count('Next:'), 1, frame)
        return frame

    def test_one_version_on_phone_and_wide(self):
        self.open(32, 10)
        request = self.send('Change both.')
        self.ack(request)
        self.cli('propose', '--request', request,
                 data=dict(goal='Focus now.', next='Review once.', reason='Reduce noise.'))
        self.expect('not agreed')
        for width, height in ((32, 10), (120, 30)):
            self.resize_live(width, height)
            frame = self.home_frame()
            self.assertIn('Proposal·notagreed', frame)
            self.assertIn('Focusnow.', frame)
            self.assertNotIn('Keepworkmoving.', frame)
            self.keys('\x1b[D')
            original = self.home_frame()
            self.assertIn('Beforev1·trackwording', original)
            self.assertIn('Keepworkmoving.', original)
            self.assertNotIn('Focusnow.', original)
            self.keys('\x1b[C')
            self.assertIn('Reviewonce.', self.home_frame())
        self.keys('a')
        self.expect('wording only')
        self.keys('y')
        self.wait_status('accepted')
        for width, height in ((120, 30), (32, 10)):
            self.resize_live(width, height)
            frame = self.home_frame()
            self.assertEqual(frame.count('Agreedlocallyv1'), 1)
            self.assertEqual(frame.count('Focusnow.'), 1)
            self.assertIn('Youasked:Changeboth.', frame)
        self.keys('i')
        self.expect('Success:')
        self.resize_live(32, 24)
        full = self.fresh_frame('Esc Goals & Plan')
        self.assertEqual(full.count('Later'), 1)
        self.assertIn('Later:Verifytheeffect.', full)
        self.assertIn('Whatwelearned', full)
        self.assertIn('Agreedlocallyv1', full)
        self.keys('\x1b')
        self.expect('Discuss')
        self.keys('h')
        history = self.fresh_frame('Esc Goals & Plan')
        self.assertIn('Keepworkmoving.', history)
        self.assertIn('Focusnow.', history)
        self.close()

    def test_revision_acknowledgment_only_on_matching_proposal(self):
        self.open(32, 10)
        first = self.send('Try a tool.')
        self.ack(first)
        self.propose(first, 'Build an editor.')
        self.expect('editor')
        self.close()
        # The old three-field proposal must round-trip without a new key.
        path = next(self.home.rglob('state.json'))
        self.assertNotIn('acknowledgment', path.read_text())
        previous = self.cli('read')['current']['proposal']
        self.assertEqual(set(previous), {'goal', 'next', 'reason'})
        self.open(32, 10)
        self.keys('rNo editor.\r')
        second = self.wait_status('queued')['request']
        self.ack(second)
        note = 'You want no editor. I moved review here.'
        proposal = dict(goal='Keep work moving.', next='Review here.',
                        reason='Avoid context switches.', acknowledgment=note)
        self.cli('propose', '--request', first, data=proposal, fail=True)
        for bad in (' ', 'x\nx', '\u2066hidden', 'ø' * 29):
            self.cli('propose', '--request', second,
                     data=dict(proposal, acknowledgment=bad), fail=True)
        self.assertEqual(self.cli('read')['current']['status'], 'received')
        self.cli('propose', '--request', second, data=proposal)
        self.expect('not agreed')
        self.close()
        self.open(32, 10)
        frame = self.home_frame()
        self.assertIn('Orchestrator:Youwantnoeditor.Imovedreviewhere.', frame)
        self.assertLess(frame.index('Orchestrator:You'), frame.index('Next:Reviewhere.'))
        self.assertIn('Why:Avoidcontextswitches.', frame)
        self.keys('\x1b[D')
        self.assertNotIn('Youwantnoeditor', self.home_frame())
        self.keys('\x1b[C')
        self.assertIn('Youwantnoeditor', self.home_frame())
        self.keys('a')
        self.expect('wording only')
        self.keys('y')
        self.wait_status('accepted')
        self.assertNotIn('Youwantnoeditor', self.home_frame())
        self.keys('i')
        full = self.fresh_frame('Esc Goals & Plan')
        self.assertNotIn('Youwantnoeditor', full)
        self.assertIn('Why:Avoidcontextswitches.', full)
        self.close()
        thread = self.cli('read')
        self.assertEqual(thread['current']['proposal'], proposal)
        self.assertEqual(thread['history'][0]['proposal'], previous)

    def test_maximum_escaped_proposal(self):
        self.open()
        request = self.send('Review this.')
        self.ack(request)
        text = '"' * 4096
        proposal = dict(goal=text, next=text, reason=text, acknowledgment='\\' * 56)
        self.cli('propose', '--request', request, data=proposal)
        self.assertEqual(self.cli('read')['current']['proposal'], proposal)
        self.close()

    def test_revision_and_recovery(self):
        self.assertIsNone(self.cli('pending')['pending'])
        self.open()
        self.redraw('Check the priority.')
        first = self.send('Discuss q, m and i with Ops.')
        self.close()
        self.assertEqual(self.cli('pending')['pending']['request'], first)
        self.assertEqual(self.cli('pending')['pending']['version'], 1)
        self.propose(first, 'Premature.', fail=True)
        self.ack(first, 'uncertain')
        self.assertIsNone(self.cli('pending')['pending'])
        self.ack(first, 'queued')
        self.ack(first)
        self.ack(first)
        self.ack(first, 'queued', fail=True)
        request = self.cli('read', '--request', first)['current']
        self.assertEqual(request['feedback'], 'Discuss q, m and i with Ops.')
        self.assertEqual(request['source']['next'], 'Agree a change.')
        self.open(120, 30)
        self.redraw('Waiting for Orchestrator')
        self.propose(first, 'Build an editor.')
        self.expect('editor')
        self.keys('\x1b[D')
        self.redraw('Before')
        self.keys('rKeep the goal. Correct this here.\r')
        second = self.wait_status('queued')['request']
        self.assertNotEqual(first, second)
        self.ack(first, fail=True)
        self.propose(first, 'Old reply.', fail=True)
        self.ack(second)
        self.propose(second, 'Agree the correction here.')
        self.propose(second, 'Duplicate.', fail=True)
        self.expect('correction here.')
        self.keys('a')
        self.expect('wording only')
        self.keys('y')
        agreed = self.wait_status('accepted')
        self.close()
        self.open(32, 10, with_task=True)
        self.redraw('Agreed locally v2')
        self.keys('\x1b[D')
        self.redraw('Agree the correction')
        self.keys('\x1b')
        self.assert_tasks()
        self.keys('m')
        self.expect('Agree the correction')
        self.keys('h')
        self.expect('history')
        self.close()
        thread = self.cli('read')
        self.assertEqual(thread['current'], agreed)
        self.assertEqual(thread['history'][0]['proposal']['next'], 'Build an editor.')
        self.assertEqual(agreed['base']['next'], 'Agree a change.')
        self.assertEqual(agreed['proposal']['reason'], 'Check understanding.')
        self.assertEqual(self.doc.read_text(), DOC)

    def test_existing_weaver_route_and_local_agreement(self):
        base = Path(__file__).resolve().parents[3] / '.weaver/tracks/weaver'
        for name in ('README.md', 'findings.md'):
            self.doc.with_name(name).write_bytes((base / name).read_bytes())
        self.open()
        shown = self.redraw('Tasks can progress').replace(' ', '')
        self.assertIn('Agreeonechangeofdirection', shown)
        self.assertIn('Keepwell-defined', shown)
        first = self.send('Make the plan explicit.')
        current = self.cli('read', '--request', first)['current']
        self.assertIn('Collaboration takes priority', current['source']['learned'])
        self.assertIn('unanswered question', current['source']['success'])
        self.assertEqual(current['base_version'], 0)
        self.ack(first)
        self.propose(first, 'Confirm the wording together.')
        self.expect('Proposal')
        self.keys('a')
        self.expect('wording only')
        # Two simultaneous views must not both confirm or replace the same draft.
        first_terminal = self.master
        first_process = self.process
        first_frames = self.frames
        self.open(120, 30, with_task=True)
        self.keys('a')
        self.expect('wording only')
        self.keys('y')
        agreed = self.wait_status('accepted')
        first_frames.before_input()
        # Only the key after confirmation can open history; refresh alone cannot.
        os.write(first_terminal, b'yh')
        first_frames.wait(['Discussion history'])
        self.assertEqual(self.cli('read')['current'], agreed)
        self.redraw('Keep work moving.')
        self.keys('\x1b')
        self.assert_tasks()
        self.keys('g')
        self.expect('/ Goal')
        self.redraw('Published goal: Keep well-defined')
        self.keys('\x1b')
        self.assert_tasks()
        self.keys('m')
        self.expect('Agreed locally v1')
        second = self.send('What follows?')
        revision = self.cli('read', '--request', second)['current']
        self.assertEqual(revision['base_version'], 1)
        self.assertEqual(revision['base']['next'], 'Confirm the wording together.')
        self.close()
        self.close(first_terminal, first_process)

    def test_pin_failure_and_stale_draft(self):
        self.open()
        request = self.send('Review this.')
        self.ack(request, 'unavailable')
        self.expect('unavailable')
        self.assertIsNone(self.cli('pending')['pending'])
        self.keys('rRetain this draft')
        self.expect('draft')
        self.ack(request)
        self.propose(request, 'Pick a direction.')
        self.keys('\r')
        self.expect('hanged')
        self.assertEqual(self.cli('read')['current']['status'], 'proposed')
        self.keys('\x1b')
        self.expect('Revise')
        self.close()

    def test_changed_source_fences_proposal_and_confirmation(self):
        self.open()
        request = self.send('Move the priority.')
        self.ack(request)
        self.doc.write_text(DOC.replace('priority', 'assumption'))
        self.propose(request, 'Stale reply.', fail=True)
        self.expect('Source changed')
        new = self.send('Review the updated text.')
        self.ack(new)
        self.propose(new, 'New direction.')
        self.expect('New direction.')
        self.keys('a')
        self.expect('wording only')
        self.doc.write_text(DOC)
        self.keys('y')
        self.expect('changed')
        self.assertEqual(self.cli('read')['current']['status'], 'proposed')
        self.close()


if __name__ == '__main__':
    unittest.main()
