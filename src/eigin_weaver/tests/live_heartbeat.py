"""Exercise the dashboard and blocker with the real local CLI and PTY."""
import json
import os
import subprocess
import time


class HeartbeatCases:
    def inspect_track(self):
        return json.loads(self.cli('heartbeat', 'inspect'))

    def block_args(self):
        return ['heartbeat', 'block', '--revision', '1', '--question', 'Which release?',
                '--why', 'No safe default', '--recommend', 'Wait', '--resume', 'Test it']

    def decision(self):
        self.record('self-host-585', '--attempts', '0', event='Daniel decision: Which release?')

    def test_heartbeat_exact_block_reply_and_ack(self):
        self.decision()
        original = self.cli('status')
        self.assertEqual(self.inspect_track()['gate'], 'clear')
        args = self.block_args()
        with self.assertRaises(subprocess.CalledProcessError):
            self.cli(*args[:5], 'Wrong?', *args[6:])
        first = self.cli(*args)
        self.assertEqual(first, self.cli(*args))
        self.assertEqual(self.inspect_track()['gate'], 'blocked')
        self.start(32, 10)
        self.expect('Blocked · Inbox', 'Inbox (1)')
        os.write(self.master, b'i')
        self.expect('Track blocked')
        os.write(self.master, b'\r')
        self.expect('No safe default', 'Recommend: Wait', 'Resume: Test it')
        os.write(self.master, b'rWait\r')
        self.expect('Saved locally')
        self.assertEqual(self.inspect_track()['gate'], 'clear')
        self.cli('reply', 'ack', '--id', self.reference())
        self.assertEqual(self.inspect_track()['gate'], 'clear')
        self.assertEqual(original, self.cli('status'))
        with self.assertRaises(subprocess.CalledProcessError):
            self.cli(*args)

    def test_heartbeat_release_and_replacement(self):
        self.decision()
        token = json.loads(self.cli(*self.block_args()))['blocker']
        release = ['heartbeat', 'release', '--id', token]
        self.cli(*release)
        self.assertEqual(self.inspect_track()['gate'], 'clear')
        self.cli(*self.block_args())
        with self.assertRaises(subprocess.CalledProcessError):
            self.cli(*release)
        self.rearm_decision()
        self.assertEqual(self.inspect_track()['gate'], 'clear')
        self.start(49, 13)
        self.expect('Inbox (1)')
        os.write(self.master, b'i\r')
        self.expect('Choose scope')

    def test_heartbeat_inactive_and_hold(self):
        self.assertEqual(self.inspect_track()['gate'], 'clear')
        self.assertIsNone(self.inspect_track()['revision'])
        self.record('self-host-585', '--hold', 'Explicit pause')
        self.assertEqual(self.inspect_track()['gate'], 'paused')
        track = self.track / 'README.md'
        track.write_text(track.read_text().replace('archived: false', 'archived: true'))
        self.assertEqual(self.inspect_track()['gate'], 'inactive')

    def test_heartbeat_uncertain_delivery(self):
        self.record('self-host-585', '--unknown-delivery')
        self.assertEqual(self.inspect_track()['gate'], 'unknown')

    def test_heartbeat_phone_status_and_stale_sample(self):
        self.record('unrelated')
        info = self.inspect_track()
        self.assertFalse(info['duty'])
        path = self.home / 'activity'
        for width, height, status, age, expected in (
                (32,10,'idle',0,'Idle for 57s'), (49,13,'active',0,'Work in progress'),
                (32,10,'idle',25,'Activity pending'),(32,10,'cooldown',0,'Waiting before next check')):
            path.write_text(json.dumps(dict(scope=info['scope'],at=time.time()-age,status=status,seconds=57)))
            path.chmod(0o600)
            self.start(width,height,'--heartbeat',str(path))
            self.expect(expected,'Inbox (0)')
            self.finish()
