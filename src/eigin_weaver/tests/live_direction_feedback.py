"""Section feedback uses the ordinary private Outbox and leaves reading in place."""
import json

from live_track_arrows import UP, DOWN, RIGHT, LEFT

PHONES = [(32, 10), (49, 13)]


class DirectionFeedback:
    def pending_feedback(self):
        result = json.loads(self.run_weaver('outbox', 'pending'))
        self.assertEqual(list(result), ['pending'])
        return result['pending']

    def read_feedback(self, key):
        return json.loads(self.run_weaver('outbox', 'read', '--id', key))

    def feedback_menu(self, size, path):
        self.start_viewer(size, 'Tracks', '--progress', path)
        self.arrow(RIGHT, '> Goals & Plan')
        self.arrow(RIGHT, '> Goal')

    def check_section(self, section, marker):
        self.arrow(RIGHT, marker, 'f Feedback')
        if section == 'Milestones':
            self.arrow(UP, '> Another idea')
        if section == 'Constraints':
            self.arrow(DOWN, 'Limit 1')
            self.assertIn('Limit 1', self.frames.current[1])
        before = self.frames.current[:-1]
        previous = self.pending_feedback()
        self.arrow('f', 'Outbox · weaver', section, 'Enter review')
        self.arrow('Consider this\r', 'Review', f'[{section}] Consider this', 'y Queue')
        self.arrow(RIGHT + DOWN + '\r', 'y Queue')
        self.assertEqual(previous, self.pending_feedback())
        self.arrow('y', 'Queued', 'f Feedback')
        self.assertEqual(before, self.frames.current[:-1])
        ids = self.pending_feedback()
        self.assertEqual(ids[:-1], previous)
        key = ids[-1]
        self.assertRegex(key, '^[0-9a-f]{64}$')
        self.assertEqual(self.read_feedback(key), dict(track='weaver', id=key,
                         text=f'[{section}] Consider this', acknowledged=False))
        self.assertEqual(ids, self.pending_feedback())
        self.arrow(LEFT, '> ' + section)
        return key

    def test_direction_feedback_pickup(self):
        path = self.structured_file()
        self.plan['constraints'] = [f'Limit {n}' for n in range(16)]
        self.publish_edit()
        original = path.read_bytes()
        discussion = self.cli('read')
        for size in PHONES:
            self.feedback_menu(size, path)
            keys = [self.check_section('Goal', 'Understand the work.')]
            for section, marker in [('Constraints', 'Limit 0'), ('Strategy', 'Keep context'),
                                    ('Milestones', '> Current: See progress')]:
                self.arrow(DOWN, '> ' + section)
                keys.append(self.check_section(section, marker))
            self.close()
            self.assertEqual(self.pending_feedback(), keys)
            for key in keys:
                self.run_weaver('outbox', 'ack', '--id', key)
                self.assertTrue(self.read_feedback(key)['acknowledged'])
            self.assertEqual(path.read_bytes(), original)
            self.assertEqual(self.cli('read'), discussion)

    def test_direction_feedback_cancel_and_drafts(self):
        path = self.structured_file()
        for size in PHONES:
            self.start_viewer(size, 'Tracks', '--progress', path)
            self.arrow(RIGHT, '> Goals & Plan')
            self.arrow('onOriginal note\r', 'y Queue')
            self.arrow('y', 'Queued · Original note')
            key, = self.pending_feedback()
            old = self.read_feedback(key)
            self.arrow('nGeneral draft\x1b', 'Draft kept')
            self.arrow(LEFT, '> Goals & Plan')
            self.arrow(RIGHT, '> Goal')
            self.arrow(RIGHT, 'f Feedback')
            self.arrow('f', 'Enter review')
            self.arrow('\x1b', 'Cancelled', 'Understand the work.')
            self.arrow('fFirst draft\r', '[Goal] First draft', 'y Queue')
            self.arrow('\x1b', 'Enter review', 'First draft')
            self.arrow('\x1b', 'Draft kept', 'Understand the work.')
            self.arrow(LEFT, '> Goal')
            self.arrow(DOWN, '> Constraints')
            self.arrow(RIGHT, 'Keep it local.')
            self.keys('f')
            self.assertNotIn('First draft', self.expect('Constraints', 'Enter review'))
            self.arrow('Second draft\x1b', 'Draft kept', 'Keep it local.')
            self.arrow(LEFT, '> Constraints')
            self.arrow(UP, '> Goal')
            self.arrow(RIGHT, 'Understand the work.')
            self.arrow('f\r', '[Goal] First draft', 'y Queue')
            self.assertEqual(self.pending_feedback(), [key])
            self.arrow('y', 'Queued', 'Understand the work.')
            self.arrow(LEFT, '> Goal')
            self.arrow(LEFT, '> Goals & Plan')
            self.arrow('on', 'General draft')
            self.arrow('\x1b', 'Draft kept')
            self.close()
            first, second = self.pending_feedback()
            self.assertEqual(first, key)
            self.assertEqual(self.read_feedback(first), old)
            self.assertEqual(self.read_feedback(second)['text'], '[Goal] First draft')
            for ref in [first, second]:
                self.run_weaver('outbox', 'ack', '--id', ref)

    def test_direction_feedback_acceptance_and_nested_views(self):
        path = self.structured_file()
        self.viewer(PHONES[0], 'Tracks', '--progress', path)
        request = self.send('Private feedback')
        self.ack(request)
        self.propose(request, 'Accepted direction')
        self.expect('not agreed')
        self.arrow('a', 'Confirm wording')
        self.arrow('y', 'Agreed')
        self.wait_status('accepted')
        self.close()
        accepted = self.cli('read')
        for size in PHONES:
            self.feedback_menu(size, path)
            self.arrow(DOWN * 3, '> Milestones')
            self.arrow(RIGHT, 'f Feedback', 'Current: See progress')
            self.arrow('c', 'Plan checkpoint')
            self.arrow('f', 'Plan checkpoint')
            self.arrow(LEFT, 'f Feedback')
            self.arrow(RIGHT, 'Linked tasks')
            self.arrow('f', 'Linked tasks')
            self.arrow(LEFT, 'f Feedback')
            self.arrow('fNo automatic edits\r', '[Milestones] No automatic edits')
            self.arrow('y', 'Queued', 'Current: See progress')
            self.close()
            self.assertEqual(self.cli('read'), accepted)
            key, = self.pending_feedback()
            self.assertEqual(self.read_feedback(key)['text'], '[Milestones] No automatic edits')
            self.run_weaver('outbox', 'ack', '--id', key)
