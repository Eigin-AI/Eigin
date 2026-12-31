"""Read authored outcomes independently of private execution and discussion state."""
import subprocess as sp


PHONES = [(32, 10), (49, 13)]


class OutcomeCases:
    def outcome_file(self):
        path = self.plan_file()
        self.link = self.plan['milestones'][1]['tasks'][0]
        self.link['reviewed_outcome'] = dict(summary='Both phones passed', evidence_ref='report:42')
        self.publish_edit()
        return path

    def open_outcome(self, size, initial='Tracks', *options):
        self.viewer(size, initial, *options)
        self.keys('m\r\r')
        self.expect_title('Task evidence')
        self.assert_size(size)

    def back_to_checkpoint(self):
        for title in ['Linked tasks', 'Milestones']:
            self.keys('\x1b')
            self.expect_title(title)
        self.keys('c')
        self.expect_title('Plan checkpoint')

    def test_outcome_committed_without_local_task(self):
        path = self.outcome_file()
        self.baseline(path.read_bytes())
        path.unlink()
        original = self.snapshot_files()
        for size in PHONES:
            self.open_outcome(size)
            self.expect('Committed outcome', 'Review note: Both phones passed', 'Evidence ref: report:42',
                        'Local execution', 'No local status')
            self.back_to_checkpoint()
            frame = self.expect('Committed at HEAD', 'Inspect the change', 'Committed outcome',
                                'Both phones passed', 'report:42')
            self.assertNotIn('Local execution', frame)
            self.close()
        self.assertEqual(original, self.snapshot_files())

    def test_outcome_conflicting_local_status(self):
        path = self.outcome_file()
        self.baseline(path.read_bytes())
        self.run_weaver('record', '--track', 'weaver', '--id', 'inspect', '--owner', 'Ops',
                        '--next', 'Private follow-up', '--event', 'Private event',
                        '--deadline', '2099-01-02T03:04:05Z')
        original = self.snapshot_files()
        for size in PHONES:
            self.open_outcome(size, 'Weaver / Tasks', '--progress', path)
            self.expect('Committed outcome', 'Both phones passed', 'Local execution', 'Status: Waiting')
            self.back_to_checkpoint()
            frame = self.expect('Matches HEAD', 'Committed outcome', 'report:42').replace(' ', '')
            for private in ['Waiting', 'Private', 'Status:', 'Complete']:
                self.assertNotIn(private, frame)
            self.close()
        self.assertEqual(original, self.snapshot_files())

    def test_outcome_proposal_and_changed_reference(self):
        path = self.outcome_file()
        self.baseline(path.read_bytes())
        for size in PHONES:
            self.link['reviewed_outcome'] = dict(summary='Recheck the layout', evidence_ref='report:43')
            self.publish_edit()
            self.open_outcome(size, 'Tracks', '--progress', path)
            self.expect('Proposed outcome', 'Recheck the layout', 'report:43', 'No local status')
            self.back_to_checkpoint()
            self.expect('Local differences', 'Committed outcome', 'Both phones passed', 'report:42')
            self.keys('\x1b[B' * 8)
            self.expect('Proposed outcome', 'Recheck the layout', 'report:43')
            self.close()
            self.link['reviewed_outcome']['summary'] = 'Both phones passed'
            self.publish_edit()
            self.open_outcome(size, 'Tracks', '--progress', path)
            self.expect('Proposed outcome', 'Both phones passed', 'report:43')
            self.back_to_checkpoint()
            self.expect('Local differences', 'report:42')
            self.keys('\x1b[B' * 8)
            self.expect('Proposed outcome', 'report:43')
            self.close()

    def test_outcome_first_checkpoint_and_legacy(self):
        path = self.outcome_file()
        for size in PHONES:
            preview = self.first_preview(size, 'Tracks', path)
            self.assertIn('Proposedoutcome', preview)
            self.assertIn('Bothphonespassed', preview)
            self.assertIn('Evidenceref:report:42', preview)
            self.assertNotIn('Committedoutcome', preview)
            self.close()
        tasks = self.projection()['milestones'][1]['tasks']
        self.assertEqual(tasks[0]['reviewed_outcome'], self.link['reviewed_outcome'])
        self.assertNotIn('reviewed_outcome', tasks[1])
        self.assertIsNone(tasks[0]['local'])

    def test_outcome_rejects_incomplete_unsafe_or_forged_records(self):
        self.outcome_file()
        original = self.link['reviewed_outcome']
        for invalid in [None, {}, dict(summary='Missing reference'), dict(evidence_ref='ref'),
                        dict(original, summary=' '), dict(original, evidence_ref='\x1b[2J'),
                        dict(original, summary='x' * 257), dict(original, evidence_ref='x' * 257),
                        dict(original, committed=True), dict(original, complete=True)]:
            self.link['reviewed_outcome'] = invalid
            self.publish_edit()
            with self.assertRaises(sp.CalledProcessError):
                self.projection()

    def test_outcome_refresh_preserves_matches_and_reports_removal(self):
        path = self.outcome_file()
        self.baseline(path.read_bytes())
        self.plan['proposed_strategy'] = 'Unrelated wording change'
        self.publish_edit()
        self.open_outcome((32, 10), 'Tracks', '--progress', path)
        self.expect('Committed outcome', 'report:42')
        self.back_to_checkpoint()
        self.expect('Local differences', 'Committed outcome', 'report:42')
        self.keys('\x1b')
        self.expect_title('Milestones')
        del self.link['reviewed_outcome']
        self.publish_edit()
        self.keys('r')
        self.expect('Refreshed')
        self.keys('c')
        self.expect_title('Plan checkpoint')
        self.keys('\x1b[B' * 3)
        self.expect('Committed outcome', 'report:42', 'Proposed removal')
        self.keys('\x1b')
        self.expect_title('Milestones')
        self.keys('\r\r')
        self.expect_title('Task evidence')
        frame = self.expect('Local commit reference')
        self.assertNotIn('outcome', frame)
        self.close()

    def test_outcome_unreadable_checkpoint_cannot_attest(self):
        path = self.outcome_file()
        self.baseline(b'{}')
        self.open_outcome((32, 10), 'Tracks', '--progress', path)
        self.expect('Proposed outcome', 'report:42')
        self.back_to_checkpoint()
        frame = self.expect('Checkpoint unreadable')
        self.assertNotIn('report:42', frame)
        self.close()
        self.link['committed_outcome'] = True
        self.publish_edit()
        with self.assertRaises(sp.CalledProcessError):
            self.projection()
