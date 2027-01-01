"""Synthetic local snapshots only. No installed watcher or historical checkout."""
import os
import hashlib
from datetime import datetime
import json
import time
import subprocess as sp

import start_terminal as terminal


def compact(value):
    return json.dumps(value, separators=(',', ':'))


def digest(text):
    return hashlib.sha256(text.encode()).hexdigest()


def save(path, value):
    path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    path.write_text(compact(value))
    path.chmod(0o600)
    return digest(compact(value))


def history(f, after=12):
    root = str(f.repo)
    common = str(f.repo / '.git')
    store = f.repo / '.pi/mr/live-OfAjf2'
    store.mkdir(mode=0o700, parents=True, exist_ok=True)
    inbox = store / 'inbox-603'
    hb = store / 'heartbeat-604'
    identity = [f.ops['terminal'], f.ops['session'], root]
    pin = digest(compact(['ops', 'id', identity]))
    worker_id = [f.worker['terminal'], f.worker['session'], str(f.link)]
    save(store / 'pins', {'ops': identity, 'dev': worker_id})
    worker = dict(job='demo', pane='dev', kind='id', pin=digest(compact(['dev', 'id', worker_id])))
    anchor = dict(Revision='12', identity=identity, pane='ops', artifact='fixture')
    assignment = save(store / 'follow-assignment.json', anchor)
    save(store / 'follow-state.json', dict(anchor=anchor, floor=13, sent=0, uncertain=False))
    save(store / 'draft-state.json', dict(sent=0, failed=False, uncertain=False, unseen=False))
    approval = save(inbox / 'approved.json', dict(root=root, binary='/missing', after=after,
                    kind='id', pin=pin, sender='/missing', sender_sha256='0'*64,
                    installed_sha256='1'*64, approved_at=1))
    env = dict(HOME=f.env['HOME'], PATH='/usr/bin:/bin', GIT_TERMINAL_PROMPT='0', GIT_OPTIONAL_LOCKS='0')
    settings = dict(binary='/missing', sha256='3cfe1aa4b68d339da6f03322036abc63cabedeae824125cead612fd4db32f44a',
                    after=after, kind='id')
    scope = digest(compact([root, common, env, 'ops', identity, settings]))
    witness = save(inbox / 'enrolled.json', dict(approval=approval, anchor=assignment, scope=scope))
    save(inbox / 'inbox-603.json', dict(scope=scope, sent=0, seen={}))
    save(store / 'goals-wake.json', dict(pin=digest(json.dumps(identity)), sent=0, requests={}))
    approved = dict(binary='/missing', sha256='2'*64, inbox=witness)
    save(hb / 'approved.json', approved)
    seal = digest(compact([approved, digest(common)]))
    save(hb / 'enrolled.json', dict(seal=seal))
    roster = save(hb / 'assignment.json', dict(generation=1, track='weaver', mode='active', worker=worker))
    save(hb / 'delivery.json', dict(generation=1, roster=roster, seal=seal, phase='armed', sent=0))
    return store


