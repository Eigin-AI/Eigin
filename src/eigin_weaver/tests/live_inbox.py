"""Exercise Inbox with real CLI snapshots and a synthetic Herdr metadata boundary."""

import json
import os


class InboxCases:
    def test_inbox_round_trip(self):
        self.record('timer')
        self.record('choice', event='Daniel decision: Ship now?')
        self.record('scope', '--hold', 'Needs input: Choose scope')
        self.record('paused', '--hold', 'Maintenance', event='Daniel decision: Hidden?')
        self.record('uncertain', '--unknown-delivery', event='Daniel decision: Retry?')
        self.record('notice', event='Daniel decision: Answered?')
        self.command(self.binary, 'check', '--event', 'notice:1:Daniel decision: Answered?')
        state = next(self.home.rglob('state.json'))
        original = state.read_bytes()
        for width, height in ((32, 10), (49, 13)):
            self.task_screen((width, height), 'i Inbox (2)', 'f Finished')
            self.task_key(b'\x1b[Bi', '> Ship now?', 'Choose scope', 'Esc Tasks')
            self.task_key(b'\x1b[B\r', 'Track: weaver', 'From: Orchestrator', 'No verified Herdr pane')
            self.task_key(b'\x1b', '> Choose scope')
            self.task_key(b'\x1b', 'f Finished', '> 2 choice NEEDS INPUT')
            self.finish()
            self.assertEqual(original, state.read_bytes())

    def test_inbox_manual_directions_expire(self):
        self.record('choice', event='Daniel decision: Ship now?')
        session = dict(agent='pi', kind='path', value='/synthetic/private/run.jsonl')
        agent = dict(agent='pi', pane_id='w1:p2', terminal_id='term', agent_session=session,
                     agent_status='idle')
        result = self.home / 'result'
        result.write_text(json.dumps(agent))
        self.fake_herdr('#!/bin/sh\n[ "$*" = "agent get w1:p2" ] || exit 1\ncat "$HOME/result"\n')
        self.env.update(HERDR_ENV='1', PATH=f'{self.home}:/usr/bin:/bin')
        bindings = self.home / 'pins.json'
        ops = dict(pane='w1:p2', terminal='term', session_kind='path', session=session['value'])
        bindings.write_text(json.dumps(dict(repository=str(self.repo / '.git'), track='weaver',
                                            tasks=[], ops=ops)))
        self.start(32, 10, '--bindings', str(bindings))
        self.expect('Idle')
        os.write(self.master, b'i\r')
        frame = self.expect('Answer in Orchestrator chat', 'Herdr pane: w1:p2')
        self.assertNotIn(b'private', frame)
        session['value'] = '/synthetic/replaced/run.jsonl'
        result.write_text(json.dumps(agent))
        self.expect('unavailable')
        frame = self.repaint('No verified Herdr pane')
        self.assertNotIn(b'w1:p2', frame)
        self.command(self.binary, 'check', '--event', 'choice:1:Daniel decision: Ship now?')
        self.expect('Inbox (0)')
        self.repaint('No questions waiting')
        os.write(self.master, b'\x1b')
        self.expect('i Inbox (0)', 'Review')
        self.finish()
