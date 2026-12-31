"""Read replies with a separate CLI process under the fixture's private HOME."""

import json
import os
import pty
import subprocess
import time


class InboxActions:
    def cli(self, *args):
        return subprocess.check_output([self.binary, *args], env=self.env, cwd=self.repo)

    def replies(self, *args):
        return json.loads(self.cli('reply', *args))['replies']

    def enter_question(self, width, height):
        self.start(width, height)
        self.expect('i Inbox')
        os.write(self.master, b'i\r')
        self.expect('r Reply')

    def test_inbox_open_task_and_return(self):
        self.record('timer')
        self.record('first', event='Daniel decision: Which day?')
        self.record('second', '--hold', 'Needs input: Choose scope')
        for width, height in ((32, 10), (49, 13)):
            self.task_screen((width, height), 'i Inbox (2)')
            self.task_key(b'i\x1b[B\r', 'r Reply')
            self.task_key(b'o', 'second · Needs input', 'scroll')
            self.task_key(b'\x1b', 'r Reply', 'Open task', 'Choose scope')
            self.task_key(b'\x1b', '> Choose scope')
            self.task_key(b'\x1b', 'f Finished', '> 1 timer')
            self.finish()

    def test_inbox_save_read_and_restart(self):
        self.record('choice', event='Daniel decision: Which day?')
        self.record('scope', '--hold', 'Needs input: Choose scope')
        original = self.cli('status')
        state = next(self.home.rglob('state.json'))
        before = state.read_bytes()
        for width, height, answer in ((32, 10, 'Friday q'), (49, 13, 'Kort svar ø')):
            self.enter_question(width, height)
            os.write(self.master, b'r\x1b[200~' + answer.encode() + b'\x1b[201~')
            self.expect('Enter save', answer)
            os.write(self.master, b'\x1b')
            self.expect('Draft kept')
            os.write(self.master, b'r')
            self.expect(answer)
            os.write(self.master, b'\r')
            self.expect('Saved locally · Not sent')
            self.finish()
            reply = self.replies('pending')[-1]
            self.assertEqual(reply['answer'], answer)
            self.assertFalse(reply['received'])
            self.assertEqual(self.replies('read', '--id', reply['id']), [reply])
            self.assertEqual(self.cli('status'), original)
            self.assertEqual(state.read_bytes(), before)
        self.assertEqual([r['target']['task'] for r in self.replies('pending')], ['choice', 'scope'])
        self.task_screen((32, 10), 'i Inbox (0)', 'Reply saved', 'Held · Saved')
        self.assertNotIn('NEEDS', ''.join(self.screen.current))
        frame = self.task_key(b'1', 'Saved locally', '← Esc')
        self.assertNotIn('Which', frame)
        self.finish()
        self.command(self.binary, 'check', '--event', 'choice:1:Daniel decision: Which day?')
        self.assertEqual(len(self.replies('pending')), 1)
        self.assertFalse(self.replies('read')[0]['current'])

    def test_inbox_stale_editor_keeps_exact_draft(self):
        self.record('choice', event='Daniel decision: Which day?')
        self.command(self.binary, 'check')
        self.enter_question(32, 10)
        os.write(self.master, b'r\x1b[200~Friday\x1b[201~')
        self.expect('Friday')
        self.command(self.binary, 'disposition', '--id', 'choice', '--revision', '1',
                     '--evidence', 'Revised wait', 'wait', '--next', 'Verify restart',
                     '--event', 'Daniel decision: Which day?', '--deadline', '2099-01-01T00:00:00Z')
        os.write(self.master, b'\r')
        self.expect('Changed')
        self.repaint('Changed · draft kept')
        os.write(self.master, b'\x1b')
        self.expect('d Drafts')
        os.write(self.master, b'd')
        self.expect('rev 1', 'Friday')
        self.repaint('read only', 'Friday')
        os.write(self.master, b'\x1b')
        self.expect('d Drafts')
        os.write(self.master, b'\rr')
        self.expect('Enter save')
        self.assertNotIn(b'Friday', self.repaint('Enter save'))
        os.write(self.master, b'\x1b')
        self.expect('r Reply')
        self.finish()
        self.assertEqual(self.replies('read'), [])

    def test_inbox_competing_editors(self):
        self.record('choice', event='Daniel decision: Which day?')
        self.enter_question(32, 10)
        os.write(self.master, b'rMonday')
        self.expect('Enter save')
        first = self.master, self.slave, self.process
        self.addCleanup(first[2].kill)
        self.master, self.slave = pty.openpty()
        self.addCleanup(os.close, self.master)
        self.addCleanup(os.close, self.slave)
        self.enter_question(49, 13)
        os.write(self.master, b'rFriday\r')
        self.expect('Saved locally')
        os.write(first[0], b'\r')
        self.finish()
        self.master, self.slave, self.process = first
        self.expect('Changed')
        self.repaint('draft kept', 'Monday')
        os.write(self.master, b'\x1b')
        self.expect('d Drafts')
        self.finish()
        self.assertEqual([r['answer'] for r in self.replies('read')], ['Friday'])

    def test_inbox_same_revision_event_blocks_reply(self):
        event = 'Daniel decision: Which day?'
        self.record('choice', event=event)
        self.enter_question(32, 10)
        os.write(self.master, b'rq\x1b[200~discard\nthis\x1b[201~')
        self.expect('Plain text only')
        self.command(self.binary, 'check', '--event', 'choice:1:' + event)
        os.write(self.master, b'\r')
        self.expect('Changed')
        frame = self.repaint('> q', 'draft kept')
        self.assertNotIn(b'discard', frame)
        os.write(self.master, b'\x1b')
        self.expect('No questions waiting')
        self.finish()
        self.assertEqual(self.replies('read'), [])

    def test_inbox_open_task_without_reply(self):
        self.record('choice', event='Daniel decision: Review /private/hidden.jsonl')
        self.task_screen((32, 10), 'i Inbox (1)')
        frame = self.task_key(b'i\r', 'No verified Herdr pane', 'o Open task')
        self.assertNotIn('jsonl', frame)
        self.assertNotIn('Reply', frame)
        frame = self.task_key(b'ro', 'choice · Overdue', 'Private text hidden')
        self.assertNotIn('jsonl', frame)
        self.finish()

    def test_inbox_corrupt_store_never_offers_a_second_reply(self):
        self.record('choice', event='Daniel decision: Which day?')
        self.enter_question(32, 10)
        os.write(self.master, b'rMonday\r')
        self.expect('Saved locally')
        path = next(self.home.glob('**/*-inbox-replies-v1/state.json'))
        self.assertEqual(path.stat().st_mode & 0o777, 0o600)
        path.write_text('{}')
        self.expect('unavailable')
        os.write(self.master, b'\r')
        self.expect('No verified Herdr pane')
        frame = self.repaint('o Open task', 'Replies unavailable')
        self.assertNotIn(b'r Reply', frame)
        os.write(self.master, b'ro')
        self.expect('Check reply')
        self.finish()
        failed = subprocess.run([self.binary, 'reply', 'pending'], cwd=self.repo,
                                env=self.env, capture_output=True)
        self.assertNotEqual(failed.returncode, 0)
        self.assertEqual(failed.stdout, b'')
        self.assertEqual(path.read_text(), '{}')

    def test_inbox_hidden_draft_cannot_save(self):
        self.record('choice', event='Daniel decision: Which day?')
        self.enter_question(32, 10)
        os.write(self.master, b'r\x1b[200~Monday\x1b[201~')
        self.expect('Enter save', 'Monday')
        self.resize(32, 5)
        self.expect('Resize to edit')
        os.write(self.master, b'other\r')
        time.sleep(.15)
        self.resize(32, 10)
        frame = self.expect('Enter save', 'Monday')
        self.assertNotIn(b'other', frame)
        self.assertEqual(self.replies('read'), [])
        os.write(self.master, b'\x1b')
        self.expect('Draft kept')
        self.finish()

    def test_inbox_reverse_link_preserves_selection_and_scroll(self):
        self.record('first', event='Daniel decision: First question?')
        self.record('timer')
        self.command(self.binary, 'record', '--track', 'weaver', '--id', 'choice', '--owner', 'Ops',
                     '--hold', 'Needs input: Choose scope', '--event', 'ready', '--deadline', '2020-01-02T03:04:05Z',
                     '--next', 'Review options ' * 40 + 'Verify restart')
        for width, height in ((32, 10), (49, 13)):
            self.task_screen((width, height), 'i Inbox (2)')
            self.task_key(b'3', 'i Open in Inbox', '← Esc')
            self.visit_link(width, height)
            self.task_key(b'\x1b', 'NEEDS INPUT: Choose scope', '↑↓')
            self.task_key(b'\x1b[B' * 24, 'Verify restart')
            self.visit_link(width, height)
            self.task_key(b'\x1b', 'Verify restart')
            self.task_key(b'\x1b', 'f Finished', '> 3 choice')
            self.task_key(b'i', 'Esc Tasks', 'First question?', 'Choose scope')
            self.finish()

    def visit_link(self, width, height):
        self.task_key(b'i', 'r Reply')
        for size in [(width + 1, height), (width, height)]:
            self.screen.reset(size)
            self.resize(*size)
            self.screen.wait(('Task: choice', 'Choose scope', 'Open task'))

    def test_inbox_reverse_link_draft_and_saved_answer(self):
        self.record('first', '--hold', 'Needs input: Choose scope')
        self.record('second', event='Daniel decision: Choose scope')
        self.task_screen((32, 10), 'i Inbox (2)')
        self.task_key(b'2i', 'r Reply', 'Task: second')
        self.task_key(b'riq', 'Enter save', '> iq')
        self.task_key(b'\x1b', 'Draft kept')
        self.task_key(b'o', '← Esc')
        self.task_key(b'\x1b', 'f Finished')
        self.task_key(b'2ir', 'Enter save', '> iq')
        self.task_key(b'\r', 'Saved locally', '← Esc')
        frame = self.task_key(b'i', '← Esc', 'Saved locally')
        self.assertNotIn('OpeninInbox', frame.replace(' ', ''))
        self.finish()
        reply, = self.replies('pending')
        self.assertEqual((reply['target']['task'], reply['answer']), ('second', 'iq'))

    def test_inbox_reverse_link_rechecks_event_before_refresh(self):
        event = 'Daniel decision: Choose scope'
        self.record('first', event=event)
        self.record('second', event=event)
        self.start(49, 13)
        self.expect('i Inbox (2)')
        os.write(self.master, b'2')
        self.expect('↑↓')
        self.command(self.binary, 'check', '--event', 'second:1:' + event)
        os.write(self.master, b'i')
        frame = self.expect('Review the update')
        self.assertNotIn(b'Reply', frame)
        frame = self.repaint('second · Overdue', 'Review the update')
        self.assertNotIn(b'Open in Inbox', frame)
        self.finish()
