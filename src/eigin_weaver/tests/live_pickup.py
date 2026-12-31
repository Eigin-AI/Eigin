"""Saved text, watcher references and explicit local receipts are independent."""

import json
import os
import subprocess


class PickupCases:
    def save_decision(self, width, height, task='self-host-585'):
        self.record(task, '--attempts', '0', event='Daniel decision: Choose scope')
        self.enter_question(width, height)
        os.write(self.master, b'rLocal answer\r')
        self.expect('Saved locally')
        self.repaint('No questions waiting', 'Esc Tasks')
        return self.replies('pending')[0]['id']

    def reference(self, floor=0):
        data = json.loads(self.cli('reply', 'pickup', '--after', str(floor)))
        self.assertEqual(set(data), {'version', 'pending'})
        if data['pending'] is not None:
            self.assertEqual(set(data['pending']), {'id', 'revision'})
            self.assertGreater(data['pending']['revision'], floor)
            return data['pending']['id']

    def reject_ack(self, key):
        result = subprocess.run([self.binary, 'reply', 'ack', '--id', key],
                                cwd=self.repo, env=self.env, capture_output=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(result.stdout, b'')

    def rearm_decision(self):
        self.command(self.binary, 'check')
        self.command(self.binary, 'disposition', '--id', 'self-host-585', '--revision', '1',
                     '--evidence', 'Rechecked', 'wait', '--next', 'Review',
                     '--event', 'Daniel decision: Choose scope', '--deadline', '2099-01-01T00:00:00Z')

    def test_pickup_receipt_survives_rearm(self):
        key = self.save_decision(32, 10)
        self.assertIsNone(self.reference(1))
        self.assertEqual(self.reference(), key)
        status = self.cli('status')
        self.assertFalse(self.replies('read', '--id', key)[0]['received'])
        self.assertEqual(self.reference(), key)
        self.reject_ack('0' * 64)
        for changed in (True, False):
            ack = json.loads(self.cli('reply', 'ack', '--id', key))
            self.assertEqual(ack, dict(id=key, received=True, changed=changed))
        self.assertEqual(status, self.cli('status'))
        self.assertIsNone(self.reference())
        self.assertEqual(self.replies('pending'), [])
        self.expect('acknowledged')
        os.write(self.master, b'\x1b')
        self.expect('Local ack')
        os.write(self.master, b'1')
        self.expect('← Esc')
        self.repaint('Locally acknowledged')
        self.finish()
        self.rearm_decision()
        self.reject_ack(key)
        self.assertTrue(self.replies('read', '--id', key)[0]['received'])
        self.task_screen((49, 13), 'i Inbox (1)', 'NEEDS INPUT')
        self.task_key(b'1', 'Earlier reply acknowledged locally', 'i Open in Inbox')
        self.task_key(b'irNew answer\r', 'Saved locally')
        fresh = self.reference(1)
        self.assertIsNotNone(fresh)
        self.assertNotEqual(fresh, key)
        self.cli('reply', 'ack', '--id', fresh)
        self.screen.wait(('acknowledged',))
        self.finish()

    def test_pickup_only_exact_ops_decision(self):
        key = self.save_decision(49, 13, 'other')
        self.assertIsNone(self.reference())
        self.reject_ack(key)
        self.finish()

    def test_pickup_stale_unread_answer_cannot_be_acknowledged(self):
        key = self.save_decision(32, 10)
        self.finish()
        self.rearm_decision()
        self.reject_ack(key)
        self.assertIsNone(self.reference())
        self.assertFalse(self.replies('read')[0]['received'])

    def test_pickup_receipt_in_finished_result(self):
        key = self.save_decision(49, 13)
        self.finish()
        self.cli('reply', 'ack', '--id', key)
        self.command(self.binary, 'check')
        self.command(self.binary, 'disposition', '--id', 'self-host-585', '--revision', '1',
                     '--evidence', 'Checked outcome', 'complete')
        self.start(32, 10)
        self.expect('f Finished')
        os.write(self.master, b'f\r')
        self.expect('Local ack · reply rev 1', 'Evidence: Checked outcome')
        self.finish()
