"""Inspect per-cell terminal attributes across the structured lists."""
from live_emphasis import StyledFrames, StyleChecks
from live_track_arrows import UP, DOWN, LEFT, RIGHT


PHONES = [(32, 10), (49, 13)]
BOLD, DIM, SELECTED = {1}, {2}, {1, 4}


class MilestoneEmphasis(StyleChecks):
    def styled_milestones(self, size, path):
        self.start_viewer(size, 'Weaver / Tasks', '--progress', path, frame_type=StyledFrames)
        self.screen = self.frames
        self.assert_size(size)
        self.arrow(UP, '> Goals & Plan')
        self.arrow(RIGHT, '> Goal')
        self.arrow(DOWN * 3, '> Milestones')
        self.arrow(RIGHT, '> Current:', 'Another idea', 'f Feedback')

    def test_milestone_emphasis(self):
        path = self.structured_file()
        self.plan['milestones'][1]['title'] = 'Understand the progress of a long engineering project'
        self.plan['milestones'][1]['tasks'][0]['title'] = 'Inspect the implementation of the feedback controls'
        self.publish_edit()
        self.baseline(path.read_bytes())
        self.run_weaver('record', '--track', 'weaver', '--id', 'inspect', '--owner', 'Ops',
                        '--next', 'Read notes', '--event', 'report', '--deadline', '2099-01-02T03:04:05Z')
        self.run_weaver('record', '--track', 'weaver', '--id', 'review', '--owner', 'Ops',
                        '--next', 'Check changes', '--event', 'report', '--deadline', '2020-01-01T00:00:00Z')
        for size in PHONES:
            self.styled_milestones(size, path)
            self.assert_style('Matches HEAD', DIM)
            self.assert_style('Current:', BOLD)
            self.assert_style('Understand', SELECTED)
            self.assert_style('project', SELECTED)
            self.assert_style('Another idea', BOLD)
            self.arrow(UP, '> Another idea')
            self.assert_style('Another idea', SELECTED)
            self.assert_style('Current:', BOLD)
            self.assert_style('project', BOLD)
            self.arrow(DOWN, '> Current:')
            self.check_styled_links()
            self.close()

    def check_styled_links(self):
        self.arrow(RIGHT, '> Inspect', 'Status: Waiting', 'Status: Overdue')
        self.assert_style('Understand', DIM)
        self.assert_style('Inspect', SELECTED)
        self.assert_style('controls', SELECTED)
        self.assert_style('Status: Waiting', DIM)
        self.assert_style('Review the plan', BOLD)
        self.assert_style('Status: Overdue', BOLD)
        self.arrow(DOWN, '> Review the plan')
        self.assert_style('controls', BOLD)
        self.assert_style('Review the plan', SELECTED)
        self.assert_style('Status: Overdue', BOLD)
        self.arrow(RIGHT, 'Task evidence')
        self.arrow(LEFT, '> Review the plan')
        self.arrow(DOWN, '> Remaining work (1)')
        self.assert_style('Remaining work', SELECTED)
        self.assert_style('(1)', DIM)
        self.arrow(RIGHT, 'Check the result')
        self.arrow(LEFT, '> Remaining work (1)')
        self.arrow(LEFT, '> Current:')
        self.assert_style('Understand', SELECTED)

    def test_milestone_emphasis_warnings_and_scroll(self):
        path = self.structured_file()
        tasks = self.plan['milestones'][1]['tasks']
        tasks[0]['title'] += ' through many wrapped lines' * 24
        tasks.extend(dict(id=f'job-{n}', title=f'Check step {n}', evidence=[]) for n in range(10))
        self.publish_edit()
        self.baseline(b'bad checkpoint')
        self.run_weaver('record', '--track', 'weaver', '--id', 'inspect', '--owner', 'Ops',
                        '--next', 'Wait', '--event', 'report', '--deadline', '2099-01-02T03:04:05Z',
                        '--hold', 'Maintenance')
        for size in PHONES:
            self.publish_edit()
            self.styled_milestones(size, path)
            self.assert_style('Checkpoint unreadable', BOLD)
            path.write_text('broken')
            self.arrow('r', 'Invalid file')
            self.assert_style('Invalid file', BOLD)
            self.arrow(RIGHT, '> Inspect the change')
            self.assert_style('Status: Held', BOLD)
            self.assert_style('Inspect the change', SELECTED)
            self.arrow(DOWN * 11, '> Check step 9')
            self.assert_style('Check step 9', SELECTED)
            self.arrow(UP * 11, '> Inspect the change')
            self.assert_style('Inspect the change', SELECTED)
            self.assert_style('Status: Held', BOLD)
            self.close()
