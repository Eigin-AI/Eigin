"""Private manual feedback, exercised through the viewer and an independent CLI."""
import copy
import fcntl
import json
import pty
import shutil
import termios
import os
import subprocess as sp
from pty_frames import Frames

PHONES = [(32, 10), (49, 13)]
LEFT, RIGHT, DOWN, UP = (b'\x1b[' + c.encode() for c in 'DCBA')


class OutboxCases:
    def outbox(self, action, *options):
        return json.loads(self.cli('outbox', action, *options))

    def pending_ids(self, *options):
        result = self.outbox('pending', *options)
        self.assertEqual(set(result), {'pending'})
        for ref in result['pending']:
            self.assertRegex(ref, '^[a-f0-9]{64}$')
        return result['pending']

    def open_outbox(self, size):
        self.task_screen(size, 'o Outbox')
        self.task_key(b'o', 'Outbox', 'n New')

    def queue_note(self, text):
        self.task_key(b'n', 'Enter review')
        self.task_key(b'\x1b[200~' + text.encode() + b'\x1b[201~', 'Enter review')
        self.task_key(b'\r', 'y Queue', 'Review')
        self.task_key(b'y', 'Queued', 'n New')

    def test_outbox_manual_pickup(self):
        self.record('review')
        original = self.cli('status')
        for size in PHONES:
            before = self.pending_ids()
            self.open_outbox(size)
            self.task_key(b'n', 'Enter review')
            self.task_key(b'oqi' + LEFT + RIGHT + DOWN + UP, 'oqi')
            self.task_key(b'\x1b', 'Draft kept')
            self.task_key(LEFT, '> 1 review')
            self.task_key(b'on', 'oqi')
            self.task_key(b' first\r', 'Review', 'oqi first')
            self.task_key(RIGHT + DOWN + b'\r', 'y Queue')
            self.assertEqual(self.pending_ids(), before)
            self.task_key(b'y', 'Queued', 'n New')
            self.finish()
            key, = self.pending_ids()
            self.assertEqual(self.outbox('read', '--id', key),
                             dict(track='weaver', id=key, text='oqi first', acknowledged=False))
            self.assertEqual(self.pending_ids(), [key])
            self.open_outbox(size)
            self.task_key(RIGHT, 'Queued', 'oqi first')
            for changed in [True, False]:
                result = self.outbox('ack', '--id', key)
                self.assertEqual(result, dict(id=key, acknowledged=True, changed=changed))
            self.screen.wait(('Acknowledged', 'oqi first'))
            self.task_key(LEFT, 'Acknowledged', 'n New')
            self.task_key(LEFT, '> 1 review')
            self.finish()
            self.assertEqual(self.pending_ids(), [])
            self.assertTrue(self.outbox('read', '--id', key)['acknowledged'])
            self.assertEqual(self.cli('status'), original)
            self.assertEqual(self.replies('read'), [])

    def reject_reference(self, key, *options):
        for action in ['read', 'ack']:
            result = sp.run([self.binary, 'outbox', action, '--id', key, *options], cwd=self.repo,
                            env=self.env, capture_output=True, timeout=4)
            self.assertNotEqual(result.returncode, 0)
            self.assertEqual(result.stdout, b'')
            self.assertNotIn(b'Private note', result.stderr)

    def test_outbox_scope_and_stale_references(self):
        other = self.track.parent / 'zeta'
        other.mkdir()
        (other / 'README.md').write_text((self.track / 'README.md').read_text().replace('Weaver', 'Zeta'))
        self.task_screen((32, 10), '> Weaver')
        self.task_key(RIGHT, 'o Outbox')
        self.task_key(b'o', 'Outbox · weaver')
        self.queue_note('Private note')
        self.task_key(b'nDraft A\x1b', 'Draft kept')
        key, = self.pending_ids()
        self.task_key(LEFT, '> Goals & Plan')
        self.task_key(LEFT, '> Weaver')
        self.task_key(DOWN + RIGHT, 'Zeta / Overview')
        frame = self.task_key(b'o', 'Outbox · zeta', 'No feedback queued')
        self.assertNotIn('Private', frame)
        self.assertNotIn('Draft', frame)
        self.queue_note('Private note')
        second, = self.pending_ids('--track', 'zeta')
        self.assertNotEqual(key, second)
        self.reject_reference(key, '--track', 'zeta')
        for stale in [second, '0' * 64, key[:-1], key + '0']:
            self.reject_reference(stale)
        self.task_key(LEFT, 'Zeta / Overview')
        self.task_key(LEFT + UP + RIGHT, 'Weaver / Overview')
        self.task_key(b'on', 'Draft A')
        self.task_key(b'\x1b', 'Draft kept')
        self.finish()
        self.assertEqual(self.pending_ids(), [key])
        self.assertEqual(self.pending_ids('--track', 'zeta'), [second])
        self.assertEqual(self.outbox('read', '--track', 'zeta', '--id', second)['track'], 'zeta')
        original = self.repo
        self.repo = self.home / 'independent'
        self.repo.mkdir()
        self.command('git', 'init', '-q')
        shutil.copytree(original / '.weaver', self.repo / '.weaver')
        self.assertEqual(self.pending_ids(), [])
        self.reject_reference(key)
        self.repo = original
        self.assertEqual(self.pending_ids(), [key])
        self.assertFalse(any(b'Private note' in p.read_bytes() for p in self.repo.rglob('*') if p.is_file()))

    def test_outbox_corruption_and_private_modes(self):
        self.record('review')
        self.open_outbox((32, 10))
        self.queue_note('Private note')
        self.finish()
        key, = self.pending_ids()
        path, = self.home.glob('**/*-outbox-v1-*/state.json')
        self.assertEqual(path.parent.stat().st_mode & 0o777, 0o700)
        self.assertEqual(path.stat().st_mode & 0o777, 0o600)
        original = path.read_bytes()
        path.chmod(0o644)
        self.reject_reference(key)
        path.chmod(0o600)
        path.write_bytes(original.replace(b'Private note', b'Private note changed'))
        damaged = path.read_bytes()
        self.reject_reference(key)
        self.open_outbox((32, 10))
        self.screen.wait(('Outbox unavailable',))
        self.task_key(b'nRetain me\r', 'y Queue')
        self.task_key(b'y', 'draft kept', 'Retain me')
        self.assertEqual(path.read_bytes(), damaged)
        path.write_bytes(original)
        self.task_key(b'\ry', 'Queued · Retain me')
        self.finish()
        self.assertEqual(len(self.pending_ids()), 2)
        self.assertEqual(self.outbox('read', '--id', key)['text'], 'Private note')

    def test_outbox_resize_paste_and_review(self):
        self.record('choice', event='Daniel decision: Ready?')
        for size in PHONES:
            self.open_outbox(size)
            self.task_key(b'n\r', 'Write feedback first')
            self.task_key(b'Keep', 'Keep')
            for invalid in [b'\nunsafe', b'x' * 4097]:
                self.task_key(b'\x1b[200~' + invalid + b'\x1b[201~', 'Plain text only', 'Keep')
            self.task_key(b'\r', 'y Queue')
            self.screen.reset((20, 5))
            self.resize(20, 5)
            self.screen.wait(('Resize for Outbox',))
            self.task_key(b'yother\rq', 'Resize for Outbox')
            self.screen.reset(size)
            self.resize(*size)
            frame = self.screen.wait(('Keep', 'Enter review'))
            self.assertNotIn('other', frame)
            self.assertEqual(self.pending_ids(), [])
            self.task_key(b'\x1b', 'Draft kept')
            self.task_key(LEFT, 'NEEDS INPUT')
            self.task_key(b'i\rr', 'Enter save')
            self.task_key(b'oq', 'oq', 'Enter save')
            self.task_key(b'\x1b', 'Draft kept')
            self.finish()
            self.assertEqual(self.pending_ids(), [])
            self.assertEqual(self.replies('read'), [])

    def another_viewer(self):
        peer = copy.copy(self)
        peer.master, peer.slave = pty.openpty()
        self.addCleanup(os.close, peer.master)
        self.addCleanup(os.close, peer.slave)
        peer.original = termios.tcgetattr(peer.slave)
        return peer

    def test_outbox_concurrent_composers_and_receipts(self):
        self.record('review')
        original = self.cli('status')
        peer = self.another_viewer()
        self.open_outbox(PHONES[0])
        peer.open_outbox(PHONES[1])
        for viewer in (self, peer):
            viewer.task_key(b'nSame note\r', 'Review', 'Same note')
        for viewer in (self, peer):
            os.write(viewer.master, b'y')
        for viewer in (self, peer):
            viewer.screen.wait(('Queued', 'n New'))
        first, second = self.pending_ids()
        self.assertNotEqual(first, second)
        for viewer, value in [(self, 'Local one'), (peer, 'Local two')]:
            viewer.task_key(b'n' + value.encode() + b'\r', 'Review', value)
        lock, = self.home.glob('**/*-feedback-lock-v1/state.lock')
        with lock.open() as handle:
            fcntl.flock(handle, fcntl.LOCK_EX)
            for viewer in (self, peer):
                os.write(viewer.master, b'y')
            processes = [sp.Popen([self.binary, 'outbox', 'ack', '--id', first], cwd=self.repo,
                                  env=self.env, stdout=sp.PIPE, stderr=sp.PIPE) for _ in range(2)]
            self.assertEqual(self.pending_ids(), [first, second])
        results = []
        for child in processes:
            output, error = child.communicate(timeout=4)
            self.assertEqual(child.returncode, 0, error)
            results.append(json.loads(output)['changed'])
        self.assertEqual(sorted(results), [False, True])
        for viewer, value in [(self, 'Local one'), (peer, 'Local two')]:
            viewer.screen.wait(('> Queued · ' + value, 'n New'))
            viewer.task_key(RIGHT, value, 'Queued')
            viewer.finish()
        still, *others = self.pending_ids()
        self.assertEqual(still, second)
        self.assertCountEqual([self.outbox('read', '--id', k)['text'] for k in others], ['Local one', 'Local two'])
        self.assertEqual(self.cli('status'), original)

    def test_outbox_long_feedback_and_exact_ack(self):
        self.record('review')
        body = 'Long wording ' * 45 + 'Last line ø'
        for size in PHONES:
            self.open_outbox(size)
            self.queue_note('First')
            self.queue_note(body)
            first, last = self.pending_ids()
            self.task_key(UP, '> Queued · First')
            self.task_key(DOWN, '> Queued · Long')
            self.task_key(RIGHT, 'Queued', 'Long wording')
            self.task_key(DOWN * 24, 'Last line ø')
            self.outbox('ack', '--id', first)
            self.assertEqual(self.pending_ids(), [last])
            self.task_key(LEFT, 'Acknowledged · First', '> Queued · Long')
            self.assertEqual(self.outbox('read', '--id', last)['text'], body)
            self.outbox('ack', '--id', last)
            self.finish()

    def test_outbox_missing_snapshot_and_archived_track(self):
        self.record('review')
        self.open_outbox((32, 10))
        self.queue_note('Private note')
        key, = self.pending_ids()
        path, = self.home.glob('**/*-outbox-v1-*/state.json')
        saved = path.read_bytes()
        self.task_key(b'nKeep this\r', 'y Queue')
        path.unlink()
        self.reject_reference(key)
        self.task_key(b'y', 'draft kept', 'Keep this')
        self.assertFalse(path.exists())
        path.write_bytes(saved)
        path.chmod(0o600)
        self.task_key(b'\r', 'y Queue')
        source = self.track / 'README.md'
        source.write_text(source.read_text().replace('archived: false', 'archived: true'))
        self.task_key(b'y', 'draft kept', 'Keep this')
        self.reject_reference(key)
        self.assertEqual(path.read_bytes(), saved)
        self.task_key(b'\x1b', 'n Edit')
        self.finish()

    def test_outbox_refuses_checkout_data_root(self):
        self.env.update(HOME=str(self.repo), XDG_DATA_HOME=str(self.repo))
        self.task_screen((32, 10), '> Weaver')
        self.task_key(RIGHT, 'o Outbox')
        self.task_key(b'onNo export\r', 'y Queue')
        self.task_key(b'y', 'draft kept', 'No export')
        self.assertFalse(list(self.repo.rglob('*-outbox-v1-*')))
        self.task_key(b'\x1b', 'n Edit')
        self.finish()
