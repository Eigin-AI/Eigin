"""Exercise the native watcher and Tasks together, confined to a disposable checkout."""
import fcntl
import hashlib
import json
import os
import subprocess
import time


def encoded(data):
    return json.dumps(data,separators=(',',':')).encode()


def digest(data):
    return hashlib.sha256(encoded(data)).hexdigest()


def publish(path,data):
    temp=path.with_suffix('.next')
    with os.fdopen(os.open(temp,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600),'wb') as out:
        out.write(encoded(data))
    temp.replace(path)
    return digest(data)


class WatchCases:
    def provision_watch(self):
        self.watcher=self.home/'watch'
        self.store=self.watcher/'recording-606'
        for path in (self.watcher,self.store,self.store/'outbox',self.store/'health'):
            path.mkdir(mode=0o700)
        publish(self.watcher/'follow.lock',None)
        scope=self.inspect_track()['scope']
        pin=digest(['ops','id',['term','original',str(self.repo)]])
        seal=publish(self.store/'enrolled.json',dict(mode='recording',scope=scope,after=12,
            ops=dict(pane='ops',kind='id',pin=pin)))
        roster=publish(self.store/'assignment.json',dict(generation=1,track='weaver',mode='active',worker=None))
        publish(self.store/'state.json',dict(seal=seal,generation=1,roster=roster,phase='armed',attempts=[]))
        self.health=self.store/'health/state.json'
        self.watch_args=[self.binary,'watch','--recording',str(self.watcher)]

    def start_watch(self):
        agent=dict(pane='ops',terminal='term',agent='pi',session_agent='pi',kind='id',session='original',
                   cwd=str(self.repo),focused=True,status='idle')
        edge='─'*32
        footer='\n'.join([edge,' '*32,edge,'~/Repositories/eigin (main)','model (sub)','Ops > Ops'])
        sample=dict(ops=agent,editor=footer,permission_pending=False,external_uncertain=False,last_external_ms=0)
        self.feed(sample)
        child=subprocess.Popen(self.watch_args,cwd=self.repo,env=self.env,stdin=subprocess.DEVNULL,
                               stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        self.addCleanup(child.wait)
        self.addCleanup(child.kill)
        until=time.monotonic()+4
        while time.monotonic()<until and not self.health.exists():
            self.assertIsNone(child.poll())
            time.sleep(.08)
            self.feed(sample)
        self.assertTrue(self.health.exists())
        return child

    def feed(self,sample):
        publish(self.store/'observation.json',dict(sample,at_ms=int(time.time()*1000)))

    def test_watch_existing_flock_and_owner_on_tasks(self):
        self.record('another-task')
        self.provision_watch()
        with (self.watcher/'follow.lock').open() as lock:
            fcntl.flock(lock,fcntl.LOCK_EX|fcntl.LOCK_NB)
            result=subprocess.run(self.watch_args,cwd=self.repo,env=self.env,capture_output=True,timeout=4)
            self.assertNotEqual(result.returncode,0)
            self.assertFalse(self.health.exists())
            fcntl.flock(lock,fcntl.LOCK_UN)
            child=self.start_watch()
            with self.assertRaises(BlockingIOError):
                fcntl.flock(lock,fcntl.LOCK_EX|fcntl.LOCK_NB)
        self.start(32,10,'--heartbeat',str(self.health))
        self.expect('Native watch · recording only','Idle 0s/60 · no sends','another-task')
        child.kill()
        child.wait()
        stale=json.loads(self.health.read_text())
        publish(self.health,dict(stale,at=time.time()-20))
        self.expect('Activity pending')
        self.assertNotIn(b'owner', self.repaint('Activity pending'))
        self.finish()
        stale.pop('owner')
        publish(self.health,dict(stale,at=time.time()))
        self.start(49,13,'--heartbeat',str(self.health))
        self.assertNotIn(b'External', self.expect('Idle for 0s', 'another-task'))

    def test_watch_inbox_records_reference_without_receipt(self):
        task='self-host-585'
        self.record(task,'--attempts','0',event='Daniel decision: Ready?')
        for revision in range(1,13):
            self.command(self.binary,'check','--event',f'{task}:{revision}:Daniel decision: Ready?')
            self.command(self.binary,'disposition','--id',task,'--revision',str(revision),
                         '--evidence','Reviewed','wait','--next','Resume','--event','Daniel decision: Ready?',
                         '--deadline','2099-01-02T03:04:05Z')
        self.enter_question(32,10)
        os.write(self.master,b'rPrivate answer\r')
        self.expect('Saved locally')
        self.finish()
        key=self.reference(12)
        self.assertIsNotNone(key)
        self.provision_watch()
        self.start_watch()
        recorded=json.loads((self.store/'outbox/state.json').read_text())
        self.assertEqual(recorded['wake'],dict(inbox=dict(id=key,revision=13)))
        self.assertNotIn('Private answer',str(recorded))
        self.assertEqual(self.reference(12),key)
        self.start(49,13,'--heartbeat',str(self.health))
        self.expect('Native watch · recording only','Recorded · await activity','Inbox (0)')

    def test_watch_goals_records_only_request_id(self):
        doc=self.track/'README.md'
        doc.write_text(doc.read_text()+'\n**Success:** Done\n**Next:** Review\n**Why:** Check\n'
                       '**Then:** Refine\n**Later:** Assess\n')
        (self.track/'findings.md').write_text('**Track finding:** Prioritize feedback')
        self.record('another-task')
        self.start(49,13)
        self.expect('Inbox (0)')
        os.write(self.master,b'm')
        self.expect('Enter Discuss')
        os.write(self.master,b'\r')
        self.expect('Your feedback')
        os.write(self.master,b'\x1b[200~Private feedback\x1b[201~')
        self.expect('Private feedback')
        os.write(self.master,b'\r')
        for _ in range(30):
            pending=json.loads(self.cli('discuss','pending'))['pending']
            if pending:break
            time.sleep(.1)
        self.assertIsNotNone(pending)
        self.provision_watch()
        self.start_watch()
        recorded=json.loads((self.store/'outbox/state.json').read_text())
        self.assertEqual(recorded['wake'],dict(goals=pending['request']))
        self.assertNotIn('Private feedback',str(recorded))
        self.assertEqual(json.loads(self.cli('discuss','pending'))['pending'],pending)
