"""Use an independent progress file, actual saved duties and the viewer confirmation path."""
import json
import subprocess as sp
import time


class ProgressCases:
    def plan_file(self):
        self.plan = dict(track='weaver', proposed_strategy='Keep context in reach.', focus='now',
                         milestones=[dict(id='other', title='Another idea', remaining=[], tasks=[]),
                                     dict(id='now', title='See progress', remaining=['Check the result'],
                                          tasks=[dict(id='inspect', title='Inspect the change',
                                                      evidence=['Local commit reference']),
                                                 dict(id='review', title='Review the plan', evidence=[])])])
        self.file = self.home / 'progress.json'
        self.file.write_text(json.dumps(self.plan))
        return self.file

    def run_weaver(self, *args):
        return sp.check_output([self.binary, *args], cwd=self.repo, env=self.env, timeout=4, stderr=sp.PIPE)

    def projection(self):
        return json.loads(self.run_weaver('progress', '--file', self.file))

    def check_link_labels(self, size):
        frame = self.redraw('Remaining work (1)')
        self.assert_size(size)
        compact = frame.replace(' ', '')
        self.assertIn('>InspectthechangeStatus:Complete', compact)
        self.assertIn('ReviewtheplanStatus:Unknown', compact)
        self.assertNotIn('inspect', frame)
        self.assertNotIn('review', frame)

    def test_progress_saved_evidence_and_remaining(self):
        path = self.plan_file()
        self.run_weaver('record', '--track', 'weaver', '--id', 'inspect', '--owner', 'Ops',
                        '--next', 'Read notes', '--event', 'report', '--deadline', '2020-01-02T03:04:05Z')
        self.assertEqual(self.projection()['milestones'][1]['tasks'][0]['local']['next'], 'Read notes')
        self.run_weaver('check')
        self.run_weaver('disposition', '--id', 'inspect', '--revision', '1',
                        '--evidence', 'Phone verified', 'complete')
        tasks = self.projection()['milestones'][1]['tasks']
        self.assertEqual([task['id'] for task in tasks], ['inspect', 'review'])
        self.assertEqual(tasks[0]['local']['status'], 'Complete')
        self.assertEqual(tasks[0]['local']['evidence'], 'Phone verified')
        self.assertIsNone(tasks[1]['local'])

        before = self.run_weaver('status')
        for size in [(32, 10), (49, 13)]:
            self.viewer(size, 'Weaver / Tasks', '--progress', path)
            self.keys('m')
            self.redraw('Current: See progress')
            self.keys('\r')
            self.check_link_labels(size)
            self.keys('\r')
            frame = self.redraw('Saved evidence: Phone verified')
            self.assertIn('Notes', frame)
            self.assertNotIn('Evidencefromfile', frame.replace(' ', ''))
            self.keys('\x1b[B' * 3)
            self.redraw('Local commit reference')
            self.keys('\x1b')
            self.expect_title('Linked tasks')
            self.keys('\x1b[B\r')
            frame = self.redraw('No saved evidence')
            self.assertIn('Nonotes', frame.replace(' ', ''))
            self.keys('\x1b')
            self.expect_title('Linked tasks')
            self.keys('\x1b[B\r')
            self.redraw('Check the result')
            self.keys('\x1b')
            self.expect_title('Linked tasks')
            self.keys('\x1b')
            self.redraw('> Current: See progress')
            self.keys('p')
            self.redraw('Published goal')
            self.close()
        self.assertEqual(before, self.run_weaver('status'))
        self.assertEqual(self.cli('read')['history'], [])

    def test_progress_open_link_refreshes_only_saved_duty(self):
        path = self.plan_file()
        self.viewer((32, 10), 'Tracks', '--progress', path)
        self.keys('m\r\r')
        self.redraw('Status: Unknown')
        self.plan['milestones'][1]['tasks'].reverse()
        path.write_text(json.dumps(self.plan))
        self.run_weaver('record', '--track', 'weaver', '--id', 'inspect', '--owner', 'Ops',
                        '--next', 'Read notes', '--event', 'report', '--deadline', '2020-01-02T03:04:05Z')
        self.expect('Next: Read notes')
        self.run_weaver('check')
        self.run_weaver('disposition', '--id', 'inspect', '--revision', '1',
                        '--evidence', 'Observed result', 'complete')
        self.expect('Status: Complete')
        self.redraw('Saved evidence: Observed result')
        self.close()
        self.assertEqual(self.projection()['milestones'][1]['tasks'][0]['id'], 'review')

    def test_progress_preview_preserves_accepted_history(self):
        self.viewer((32, 10), 'Tracks', '--progress', self.plan_file())
        for version in range(1, 6):
            request = self.send('Compare direction')
            self.ack(request)
            self.propose(request, f'Baseline {version}')
            self.expect(f'Baseline {version}')
            self.keys('a')
            self.expect('Confirm wording')
            self.keys('y')
            self.wait_status('accepted')
        before = self.cli('read')
        self.redraw('Agreed locally v5')
        self.keys('s')
        self.redraw('Keep context in reach.')
        self.keys('ay')
        self.redraw('Preview only')
        self.keys('\x1b')
        self.redraw('Agreed locally v5')
        self.assertEqual(before, self.cli('read'))
        request = self.send('Review the strategy')
        self.ack(request)
        self.propose(request, self.plan['proposed_strategy'])
        self.expect('not agreed')
        self.keys('a')
        self.expect('Confirm wording')
        self.assertEqual(self.cli('read')['current']['status'], 'proposed')
        self.keys('y')
        self.wait_status('accepted')
        self.assertEqual(self.cli('read')['history'], before['history'] + [before['current']])
        self.close()

    def test_progress_rejects_ambiguous_or_forged_input(self):
        for change in ['duplicate', 'task', 'focus', 'scope', 'control', 'status', 'local']:
            self.plan_file()
            tasks = self.plan['milestones'][1]['tasks']
            if change == 'duplicate':
                self.plan['milestones'][0]['id'] = 'now'
            elif change == 'task':
                tasks.append(tasks[0])
            elif change == 'focus':
                self.plan['focus'] = 'missing'
            elif change == 'scope':
                self.plan['track'] = 'other'
            elif change == 'control':
                tasks[0]['evidence'] = ['unsafe\x1b[2J']
            else:
                tasks[0][change] = 'Complete'
            self.file.write_text(json.dumps(self.plan))
            result = sp.run([self.binary, 'progress', '--file', self.file], cwd=self.repo,
                            env=self.env, capture_output=True, timeout=4)
            self.assertNotEqual(result.returncode, 0, change)
            self.assertFalse(result.stdout)

    def test_progress_limits_and_file_identity(self):
        path = self.plan_file()
        link = self.home / 'link'
        link.symlink_to(path)
        for file in [link, self.home]:
            with self.assertRaises(sp.CalledProcessError):
                self.run_weaver('progress', '--file', file)
        path.write_text(' ' * 65537 + '{}')
        with self.assertRaises(sp.CalledProcessError):
            self.projection()

    def refresh_frame(self, size, message):
        self.keys('r')
        frame = self.redraw(message)
        self.assert_size(size)
        return frame.replace(' ', '')

    def publish_edit(self):
        new = self.file.with_suffix('.new')
        new.write_text(json.dumps(self.plan))
        new.replace(self.file)

    def test_progress_refresh_keeps_ids_and_draft(self):
        for size in [(32, 10), (49, 13)]:
            path = self.plan_file()
            self.viewer(size, 'Tracks', '--progress', path)
            self.keys('rKeep draft')
            self.expect('Keep draft')
            self.keys('\x1b')
            self.expect_title('Goals & Plan')
            self.expect('Milestones')
            self.keys('m')
            self.redraw('r Refresh')
            self.keys('\r\x1b[B')
            self.redraw('> Review the plan')
            self.keys('\x1b')
            self.expect_title('Milestones')
            self.plan['milestones'].reverse()
            current = self.plan['milestones'][0]
            current['title'] = 'New wording'
            current['tasks'].reverse()
            current['tasks'][0]['title'] = 'New review title'
            self.plan.update(focus='other', proposed_strategy='Updated proposal')
            self.publish_edit()
            time.sleep(1.2)
            self.redraw('> Current: See progress')
            before = path.read_bytes()
            frame = self.refresh_frame(size, 'Refreshed')
            self.assertIn('>Newwording', frame)
            self.assertIn('Current:Anotheridea', frame)
            self.keys('\r')
            self.redraw('> New review title')
            self.keys('\x1b')
            self.expect_title('Milestones')
            self.keys('\x1b')
            self.expect_title('Goals & Plan')
            self.keys('s')
            self.redraw('Updated proposal')
            self.keys('\x1b')
            self.expect_title('Goals & Plan')
            self.keys('r')
            self.redraw('Keep draft')
            self.keys('\x1b')
            self.expect_title('Goals & Plan')
            self.close()
            self.assertEqual(before, path.read_bytes())
            self.assertIsNone(self.cli('read')['current'])

    def test_progress_refresh_removed_and_invalid(self):
        for size in [(32, 10), (49, 13)]:
            path = self.plan_file()
            self.viewer(size, 'Tracks', '--progress', path)
            self.keys('m')
            self.redraw('r Refresh')
            path.write_text('{"track":')
            frame = self.refresh_frame(size, 'Invalid file')
            self.assertIn('>Current:Seeprogress', frame)
            self.assertEqual(path.read_text(), '{"track":')
            path.unlink()
            frame = self.refresh_frame(size, 'Cannot read file')
            self.assertIn('>Current:Seeprogress', frame)
            self.assertFalse(path.exists())
            self.plan['milestones'][1]['tasks'].pop(0)
            self.publish_edit()
            self.refresh_frame(size, 'Task removed')
            self.keys('\r')
            self.redraw('> Review the plan')
            self.keys('\x1b')
            self.expect_title('Milestones')
            self.plan['milestones'].pop()
            self.publish_edit()
            frame = self.refresh_frame(size, 'Invalid file')
            self.assertIn('>Current:Seeprogress', frame)
            self.plan['focus'] = 'other'
            self.publish_edit()
            frame = self.refresh_frame(size, 'Milestone removed')
            self.assertIn('>Current:Anotheridea', frame)
            self.assertEqual(self.projection()['focus'], 'other')
            self.close()

    def test_progress_refresh_keeps_remaining_work(self):
        path = self.plan_file()
        self.viewer((32, 10), 'Tracks', '--progress', path)
        self.keys('m\r\x1b[B\x1b[B')
        self.redraw('> Remaining work (1)')
        self.keys('\x1b')
        self.expect_title('Milestones')
        item = self.plan['milestones'][1]
        item['tasks'].pop()
        item['remaining'] = ['Updated work']
        self.publish_edit()
        self.refresh_frame((32, 10), 'Refreshed')
        self.keys('\r')
        self.redraw('> Remaining work (1)')
        self.keys('\r')
        self.redraw('Updated work')
        self.close()
