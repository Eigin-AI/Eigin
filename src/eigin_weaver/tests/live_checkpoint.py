"""Exercise the actual Git reader against detached, disposable object fixtures."""
import hashlib
import json
import shutil
import tempfile
import zlib
from pathlib import Path


def fixture_object(git, kind, value):
    data = f'{kind} {len(value)}\0'.encode() + value
    digest = hashlib.sha1(data).hexdigest()
    target = git / 'objects' / digest[:2] / digest[2:]
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_bytes(zlib.compress(data))
    return digest


def detached_fixture(root, content, mode):
    # Synthetic read-only input: no Git commit command, index, history or branch.
    git = root / '.git'
    (git / 'refs').mkdir(parents=True)
    tree = b''
    if content is not None:
        blob = fixture_object(git, 'blob', content)
        tree = mode + b' progress.json\0' + bytes.fromhex(blob)
        for folder in [b'weaver', b'tracks', b'.weaver']:
            child = fixture_object(git, 'tree', tree)
            tree = b'40000 ' + folder + b'\0' + bytes.fromhex(child)
    root_id = fixture_object(git, 'tree', tree)
    who = 'Fixture <test@example.invalid> 1000000000 +0000'
    head = fixture_object(git, 'commit', f'tree {root_id}\nauthor {who}\ncommitter {who}\n\nfixture\n'.encode())
    (git / 'HEAD').write_text(head + '\n')
    return head