class PendingTests:
    def question(self):
        self.cli('record', '--track', self.track, '--id', 'self-host-585', '--owner', 'Ops',
                 '--next', 'Review', '--event', 'Daniel decision: private-question',
                 '--deadline', '2099-01-02T03:04:05Z', '--attempts', '1')

    def reply(self):
        self.prepare_question()
        return self.save_answer()

    def prepare_question(self):
        path = self.directory / 'state.json'
        state = json.loads(path.read_text())
        duty = state['duties'][-1]
        duty['progress'].update(revision=13, last=dict(revision=12, reason='fixture'))
        save(path, state)

    def save_answer(self):
        q = dict(track=self.track, task='self-host-585', revision=13, owner='Ops',
                 question='Daniel decision: private-question')
        answer = 'private-answer'
        key = digest(compact(['task-reply-v1', list(bytes(self.repo / '.git')), q, answer]))
        directory = self.directory.with_name(self.directory.name + '-inbox-replies-v1')
        save(directory / 'state.json', dict(version=1, replies=[dict(id=key, target=q, answer=answer)]))
        return key

    def queue(self):
        source = dict(goal='Focus', success='Clarity', next='Review', why='Risk',
                      then='Revise', later='Verify', learned='Feedback')
        current = dict(request='w1', version=1, status='queued', feedback='private-feedback',
                       base_version=0, base=dict(goal='Focus', next='Review'), proposal=None, source=source)
        directory = self.directory.with_name(self.directory.name + '-discussion-weaver')
        save(directory / 'state.json', dict(schema=1, origin=str(self.repo), thread=dict(current=current, history=[])))

    def coverage_report(self, store, age=0, scope=None):
        now = time.time() - age
        save(store / 'heartbeat-604/activity.json',
             dict(at=now, scope=scope or digest(str(self.repo / '.git')), status='idle', seconds=1))
        save(store / 'follow-health.json',
             dict(at=now, inboxAt=now, duty='self-host-585', revision='13',
                  deadline=int(datetime.fromisoformat('2099-01-02T03:04:05+00:00').timestamp()),
                  coverage='human', status='event not opted in', heartbeat='idle', inbox='observing'))

    def test_delivery_reports(self):
        self.question()
        key = self.reply()
        store = history(self)
        self.coverage_report(store, scope='private-wrong')
        owner = self.launch(self.repo, options=['--observe'])
        self.expect(owner, b'Delivery unavailable')
        self.coverage_report(store)
        output = self.expect(owner, b'holder unverified')
        self.assertIn(b'External coverage reported', output)
        self.assertNotIn(b'private-', output)
        self.assertNotIn(bytes(store), output)
        print('External coverage reported; holder unverified; wait')
        view = self.launch(self.link)
        self.expect(view, b'holder unverified')
        self.coverage_report(store, age=9)
        for process in [owner, view]:
            self.expect(process, b'Delivery stale')
        inbox = store / 'inbox-603/inbox-603.json'
        save(inbox, dict(json.loads(inbox.read_text()), seen={key: 'uncertain'}))
        for process in [owner, view]:
            self.expect(process, b'reconcile before handoff')
        self.assertFalse((store / 'follow.lock').exists())
        owner.terminate()
        self.exited(owner)
        self.exited(view)

    def test_delivery_phones(self):
        self.question()
        self.reply()
        store = history(self)
        for size in [(32, 10), (49, 13)]:
            self.coverage_report(store)
            owner = self.launch(self.repo, True, ['--observe'], size)
            primary = terminal.Frames(owner.fd, size)
            primary.wait(['holder unverified', 'wait', 'Owner'])
            view = self.launch(self.link, True, size=size)
            attached = terminal.Frames(view.fd, size)
            attached.wait(['holder unverified', 'wait', 'Attached'])
            self.coverage_report(store, age=31)
            for screen in [primary, attached]:
                screen.wait(['stale', 'refresh'])
                self.assertIn('read-only', screen.current[-1].lower())
                self.assertTrue(all(len(line) <= size[0] for line in screen.current))
            for process in [view, owner]:
                os.write(process.fd, b'q')
                self.exited(process)

    def test_pending_restart(self):
        self.question()
        self.agents('done')
        before = self.workspace_files()
        ref = (digest('demo') + '@1').encode()
        for _ in range(2):
            owner = self.launch(self.repo, options=['--observe'])
            output = self.expect(owner, b'enrollment missing')
            self.assertIn(ref + b' review worker result', output)
            view = self.launch(self.link)
            self.assertIn(ref, self.expect(view, b'review worker result'))
            owner.terminate()
            self.exited(owner)
            self.exited(view)
        self.assertEqual(before, self.workspace_files())
        self.assertIn(b'await human decision', self.cli('pending'))
        self.cli('check', '--event', 'demo:1:done')
        before = self.workspace_files()
        first = self.cli('pending')
        self.assertEqual(first, self.cli('pending'))
        self.assertIn(ref + b' review saved notice', first)
        self.assertIn(b'unknown budget', first)
        self.assertIn(b'await human decision', first)
        self.assertEqual(before, self.workspace_files())
        self.cli('disposition', '--id', 'demo', '--revision', '1', '--evidence', 'fixture', 'complete')
        self.assertNotIn(ref, self.cli('pending'))
        self.agents('idle')
        owner = self.launch(self.repo, options=['--observe'])
        self.assertNotIn(ref, self.expect(owner, b'await human decision'))
        owner.terminate()
        self.exited(owner)

    def test_pending_history(self):
        self.question()
        key = self.reply()
        self.queue()
        output = self.cli('pending')
        self.assertIn(b'enrollment missing', output)
        self.assertIn(key.encode(), output)
        self.assertIn(digest('w1').encode(), output)
        history(self, after=13)
        self.assertIn(b'before enrollment cutoff', self.cli('pending'))
        store = history(self)
        output = self.cli('pending')
        self.assertIn(b'First: Goals', output)
        self.assertNotIn(b'Defer:', output)
        self.assertIn(b'review saved answer', output)
        goals = store / 'goals-wake.json'
        ledger = json.loads(goals.read_text())
        save(goals, dict(ledger, requests={'w1': 'submitted'}))
        self.assertIn(b'First: Inbox', self.cli('pending'))
        inbox = store / 'inbox-603/inbox-603.json'
        data = json.loads(inbox.read_text())
        save(inbox, dict(data, sent=time.time(), seen={key: 'submitted'}))
        output = self.cli('pending')
        self.assertIn(b'cooldown', output)
        self.assertNotIn(b'review saved answer', output)
        save(inbox, dict(data, seen={key: 'uncertain'}))
        self.assertIn(b'reconcile uncertain delivery', self.cli('pending'))
        save(inbox, data)
        pins = store / 'pins'
        identity = json.loads(pins.read_text())
        save(pins, dict(identity, ambiguous=identity['ops']))
        self.assertIn(b'enrollment witness unverified', self.cli('pending'))
        save(pins, identity)
        follow = store / 'follow-state.json'
        original = json.loads(follow.read_text())
        save(follow, dict(original, floor=14))
        self.assertIn(b'follow revision unverified', self.cli('pending'))
        save(follow, original)
        inbox.write_text('{"scope":"duplicate","scope":"duplicate"}')
        self.assertIn(b'delivery history unverified', self.cli('pending'))
        inbox.unlink()
        self.assertIn(b'delivery history unverified', self.cli('pending'))
        self.cli('reply', 'ack', '--id', key)
        self.cli('discuss', 'ack', '--request', 'w1', '--status', 'received')
        output = self.cli('pending')
        self.assertNotIn(key.encode(), output)
        self.assertNotIn(digest('w1').encode(), output)
        self.assertIn(b'delivery history unverified', output)

    def test_unsafe_history_and_unseen_draft(self):
        self.question()
        self.prepare_question()
        store = history(self)
        owner = self.launch(self.repo, options=['--observe'])
        self.expect(owner, b'idle under 60s')
        follow = store / 'follow-state.json'
        enrolled = json.loads(follow.read_text())
        save(follow, dict(enrolled, floor=14))
        self.expect(owner, b'unsafe')
        self.expect(owner, b'follow revision unverified')
        save(follow, enrolled)
        self.expect(owner, b'idle under 60s')
        draft = store / 'draft-state.json'
        original = json.loads(draft.read_text())
        save(draft, dict(original, unseen=True))
        self.expect(owner, b'blocked')
        self.expect(owner, b'draft pending')
        save(draft, original)
        self.expect(owner, b'idle under 60s')
        draft.write_text('broken')
        self.expect(owner, b'unsafe')
        save(draft, original)
        self.expect(owner, b'idle under 60s')

    def test_wake_history(self):
        self.question()
        key = self.reply().encode()
        self.check_owner_status(b'blocked')
        store = history(self)
        hb = store / 'heartbeat-604'
        delivery = hb / 'delivery.json'
        record = json.loads(delivery.read_text())
        wake = dict(generation=1, roster=record['roster'], idleFrom=1, idleThrough=61,
                    idleSeconds=60, samples=2, reservedAt=62, submittedAt=63, workingAt=64,
                    followAt=0, draftAt=0, goalsAt=0, inboxAt=0)
        record.update(sent=63, lastWake=wake)
        save(delivery, record)
        self.assertIn(b'First: Inbox', self.cli('pending'))
        conflict = dict(wake, roster=digest('other'))
        save(delivery, dict(record, lastWake=conflict))
        self.check_wake_conflict(store, key, uncertain=False)
        uncertain = dict(conflict, submittedAt=None, workingAt=None)
        save(delivery, dict(record, phase='uncertain', sent=62, lastWake=uncertain))
        self.check_wake_conflict(store, key, uncertain=True)

        goals = store / 'goals-wake.json'
        original = json.loads(goals.read_text())
        goals.unlink()
        self.check_wake_conflict(store, key, uncertain=True)
        save(delivery, dict(record, lastWake=conflict))
        self.check_wake_conflict(store, key, uncertain=False)
        save(goals, original)

        save(delivery, dict(record, lastWake=dict(wake, generation=2)))
        self.assertIn(b'delivery history unverified', self.cli('pending'))
        assignment = hb / 'assignment.json'
        roster = save(assignment, dict(json.loads(assignment.read_text()), generation=2))
        record.update(generation=2, roster=roster)
        save(delivery, record)
        self.assertIn(b'First: Inbox', self.cli('pending'))
        self.check_owner_status(b'blocked')
        submitted = dict(wake, workingAt=None)
        save(delivery, dict(record, phase='submitted', lastWake=submitted))
        self.assertIn(b'awaiting uptake', self.cli('pending'))
        save(delivery, dict(record, phase='uncertain', sent=62,
                            lastWake=dict(submitted, submittedAt=None)))
        self.assertIn(b'reconcile uncertain delivery', self.cli('pending'))
        now = time.time() - 1
        save(delivery, dict(record, sent=now, lastWake=dict(wake, submittedAt=now, workingAt=now)))
        self.assertIn(b'cooldown', self.cli('pending'))

    def check_owner_status(self, status):
        owner = self.launch(self.repo, options=['--observe'])
        self.expect(owner, status)
        owner.terminate()
        self.exited(owner)

    def check_wake_conflict(self, store, key, uncertain):
        def snapshot():
            return {p: p.read_bytes() for root in (store, self.directory.parent)
                    for p in root.rglob('*') if p.is_file()}

        before = snapshot()
        reason = b'delivery history unverified'
        if uncertain:
            reason += b'; reconcile uncertain delivery'
        for _ in range(2):
            out = self.cli('pending')
            self.assertIn(b'Defer: ' + reason + b'\n', out)
            self.assertIn(b'Local: Inbox ' + key, out)
            self.assertNotIn(b'First:', out)
            owner = self.launch(self.repo, options=['--observe'])
            self.check_blocked_reply(owner, reason, key)
            follower = self.launch(self.link)
            self.check_blocked_reply(follower, reason, key)
            owner.terminate()
            self.exited(owner)
            self.exited(follower)
            self.assertEqual(before, snapshot())

    def check_blocked_reply(self, proc, reason, key):
        output = self.expect(proc, reason)
        self.assertIn(key, output)
        # Attached views can receive the summary before the owner's status.
        if b'blocked' not in output:
            output += self.expect(proc, b'blocked')
        self.assertNotIn(b'idle', output)

    def test_pending_decision(self):
        self.question()
        path = self.directory / 'state.json'
        state = json.loads(path.read_text())
        state['duties'][-1]['progress'].update(revision=13, last=dict(revision=12, reason='fixture'))
        save(path, state)
        self.cli('heartbeat', 'block', '--revision', '13', '--question', 'private-question',
                 '--why', 'No scope', '--recommend', 'Wait', '--resume', 'Choose scope')
        self.assertIn(b'human blocker', self.cli('pending'))
        key = self.reply()
        output = self.cli('pending')
        self.assertNotIn(b'human blocker', output)
        self.assertIn(key.encode(), output)
        self.cli('reply', 'ack', '--id', key)
        self.assertNotIn(key.encode(), self.cli('pending'))
        self.assertEqual(json.loads(path.read_text()), state)

    def test_working_notice(self):
        self.working_notice('deadline')

    def test_working_event(self):
        self.working_notice('event')

    def working_notice(self, cause):
        path = self.directory / 'state.json'
        state = json.loads(path.read_text())
        duty = state['duties'][0]
        duty['owner'] = 'Worker'
        duty['state']['waiting']['deadline'] = '2020-01-02T03:04:05Z'
        save(path, state)
        self.agents('working')
        owner = self.launch(self.repo, options=['--observe'])
        self.expect(owner, b'worker working')
        event = ['--event', 'demo:1:done'] if cause == 'event' else []
        self.cli('check', '--ops', 'busy', *event)
        self.assertIn(cause.encode(), self.cli('pending'))
        self.assertNotIn(b'worker finished', self.expect(owner, b'review saved notice'))
        view = self.launch(self.link)
        self.assertIn(b'review saved notice', self.expect(view, b'worker working'))
        self.agents('idle')
        self.expect(owner, b'blocked')
        self.agents('done')
        self.expect(owner, b'worker finished')
        owner.terminate()
        self.exited(owner)
        self.exited(view)

    def test_goals_footer(self):
        self.queue()
        size = (100, 14)
        owner = self.launch(self.repo, True, ['--observe'], size)
        screen = terminal.Frames(owner.fd, size)
        screen.wait(['Review Goals', 'enrollment missing'])
        view = self.launch(self.link, True, size=size)
        attached = terminal.Frames(view.fd, size)
        attached.wait(['Review Goals', 'enrollment missing'])
        for frame, control in [(screen, 'Ctrl-C stops Weaver'), (attached, 'Ctrl-C detaches')]:
            line = frame.current[-1]
            for label in [control, 'blocked', 'workers', 'read-only', 'Review Goals', 'enrollment missing']:
                self.assertIn(label.lower(), line.lower())
            self.assertLessEqual(len(line), 100)
        os.write(view.fd, b'q')
        self.exited(view)
        os.write(owner.fd, b'q')
        self.exited(owner)

    def test_competing_finish(self):
        self.queue()
        self.agents('done')
        owner = self.launch(self.repo, options=['--observe'])
        ref = (digest('demo') + '@1').encode()
        self.assertIn(ref, self.expect(owner, b'review worker result +1'))
        self.agents('idle')
        self.cli('discuss', 'ack', '--request', 'w1', '--status', 'received')
        self.expect(owner, b'review pending')
        self.assertIn(ref, self.expect(owner, b'review worker result'))
        self.dispose(1, 'wait', '--next', 'Review', '--event', 'done',
                     '--deadline', '2099-01-02T03:04:05Z')
        self.assertNotIn(ref, self.expect(owner, b'worker rearmed'))
        owner.terminate()
        self.exited(owner)

    def test_question_and_goals(self):
        self.question()
        self.reply()
        history(self)
        self.cli('record', '--track', 'weaver', '--id', 'independent', '--owner', 'Ops',
                 '--event', 'check', '--deadline', '2099-01-02T03:04:05Z',
                 '--next', 'Wait', '--hold', 'Needs input: private-ordinary')
        self.queue()
        out = self.cli('pending')
        self.assertIn(b'First: Goals', out)
        self.assertIn(b'await answer', out)
        self.assertNotIn(b'Defer:', out)

    def test_receipt_overdue(self):
        self.question()
        key = self.reply()
        path = self.directory / 'state.json'
        state = json.loads(path.read_text())
        state['duties'][-1]['state']['waiting']['deadline'] = '2020-01-02T03:04:05Z'
        save(path, state)
        self.cli('reply', 'ack', '--id', key)
        out = self.cli('pending')
        self.assertNotIn(key.encode(), out)
        self.assertIn(b'@13 review overdue wait remaining 1 disposed revision 12', out)

    def test_history_worker_drift(self):
        self.question()
        key = self.reply()
        hb = history(self) / 'heartbeat-604'
        path = hb / 'assignment.json'
        assignment = json.loads(path.read_text())
        delivery = hb / 'delivery.json'
        record = json.loads(delivery.read_text())
        for worker in [None, dict(assignment['worker'], job='wrong'), dict(assignment['worker'], pin='3'*64)]:
            roster = save(path, dict(assignment, worker=worker))
            save(delivery, dict(record, roster=roster))
            out = self.cli('pending')
            self.assertIn(b'worker assignment unverified', out)
            self.assertIn(key.encode(), out)
            self.assertNotIn(b'First:', out)

    def test_timer_history(self):
        self.question()
        self.reply()
        self.queue()
        path = self.directory / 'state.json'
        state = json.loads(path.read_text())
        duty = state['duties'][-1]
        event = 'Weaver Ops: next check'
        deadline = '2021-01-02T03:04:05Z'
        duty['state']['waiting'].update(event=event, deadline=deadline)
        save(path, state)
        follow = history(self) / 'follow-state.json'
        wait = dict(Revision='13', Event=event, Next=duty['next'], Deadline=deadline)
        timer = dict(json.loads(follow.read_text()), rev='13', wait=wait, sentReasons=[],
                     awaitActivity=False, worked=False, idleSpent=False)
        save(follow, timer)
        self.assertIn(b'First: Follow', self.cli('pending'))
        for budget in ['unknown', {'remaining': 0}]:
            duty['attempts'] = budget
            save(path, state)
            self.assertIn(b'First: Goals', self.cli('pending'))
        duty['attempts'] = {'remaining': 1}
        save(path, state)
        due = datetime.fromisoformat(deadline.replace('Z', '+00:00')).timestamp()
        sent = dict(timer, sent=due + 60, sentReasons=['check due'], worked=True)
        before = path.read_bytes()
        for stamp in [1, due - 1, due - 0.25, due, due + 1]:
            save(follow, dict(sent, sent=stamp))
            out = self.cli('pending')
            self.assertIn((digest('self-host-585') + '@13').encode(), out)
            self.assertEqual(b'already notified' in out, stamp >= due)
            self.assertEqual(b'timer history unverified' in out, stamp < due)
            if stamp < due:
                self.assertIn(b'@13 review overdue wait', out)
            self.assertEqual(path.read_bytes(), before)
        for invalid in [dict(sent, sentReasons=['another reason']), dict(sent, worked=None),
                        dict(sent, awaitActivity=True), dict(sent, sent=0)]:
            save(follow, invalid)
            out = self.cli('pending')
            self.assertIn(b'timer history unverified', out)
            self.assertNotIn(b'already notified', out)
            self.assertIn(b'First: Goals', out)
        save(follow, sent)
        self.assertIn(b'already notified', self.cli('pending'))
        save(follow, dict(sent, sent=due-1))
        self.cli('check', '--ops', 'busy')
        notice = self.cli('pending')
        self.assertIn(b'@13 review saved notice', notice)
        self.assertIn(b'timer history unverified', notice)
        for age, expected in [(119, True), (121, False)]:
            save(follow, dict(sent, sent=time.time()-age))
            self.assertEqual(b'cooldown' in self.cli('pending'), expected)

    def test_malformed_summary_event(self):
        with self.silent_listener() as listener:
            view = self.launch(self.link, True)
            with listener.accept()[0] as peer:
                body = compact(dict(version=1, sample=int(time.time()*1000), status=ord('i'), summary=None)).encode()
                peer.sendall(b'W4\x00' + len(body).to_bytes(2, 'big') + body + b'?')
                self.assertNotEqual(view.wait(timeout=4), 0)

    def test_pending_wait_drift(self):
        self.agents('done')
        self.queue()
        owner = self.launch(self.repo, options=['--observe'])
        self.expect(owner, b'review worker result')
        path = self.directory / 'state.json'
        state = json.loads(path.read_text())
        state['duties'][0]['next'] = 'private-replaced'
        save(path, state)
        self.expect(owner, b'check track state')
        view = self.launch(self.link)
        self.assertNotIn(b'review worker result', self.expect(view, b'review queued response'))
        owner.terminate()
        self.exited(owner)
        self.exited(view)

    def test_budget_summary(self):
        self.question()
        self.reply()
        follow = history(self) / 'follow-state.json'
        path = self.directory / 'state.json'
        state = json.loads(path.read_text())
        duty = state['duties'][-1]
        event, deadline = 'Weaver Ops: next check', '2021-01-02T03:04:05Z'
        duty['state']['waiting'].update(event=event, deadline=deadline)
        wait = dict(Revision='13', Event=event, Next=duty['next'], Deadline=deadline)
        save(follow, dict(json.loads(follow.read_text()), rev='13', wait=wait, sentReasons=[],
                          awaitActivity=False, worked=False, idleSpent=False))
        for budget, reason in [('unknown', b'unknown budget'), ({'remaining': 0}, b'budget exhausted')]:
            duty['attempts'] = budget
            save(path, state)
            before = path.read_bytes()
            owner = self.launch(self.repo, options=['--observe'])
            self.assertIn(b'review overdue wait', self.expect(owner, reason))
            view = self.launch(self.link)
            self.assertIn(b'review overdue wait', self.expect(view, reason))
            owner.terminate()
            self.exited(owner)
            self.exited(view)
            self.assertEqual(before, path.read_bytes())

    def test_unreadable_goals(self):
        self.queue()
        path = self.directory.with_name(self.directory.name + '-discussion-weaver') / 'state.json'
        path.write_text('broken')
        self.agents('done')
        owner = self.launch(self.repo, options=['--observe'])
        self.assertIn(b'review worker result', self.expect(owner, b'Goals unavailable'))
        self.assertNotIn('editor', (self.root / 'calls').read_text())
        owner.terminate()
        self.exited(owner)

    def test_replacement_preview(self):
        self.agents('done')
        owner = self.launch(self.repo, options=['--observe'])
        self.expect(owner, b'review worker result')
        self.agents(session='replacement')
        self.save(dict(self.config, tasks=[dict(self.worker, session='replacement')]))
        self.confirm(self.preview('workers'))
        self.assertNotIn(b'review worker result', self.expect(owner, b'idle under 60s'))
        owner.terminate()
        self.exited(owner)

    def test_invalid_request(self):
        self.question()
        self.reply()
        self.queue()
        history(self)
        path = self.directory.with_name(self.directory.name + '-discussion-weaver') / 'state.json'
        data = json.loads(path.read_text())
        for key in ['private-Unrepresentable', 'a' * 97]:
            data['thread']['current']['request'] = key
            save(path, data)
            output = self.cli('pending')
            self.assertIn(digest(key).encode(), output)
            self.assertIn(b'Goals identity unverified', output)
            self.assertIn(b'First: Inbox', output)
            self.assertNotIn(b'First: Goals', output)

    def test_pending_privacy(self):
        env = dict(self.env, GIT_DIR=str(self.root / 'private-git-directory'))
        result = sp.run([terminal.WEAVER, 'pending'], cwd=self.link, env=env, capture_output=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertNotIn(b'private-', result.stderr + result.stdout)
        self.assertIn(b'Unverified repository', result.stderr)

    def test_untrusted_summary(self):
        with self.silent_listener() as listener:
            view = self.launch(self.link)
            with listener.accept()[0] as peer:
                summary = dict(lane='Goals', reference='a'*64, action='private-value', defer='', remaining=0)
                data = compact(dict(version=1, sample=int(time.time()*1000), status=ord('i'), summary=summary)).encode()
                peer.sendall(b'W4\x00' + len(data).to_bytes(2, 'big') + data)
                self.assertNotEqual(view.wait(timeout=4), 0)
                self.assertNotIn(b'private-', view.stdout.read())
