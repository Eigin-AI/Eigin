"""Read the track end to end using only arrows, with and without local duties."""

import json
import subprocess as sp
from pathlib import Path

UP, DOWN, RIGHT, LEFT = ('\x1b[' + c for c in 'ABCD')


class TrackArrows:
    def arrow(self, key, *words):
        self.keys(key)
        self.expect(*words)

    def structured_file(self):
        path = self.plan_file()
        self.plan.update(goal='Understand the work.', constraints=['Keep it local.', 'Ask before sharing.'])
        self.publish_edit()
        return path

    def read_entry(self, heading, *content):
        self.arrow(RIGHT, *content)
        rows = self.frames.current
        self.assertEqual(rows[0].strip(), heading)
        self.assertNotRegex(''.join(rows), r'Proposal|Proposed|Accepted|Agreed|Reviewed|Authored')
        if heading != 'Milestones':
            self.assertIn(content[0], rows[1])

    def read_route(self, size):
        self.read_entry('Weaver / Goals & Plan', '> Goal', 'Constraints', 'Strategy', 'Milestones')
        self.read_entry('Goal', 'Understand the work.')
        self.arrow(LEFT, '> Goal', 'Milestones')
        self.arrow(DOWN, '> Constraints')
        self.read_entry('Constraints', 'Keep it local.', 'Ask before sharing.')
        self.arrow(LEFT, '> Constraints')
        self.arrow(DOWN, '> Strategy')
        self.read_entry('Strategy', 'Keep context in reach.')
        self.arrow(LEFT, '> Strategy')
        self.arrow(DOWN, '> Milestones')
        self.read_entry('Milestones', '> Current: See progress')
        self.keys('p')
        frame = self.expect('> Current: See progress')
        self.assertNotIn('Outline', frame)
        self.arrow(UP, '> Another idea')
        self.arrow(RIGHT, 'No linked tasks', '> Remaining work (0)')
        self.arrow(LEFT, '> Another idea')
        self.arrow(DOWN, '> Current: See progress')
        self.arrow(RIGHT, '> Inspect the change')
        self.arrow(RIGHT, 'Task evidence', 'Local commit reference')
        self.arrow(LEFT, '> Inspect the change')
        self.arrow(DOWN, '> Review the plan')
        self.arrow(RIGHT, 'Task evidence', 'Review the plan')
        self.arrow(LEFT, '> Review the plan')
        self.arrow(DOWN, '> Remaining work (1)')
        self.arrow(RIGHT, 'Check the result')
        self.arrow(LEFT, '> Remaining work (1)')
        self.arrow(LEFT, '> Current: See progress')
        self.arrow(LEFT, '> Milestones')
        self.arrow(LEFT, '> Goals & Plan')
        self.assert_size(size)

    def test_saved_workspace_across_restarts(self):
        saved = self.structured_file().read_bytes()
        self.doc.unlink()
        for checkpoint in (False, True):
            if checkpoint:
                self.baseline(json.dumps(dict(self.plan, goal='Reviewed goal')).encode())
            workspace = Path(self.run_weaver('start', '--print-dir').decode().strip())
            path = workspace / 'progress.json'
            path.write_bytes(saved)
            for size in [(32, 10), (49, 13)]:
                self.start_viewer(size, 'Tracks')
                self.arrow(RIGHT, '> Goals & Plan')
                self.read_route(size)
                self.close()
                self.assertEqual(path.read_bytes(), saved)

    def test_track_arrows_fresh_checkout(self):
        path = self.structured_file()
        self.baseline(path.read_bytes())
        path.unlink()
        projection = json.loads(self.run_weaver('progress'))
        for key in ['goal', 'constraints', 'proposed_strategy']:
            self.assertEqual(self.plan[key], projection[key])
        for size in [(32, 10), (49, 13)]:
            self.start_viewer(size, 'Tracks')
            self.arrow(RIGHT, '> Goals & Plan', 'No local task data')
            self.read_route(size)
            self.arrow(LEFT, '> Weaver')
            self.close()
        self.assertIsNone(self.cli('read')['current'])

    def test_track_arrows_with_tasks(self):
        path = self.structured_file()
        projection = self.projection()
        self.assertEqual(self.plan['goal'], projection['goal'])
        self.assertEqual(self.plan['constraints'], projection['constraints'])
        for name in ['first', 'second']:
            self.run_weaver('record', '--track', 'weaver', '--id', name, '--owner', 'Ops',
                            '--next', 'Read notes', '--event', 'report', '--deadline', '2099-01-02T03:04:05Z')
        before = self.run_weaver('status')
        for size in [(32, 10), (49, 13)]:
            self.start_viewer(size, 'Weaver / Tasks', '--progress', path)
            self.arrow(DOWN, '> 2 second')
            self.arrow(LEFT, '> Weaver')
            self.arrow(RIGHT, '> 2 second')
            self.arrow(UP, '> 1 first')
            self.arrow(UP, '> Goals & Plan')
            self.read_route(size)
            self.arrow(LEFT, '> Weaver')
            self.arrow(RIGHT, '> Goals & Plan')
            self.arrow(DOWN, '> 1 first')
            self.arrow(RIGHT, 'first · Waiting')
            self.arrow(LEFT, '> 1 first')
            self.close()
        self.assertEqual(before, self.run_weaver('status'))

    def test_track_arrows_empty_tasks_and_draft(self):
        path = self.plan_file()
        self.run_weaver('record', '--track', 'weaver', '--id', 'inspect', '--owner', 'Ops',
                        '--next', 'Read notes', '--event', 'report', '--deadline', '2020-01-02T03:04:05Z')
        self.run_weaver('check')
        self.run_weaver('disposition', '--id', 'inspect', '--revision', '1',
                        '--evidence', 'Phone verified', 'complete')
        for size in [(32, 10), (49, 13)]:
            self.viewer(size, 'Weaver / Tasks', '--progress', path)
            self.keys('rRetained draft')
            self.expect('Retained draft')
            self.keys('\x1b')
            self.expect_title('Goals & Plan')
            self.keys('\x1b')
            self.expect('No open tasks', '> Goals & Plan')
            self.arrow(RIGHT, '> Goal')
            self.arrow(DOWN, '> Constraints')
            self.arrow(DOWN, '> Strategy')
            self.arrow(DOWN, '> Milestones')
            self.read_entry('Milestones', '> Current: See progress')
            self.arrow(RIGHT, '> Inspect the change', 'Status: Complete')
            self.arrow(RIGHT, 'Task evidence', 'Phone verified')
            self.arrow(LEFT, '> Inspect the change')
            self.arrow(LEFT, '> Current: See progress')
            self.arrow(LEFT, '> Milestones')
            self.arrow(LEFT, '> Goals & Plan')
            self.keys('mr')
            self.expect('Retained draft')
            self.assertIsNone(self.cli('pending')['pending'])
            self.keys('\x1b')
            self.expect_title('Goals & Plan')
            self.close()

    def test_structured_legacy_and_empty_constraints(self):
        path = self.plan_file()
        self.assertNotIn('goal', self.projection())
        self.assertNotIn('constraints', self.projection())
        for size in [(32, 10), (49, 13)]:
            self.start_viewer(size, 'Tracks', '--progress', path)
            self.arrow(RIGHT, '> Goals & Plan')
            self.arrow(RIGHT, '> Goal')
            self.read_entry('Goal', 'Goal not provided')
            self.arrow(LEFT, '> Goal')
            self.arrow(DOWN, '> Constraints')
            self.read_entry('Constraints', 'Constraints not provided')
            self.close()
        self.plan['constraints'] = []
        self.publish_edit()
        self.assertEqual(self.projection()['constraints'], [])
        self.start_viewer((32, 10), 'Tracks', '--progress', path)
        self.arrow(RIGHT, '> Goals & Plan')
        self.arrow(RIGHT, '> Goal')
        self.arrow(DOWN, '> Constraints')
        self.read_entry('Constraints', 'No constraints listed')
        self.close()

    def test_structured_checkpoint_and_refresh(self):
        path = self.structured_file()
        before = self.snapshot_files()
        preview = self.first_preview((32, 10), 'Tracks', path)
        for text in ['Goal:Understandthework.', 'Constraints:', 'Keepitlocal.', 'Askbeforesharing.']:
            self.assertIn(text, preview)
        self.close()
        self.assertEqual(before, self.snapshot_files())
        self.baseline(path.read_bytes())
        self.start_viewer((49, 13), 'Tracks', '--progress', path)
        self.arrow(RIGHT, '> Goals & Plan')
        self.arrow(RIGHT, '> Goal')
        self.plan.update(goal='Show the work.', constraints=['Keep it local.', 'Ask first.'])
        self.publish_edit()
        self.arrow(RIGHT, 'Understand the work.')
        self.arrow(LEFT, '> Goal')
        self.arrow(DOWN, '> Constraints')
        self.arrow(DOWN, '> Strategy')
        self.arrow(DOWN, '> Milestones')
        self.arrow(RIGHT, 'Matches HEAD')
        self.keys('r')
        self.expect('Local differences', 'Refreshed')
        self.keys('c')
        self.expect('− Understand the work.', '+ Show the work.', '− Ask before sharing.', '+ Ask first.')
        self.arrow(LEFT, '> Current: See progress')
        self.arrow(LEFT, '> Milestones')
        self.arrow(UP, '> Strategy')
        self.arrow(UP, '> Constraints')
        self.arrow(RIGHT, 'Ask first.')
        self.arrow(LEFT, '> Constraints')
        self.arrow(UP, '> Goal')
        self.arrow(RIGHT, 'Show the work.')
        self.close()

    def test_structured_reader_keeps_agreement_private(self):
        path = self.structured_file()
        self.viewer((32, 10), 'Tracks', '--progress', path)
        request = self.send('Private feedback')
        self.ack(request)
        self.propose(request, 'Private accepted step')
        self.expect('not agreed')
        self.keys('a')
        self.expect('Confirm wording')
        self.keys('y')
        self.wait_status('accepted')
        self.close()
        original = self.cli('read')
        for size in [(32, 10), (49, 13)]:
            self.start_viewer(size, 'Tracks', '--progress', path)
            self.arrow(RIGHT, '> Goals & Plan')
            self.arrow(RIGHT, '> Goal')
            self.arrow(RIGHT, 'Understand the work.')
            self.keys('aypm\r')
            frame = self.expect('Understand the work.').replace(' ', '')
            for text in ['Proposal', 'Proposed', 'Private', 'Agreed', 'Keepworkmoving.', 'Outline', 'Yourfeedback']:
                self.assertNotIn(text, frame)
            self.close()
            self.assertEqual(original, self.cli('read'))
        self.assertNotIn('Private', json.dumps(self.projection()))
        self.assertNotIn('Private', self.first_preview((49, 13), 'Tracks', path))
        self.close()

    def test_structured_invalid_and_unreadable(self):
        path = self.plan_file()
        for key, value in [('goal', None), ('goal', ' '), ('goal', 'x' * 4097), ('goal', 'bad\x1b'),
                           ('constraints', None), ('constraints', 'prose'), ('constraints', ['']),
                           ('constraints', [1]), ('constraints', ['bad\r']), ('accepted', True)]:
            path.write_text(json.dumps({**self.plan, key: value}))
            with self.assertRaises(sp.CalledProcessError):
                self.projection()
        for blob, reason in [(None, 'No structured checkpoint'), (path.read_bytes(), 'Checkpoint unreadable')]:
            self.baseline(blob)
            with self.assertRaises(sp.CalledProcessError) as failure:
                self.run_weaver('progress')
            self.assertIn(reason, failure.exception.stderr.decode())
            self.start_viewer((32, 10), 'Tracks')
            self.arrow(RIGHT, '> Goals & Plan')
            self.arrow(RIGHT, '> Goal')
            self.arrow(RIGHT, reason)
            self.close()

    def test_structured_scroll_and_removed_fields(self):
        path = self.structured_file()
        self.plan['constraints'] = [f'Limit {n}' for n in range(16)]
        self.publish_edit()
        self.baseline(path.read_bytes())
        for size in [(32, 10), (49, 13)]:
            self.start_viewer(size, 'Tracks')
            self.arrow(RIGHT, '> Goals & Plan')
            self.arrow(RIGHT, '> Goal')
            self.arrow(DOWN, '> Constraints')
            self.arrow(RIGHT, 'Limit 0')
            self.keys(DOWN * 16)
            self.expect('Limit 15')
            self.keys(UP * 16)
            self.expect('Limit 0')
            self.arrow(LEFT, '> Constraints')
            self.close()
        self.plan_file()
        self.viewer((32, 10), 'Tracks', '--progress', path)
        self.keys('mc')
        self.expect('Local differences', '− Goal: Understand the work.', '− Constraints (16)', '− Limit 0')
        self.close()
