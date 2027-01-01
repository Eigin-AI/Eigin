"""Offline foreground session checks with disposable homes and real PTYs."""
import fcntl
import hashlib
import os
from pathlib import Path
import pty
import select
import signal
import socket
import subprocess as sp
import struct
import sys
import tempfile
import termios
import time
import unittest

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).parent))
from pty_frames import Frames

WEAVER = str(Path(sys.argv.pop()).resolve())


class Sessions(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.repo = self.root / "main"
        self.link = self.root / "linked"
        self.env = dict(PATH="/usr/bin:/bin", GIT_CONFIG_NOSYSTEM="1",
                        HOME=str(self.root), TERM="xterm-256color")
        self.git("init", "-q", self.repo)
        self.git("-C", self.repo, "worktree", "add", "-q", "--orphan",
                 "-b", "linked", self.link)
        scope = hashlib.sha256(os.fsencode(self.repo / ".git")).hexdigest()
        self.runtime = Path("/tmp") / f"weaver-{os.geteuid()}-{scope}"
        self.endpoint = self.runtime / "s"
        self.assertFalse(self.runtime.exists())
        self.addCleanup(self.cleanup_runtime)

    def cleanup_runtime(self):
        self.endpoint.unlink(missing_ok=True)
        if self.runtime.exists():
            self.runtime.rmdir()

    def git(self, *args):
        sp.run(["git", *args], cwd=self.root, env=self.env, check=True)

    def launch(self, repo, tui=False):
        env = dict(self.env, HOME=str(repo.parent / (repo.name + "-home")))
        Path(env["HOME"]).mkdir(exist_ok=True)
        if tui:
            master, slave = pty.openpty()
            self.addCleanup(os.close, master)
            self.addCleanup(os.close, slave)
            fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 100, 0, 0))
            original = termios.tcgetattr(slave)
            proc = sp.Popen([WEAVER, "start"], cwd=repo, env=env,
                            stdin=slave, stdout=slave, stderr=slave)
            proc.fd = master
            proc.terminal = slave, original
        else:
            proc = sp.Popen([WEAVER, "start", "--headless"], cwd=repo, env=env,
                            stdin=sp.DEVNULL, stdout=sp.PIPE, stderr=sp.STDOUT)
            self.addCleanup(proc.stdout.close)
            proc.fd = proc.stdout.fileno()
        self.addCleanup(self.reap, proc)
        proc.pending = b""
        return proc

    def reap(self, proc):
        if proc.poll() is None:
            proc.kill()
            proc.wait(timeout=3)

    def expect(self, proc, token):
        deadline = time.monotonic() + 6
        while token not in proc.pending:
            left = deadline - time.monotonic()
            if left <= 0 or not select.select([proc.fd], [], [], left)[0]:
                break
            chunk = os.read(proc.fd, 8192)
            if not chunk:
                break
            proc.pending += chunk
        self.assertIn(token, proc.pending)
        before, _, proc.pending = proc.pending.partition(token)
        return before

    def exited(self, proc):
        self.assertEqual(proc.wait(timeout=5), 0)
        if hasattr(proc, "terminal"):
            slave, original = proc.terminal
            self.assertEqual(termios.tcgetattr(slave), original)

    def test_dashboard_owner(self):
        owner = self.launch(self.repo, tui=True)
        self.expect(owner, b"Owner")
        logs = self.launch(self.link)
        self.assertEqual(self.expect(logs, b"Weaver is already running"), b"")
        self.expect(logs, b"View attached")
        view = self.launch(self.link, tui=True)
        self.expect(view, b"Attached")
        self.expect(logs, b"View attached")
        os.write(view.fd, b"q")
        self.exited(view)
        self.expect(logs, b"View detached")
        os.write(owner.fd, b"q")
        self.expect(logs, b"Weaver owner stopped")
        self.exited(logs)
        self.exited(owner)
        self.assertFalse(self.runtime.exists())

    def test_headless_owner(self):
        owner = self.launch(self.link)
        self.expect(owner, b"Weaver started")
        view = self.launch(self.repo, tui=True)
        self.expect(view, b"Attached")
        self.expect(owner, b"View attached")
        os.write(view.fd, b"\x03")
        self.exited(view)
        self.expect(owner, b"View detached")
        view = self.launch(self.repo, tui=True)
        self.expect(view, b"Attached")
        owner.send_signal(signal.SIGINT)
        self.exited(owner)
        self.exited(view)

    def test_race_and_independent_repository(self):
        pair = [self.launch(repo) for repo in (self.repo, self.link)]
        lines = [self.expect(p, b"\n") for p in pair]
        owners = [p for p, line in zip(pair, lines) if b"Weaver started" in line]
        self.assertEqual(len(owners), 1, lines)
        owner, = owners
        pair.remove(owner)
        view, = pair
        self.assertTrue(any(b"already running" in line for line in lines))
        for p in (owner, view):
            self.expect(p, b"View attached")
        other = self.root / "other"
        self.git("init", "-q", other)
        independent = self.launch(other)
        self.expect(independent, b"Weaver started")
        view.terminate()
        self.exited(view)
        self.expect(owner, b"View detached")
        owner.terminate()
        self.exited(owner)
        self.assertIsNone(independent.poll())
        independent.terminate()
        self.exited(independent)

    def stored_files(self):
        home = self.root / "linked-home"
        return {p.relative_to(home): p.read_bytes() for p in home.rglob("*") if p.is_file()}

    def dashboard_with_outbox(self):
        track = self.link / ".weaver/tracks/weaver"
        track.mkdir(parents=True)
        (track / "README.md").write_text("---\narchived: false\nmilestones: []\n---\n# Offline demo\n")
        owner = self.launch(self.repo)
        self.expect(owner, b"Weaver started")
        view = self.launch(self.link, tui=True)
        frames = Frames(view.fd, (100, 24))
        frames.wait(["Attached"])
        os.write(view.fd, b"\ron")
        frames.wait(["Feedback for Orchestrator", "Attached", "Ctrl-C detaches"])
        return owner, view, frames

    def test_stop_with_open_draft(self):
        owner, view, frames = self.dashboard_with_outbox()
        os.write(view.fd, b"unsent-value")
        frames.wait(["unsent-value"])
        before = self.stored_files()
        owner.terminate()
        self.exited(owner)
        frames.wait(["Weaver stopped", "Local draft", "Outbox", "unsent-value", "Ctrl-C"])
        os.write(view.fd, b"\ryq")
        fresh = self.launch(self.link)
        self.expect(fresh, b"Weaver started")
        self.assertIsNone(view.poll())
        os.write(view.fd, b"\x03")
        self.exited(view)
        fresh.terminate()
        self.exited(fresh)
        self.assertNotIn(b"View attached", fresh.stdout.read())
        self.assertEqual(self.stored_files(), before)

    def test_crash_with_parked_draft(self):
        owner, view, frames = self.dashboard_with_outbox()
        os.write(view.fd, b"parked-text")
        frames.wait(["parked-text"])
        os.write(view.fd, b"\x1b")
        frames.wait(["Draft kept until quit"])
        os.write(view.fd, b"\x1b")
        frames.wait(["Overview"])
        os.write(view.fd, b"\r\rfsection-text")
        frames.wait(["section-text"])
        owner.kill()
        owner.wait(timeout=3)
        frames.wait(["Weaver stopped", "parked-text", "Ctrl-C", "1/2"])
        os.write(view.fd, b"\x1b[C")
        frames.wait(["section-text", "Goal", "2/2"])
        os.write(view.fd, b"\x1b[D")
        frames.wait(["parked-text", "1/2"])
        os.write(view.fd, b"\x03")
        self.exited(view)

    def test_disconnect_before_submit(self):
        track = self.link / ".weaver/tracks/weaver"
        track.mkdir(parents=True)
        fields = ("Goal", "Success", "Next", "Why", "Then", "Later")
        (track / "README.md").write_text("---\narchived: false\nmilestones: []\n---\n# Offline demo\n"
                                         + "".join(f"**{key}:** Example\n" for key in fields))
        (track / "findings.md").write_text("**Track finding:** Example\n")
        home = self.root / "linked-home"
        home.mkdir()
        sp.run([WEAVER, "record", "--track", "weaver", "--id", "example", "--owner", "Ops",
                "--next", "Try this", "--event", "ready", "--deadline", "2020-01-02T03:04:05Z",
                "--hold", "Needs input: Choose scope"], cwd=self.link,
               env=dict(self.env, HOME=str(home)), check=True)
        cases = (("Reply", b"i\rr"), ("Discussion", b"m\r"))
        for editor, keys, parked in [(e, k, p) for e, k in cases for p in (False, True)]:
            with self.subTest(editor=editor, parked=parked):
                owner = self.launch(self.repo)
                self.expect(owner, b"Weaver started")
                view = self.launch(self.link, tui=True)
                frames = Frames(view.fd, (100, 24))
                frames.wait(["Attached"])
                os.write(view.fd, keys + b"local-text")
                frames.wait(["Attached", "local-text"])
                if parked:
                    frames.before_input()
                    os.write(view.fd, b"\x1b")
                    frames.wait(["Attached", "Choose scope" if editor == "Reply" else "Goals & Plan"])
                before = self.stored_files()
                self.assertTrue(before)
                view.send_signal(signal.SIGSTOP)
                os.waitpid(view.pid, os.WUNTRACED)
                # Leave a lifecycle event ahead of EOF on the paused dashboard's socket.
                with socket.socket(socket.AF_UNIX) as newcomer:
                    newcomer.settimeout(3)
                    newcomer.connect(str(self.endpoint))
                    with newcomer.makefile("rb") as events:
                        self.assertEqual(events.read(3), b"W1+")
                    owner.kill()
                    owner.wait(timeout=3)
                os.write(view.fd, b"\r")
                view.send_signal(signal.SIGCONT)
                frames.wait(["Weaver stopped", editor, "local-text"])
                os.write(view.fd, b"\x03")
                self.exited(view)
                self.assertEqual(self.stored_files(), before)

    def test_empty_editor_exits(self):
        owner, view, _ = self.dashboard_with_outbox()
        owner.terminate()
        self.exited(owner)
        self.exited(view)

    def test_owner_loss(self):
        owner = self.launch(self.repo)
        self.expect(owner, b"Weaver started")
        logs = self.launch(self.link)
        self.expect(logs, b"View attached")
        view = self.launch(self.link, tui=True)
        self.expect(view, b"Attached")
        owner.kill()
        owner.wait(timeout=3)
        self.exited(logs)
        self.exited(view)
        fresh = self.launch(self.link)
        self.expect(fresh, b"Weaver started")
        fresh.terminate()
        self.exited(fresh)

    def test_endpoint_loss_does_not_transfer_ownership(self):
        owner = self.launch(self.repo)
        self.expect(owner, b"Weaver started")
        self.assertEqual(self.runtime.stat().st_mode & 0o777, 0o700)
        owner.send_signal(signal.SIGSTOP)
        os.waitpid(owner.pid, os.WUNTRACED)
        self.endpoint.unlink()
        attempt = self.launch(self.link)
        self.assertNotEqual(attempt.wait(timeout=6), 0)
        self.assertNotIn(b"Weaver started", attempt.stdout.read())
        self.endpoint.write_text("untouched")
        rejected = self.launch(self.link)
        self.assertNotEqual(rejected.wait(timeout=3), 0)
        owner.send_signal(signal.SIGCONT)
        self.assertNotEqual(owner.wait(timeout=3), 0)
        self.assertEqual(self.endpoint.read_text(), "untouched")

    def test_foreign_endpoint_is_never_repaired(self):
        self.runtime.mkdir(mode=0o700)
        target = self.root / "private"
        self.endpoint.symlink_to(target)
        refused = self.launch(self.repo)
        self.assertNotEqual(refused.wait(timeout=3), 0)
        self.assertTrue(self.endpoint.is_symlink())
        self.assertFalse(target.exists())

    def test_stalled_peer_and_terminal_requirement(self):
        result = sp.run([WEAVER, "start"], env=self.env, cwd=self.repo,
                        stdin=sp.DEVNULL, capture_output=True, timeout=5)
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(self.runtime.exists())
        owner = self.launch(self.repo)
        self.expect(owner, b"Weaver started")
        with socket.socket(socket.AF_UNIX) as stalled:
            stalled.connect(str(self.endpoint))
            self.expect(owner, b"View attached")
            view = self.launch(self.link)
            self.expect(view, b"View attached")
            owner.terminate()
            self.exited(owner)
            self.exited(view)


if __name__ == "__main__":
    unittest.main()