class CheckpointCases:
    def baseline(self, content, mode=b'100644'):
        root = Path(tempfile.mkdtemp(dir=self.home))
        shutil.copytree(self.repo / '.weaver', root / '.weaver')
        self.repo = root
        self.ops_env['GIT_DIR'] = str(root / '.git')
        return detached_fixture(root, content, mode)

    def checkpoint_frame(self, size, label):
        frame = self.redraw(label)
        self.assert_size(size)
        return frame.replace(' ', '')

    def test_checkpoint_absent_and_unreadable(self):
        path = self.plan_file()
        for content, mode, label in [
                (None, b'100644', 'No structured checkpoint'),
                (b'{"track":"weaver"}', b'100644', 'Checkpoint unreadable'),
                (path.read_bytes(), b'120000', 'Checkpoint unreadable'),
                (b' ' * 65537, b'100644', 'Checkpoint unreadable')]:
            self.baseline(content, mode)
            self.viewer((32, 10), 'Tracks', '--progress', path)
            self.keys('m')
            self.redraw('c ' + label)
            self.keys('c')
            self.expect_title('Plan checkpoint')
            frame = self.redraw(label)
            self.assertNotIn('Localdifferences', frame.replace(' ', ''))
            self.assertEqual('Firstcheckpointpreview' in frame.replace(' ', ''),
                             label == 'No structured checkpoint')
            self.close()
            self.open(32, 10)
            self.keys('m')
            self.redraw(label)
            self.close()

    def test_checkpoint_fresh_checkout(self):
        path = self.plan_file()
        head = self.baseline(path.read_bytes())
        path.unlink()
        for size in [(32, 10), (49, 13)]:
            self.viewer(size, 'Tracks')
            self.keys('m')
            frame = self.checkpoint_frame(size, 'c Committed at HEAD')
            self.assertIn('Current:Seeprogress', frame)
            self.keys('c')
            self.redraw(head[:12])
            self.keys('\x1b')
            self.expect_title('Milestones')
            self.keys('\r')
            self.redraw('Inspect the change')
            self.close()
        self.assertFalse(path.exists())
        self.assertFalse((self.repo / '.weaver/tracks/weaver/progress.json').exists())
        self.assertIsNone(self.cli('read')['current'])

    def test_checkpoint_multiple_edits_and_draft(self):
        path = self.plan_file()
        self.baseline(path.read_bytes())
        for size in [(32, 10), (49, 13)]:
            self.plan_file()
            self.viewer(size, 'Tracks', '--progress', path)
            self.keys('rRetained draft')
            self.expect('Retained draft')
            self.keys('\x1b')
            self.expect_title('Goals & Plan')
            self.expect('Milestones')
            self.keys('m')
            self.redraw('Matches HEAD')
            self.plan['proposed_strategy'] = 'Test the flow'
            self.publish_edit()
            self.refresh_frame(size, 'Local differences')
            item = self.plan['milestones'][1]
            item['remaining'] = ['Get feedback']
            item['tasks'][0]['evidence'] = ['Reviewed note']
            self.publish_edit()
            self.refresh_frame(size, 'Refreshed')
            self.keys('c')
            self.expect_title('Plan checkpoint')
            frame = self.checkpoint_frame(size, 'Local differences')
            self.assertIn('−Keepcontextinreach.', frame)
            self.assertIn('+Testtheflow', frame)
            self.keys('\x1b[B' * 16)
            frame = self.redraw('Reviewed note').replace(' ', '')
            self.assertIn('+Getfeedback', frame)
            self.assertIn('−Localcommitreference', frame)
            self.keys('\x1b')
            self.expect_title('Milestones · Proposed')
            self.keys('\x1b')
            self.expect_title('Goals & Plan')
            self.keys('r')
            self.redraw('Retained draft')
            self.keys('\x1b')
            self.expect_title('Goals & Plan')
            self.close()
            self.assertIsNone(self.cli('read')['current'])

    def test_checkpoint_only_authored_fields(self):
        path = self.plan_file()
        self.plan['milestones'][1]['tasks'][0]['id'] = 'self-host-585'
        self.publish_edit()
        self.baseline(path.read_bytes())
        path.write_text(json.dumps(self.plan, sort_keys=True, indent=3))
        (self.repo / '.weaver/tracks/weaver/progress.json').write_text('uncommitted decoy')
        key = self.save_private_receipt(path)
        original = self.snapshot_files()
        self.viewer((49, 13), 'Weaver / Tasks', '--progress', path)
        self.keys('m')
        self.redraw('Matches HEAD')
        self.keys('rc')
        self.expect_title('Plan checkpoint')
        frame = self.redraw('Matches HEAD').replace(' ', '')
        for value in ['Waiting', 'Privatenext', 'Ready?', 'decoy', 'Localdifferences', 'Privateanswer', key, 'acknowledged']:
            self.assertNotIn(value, frame)
        self.close()

        self.assertEqual(original, self.snapshot_files())

    def snapshot_files(self):
        return {p: (p.stat().st_mtime_ns, p.read_bytes()) for p in self.home.rglob('*') if p.is_file()}

    def test_checkpoint_unborn_and_changed_order(self):
        path = self.plan_file()
        self.viewer((32, 10), 'Tracks', '--progress', path)
        self.keys('m')
        self.redraw('No structured checkpoint')
        self.close()
        self.baseline(path.read_bytes())
        self.plan['milestones'].reverse()
        self.plan['milestones'][0]['tasks'].reverse()
        self.publish_edit()
        self.viewer((49, 13), 'Tracks', '--progress', path)
        self.keys('mc')
        frame = self.redraw('Milestone order').replace(' ', '')
        self.assertIn('Taskorder:Reviewtheplan', frame)
        self.close()

    def test_checkpoint_structural_edits(self):
        path = self.plan_file()
        self.baseline(path.read_bytes())
        item = self.plan['milestones'].pop()
        self.plan['focus'] = 'other'
        self.plan['milestones'].append(dict(item, id='replacement', title='New plan'))
        self.publish_edit()
        self.viewer((49, 13), 'Tracks', '--progress', path)
        self.keys('mc')
        frame = self.redraw('Removed milestone: See progress').replace(' ', '')
        self.assertIn('Focus:Seeprogress', frame)
        self.assertIn('Unlinkedtask:Inspectthechange', frame)
        self.keys('\x1b[B' * 16)
        frame = self.expect('Added milestone: New plan', 'Linked task: Review the plan').replace(' ', '')
        self.assertIn('Linkedtask:Reviewtheplan', frame)
        self.close()

    def first_preview(self, size, initial, path):
        self.viewer(size, initial, '--progress', path)
        self.keys('m')
        self.expect_title('Milestones')
        self.keys('c')
        self.expect_title('Plan checkpoint')
        self.assert_size(size)
        self.expect('No structured checkpoint', 'First checkpoint preview')
        rows = self.frames.current[1:-1]
        for _ in range(128):
            if 'Replies and receipts stay private.' in ' '.join(s.strip() for s in rows):
                return ''.join(rows).replace(' ', '')
            self.keys('\x1b[B')
            self.redraw('Plan checkpoint')
            screen = self.frames.current[1:-1]
            self.assertNotEqual(rows[-len(screen):], screen)
            self.assertEqual(rows[1-len(screen):], screen[:-1])
            rows.append(screen[-1])
        self.fail('Missing end of preview')

    def test_checkpoint_first_authored_plan(self):
        path = self.plan_file()
        self.baseline(None)
        before = self.snapshot_files()
        for size in [(32, 10), (49, 13)]:
            text = self.first_preview(size, 'Tracks', path)
            for value in ['Proposal only', 'Focus: See progress', 'Proposed strategy',
                          'Keep context in reach.', 'Milestone: Another idea', 'Milestone: See progress',
                          'Task: Inspect the change', 'Note: Local commit reference', 'Task: Review the plan',
                          'Remaining: Check the result', 'Accepted direction', 'Local task results']:
                self.assertIn(value.replace(' ', ''), text)
            self.assertNotIn('Status:', text)
            self.keys('\x1b[A' * 50)
            self.expect('First checkpoint preview')
            self.keys('\x1b')
            self.expect_title('Milestones')
            self.close()
        self.assertEqual(before, self.snapshot_files())
        self.assertIsNone(self.cli('read')['current'])

    def test_checkpoint_unreadable_head_is_not_first(self):
        path = self.plan_file()
        oid = self.baseline(None)
        (self.repo / '.git/objects' / oid[:2] / oid[2:]).unlink()
        for size in [(32, 10), (49, 13)]:
            self.viewer(size, 'Tracks', '--progress', path)
            self.keys('mc')
            self.expect_title('Plan checkpoint')
            text = self.checkpoint_frame(size, 'Checkpoint unreadable')
            self.assertNotIn('Firstcheckpoint', text)
            self.assertNotIn('Nostructuredcheckpoint', text)
            self.assertNotIn('Keepcontextinreach', text)
            self.close()

    def save_private_receipt(self, path):
        self.run_weaver('record', '--track', 'weaver', '--id', 'self-host-585', '--owner', 'Ops',
                        '--next', 'Private next action', '--event', 'Daniel decision: Ready?',
                        '--deadline', '2099-01-02T03:04:05Z')
        self.viewer((49, 13), 'Weaver / Tasks', '--progress', path)
        self.keys('\x1b')
        self.expect('Inbox')
        self.keys('i\r')
        self.expect('r Reply')
        self.keys('rPrivate answer\r')
        self.expect('Saved locally')
        self.close()
        key = json.loads(self.run_weaver('reply', 'pending'))['replies'][0]['id']
        self.run_weaver('reply', 'ack', '--id', key)
        return key

    def test_checkpoint_first_omits_private_state(self):
        path = self.plan_file()
        self.plan['milestones'][1]['tasks'][1]['id'] = 'self-host-585'
        self.publish_edit()
        expected = self.first_preview((32, 10), 'Tracks', path)
        self.close()

        self.open()
        request = self.send('Private feedback')
        self.ack(request)
        self.propose(request, 'Private direction')
        self.expect('not agreed')
        self.keys('a')
        self.expect('Confirm wording')
        self.keys('y')
        self.wait_status('accepted')
        self.close()
        self.run_weaver('record', '--track', 'weaver', '--id', 'inspect', '--owner', 'Ops',
                        '--next', 'Local follow-up', '--event', 'ready', '--deadline', '2020-01-02T03:04:05Z')
        self.run_weaver('check')
        self.run_weaver('disposition', '--id', 'inspect', '--revision', '1',
                        '--evidence', 'Private result', 'complete')
        key = self.save_private_receipt(path)
        tasks = self.projection()['milestones'][1]['tasks']
        self.assertEqual(tasks[0]['local']['evidence'], 'Private result')
        self.assertEqual(tasks[1]['local']['status'], 'Waiting')
        self.assertTrue(json.loads(self.run_weaver('reply', 'read', '--id', key))['replies'][0]['received'])
        original = self.snapshot_files()
        for size in [(32, 10), (49, 13)]:
            text = self.first_preview(size, 'Weaver / Tasks', path)
            self.assertEqual(text, expected)
            for value in [key, 'Private', 'Waiting', 'Complete', 'Status:', 'Ready?', 'self-host-585']:
                self.assertNotIn(value, text)
            self.close()
        self.assertEqual(self.snapshot_files(), original)
