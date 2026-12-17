"""Coordinate local CI processes and bound the build directories they own."""

from contextlib import ExitStack, contextmanager, suppress
import fcntl
import os
from pathlib import Path
import shutil
import signal
import subprocess
import time

MIB = 1024 ** 2
GIB = 1024 * MIB


def root():
    """Return the per-user location shared by all Eigin worktrees."""
    return Path.home() / '.cache/eigin/local-ci'


def limit(name, default):
    """Read a positive integer setting before any cache changes."""
    value = os.getenv('EIGIN_CI_' + name, str(default))
    if not value.isdecimal() or int(value) < 1:
        raise ValueError(f'EIGIN_CI_{name} must be a positive integer')
    return int(value)


def progress(check):
    """Publish the current owner for waiting terminals."""
    (root() / 'current').write_text(f'{Path.cwd().name}: {check}')


def acquire(lock):
    """Wait without blocking status updates or cancellation."""
    start = time.monotonic()
    update = start
    while True:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            return time.monotonic() - start
        except BlockingIOError:
            now = time.monotonic()
            if now >= update:
                current = root() / 'current'
                owner = current.read_text() if current.exists() else 'starting'
                print(f'Waiting for local CI ({now - start:.0f}s): {owner}', flush=True)
                update = now + 10
            time.sleep(0.25)


@contextmanager
def slot(plan):
    """Serialize real runs only; never remove or replace the lock inode."""
    if plan:
        yield 0
        return
    limit('JOBS', 3)
    limit('CACHE_GIB', 25)
    limit('RESERVE_GIB', 20)
    root().mkdir(mode=0o700, parents=True, exist_ok=True)
    with (root() / 'lock').open('a') as lock:
        elapsed = acquire(lock)
        progress('selecting checks')
        yield elapsed


class SpaceError(Exception):
    """Stop the entire run if managed storage cannot meet the reserve."""


def trim(preferred=None):
    """Evict whole inactive build families, oldest first, under the run lock."""
    budget = limit('CACHE_GIB', 25) * GIB
    reserve = limit('RESERVE_GIB', 20) * GIB
    builds = root() / 'build'
    builds.mkdir(exist_ok=True)
    if builds.is_symlink():
        raise SpaceError(f'Refusing symlinked cache directory: {builds}')
    entries = [p for p in builds.iterdir() if not p.is_symlink() and p.is_dir()]
    entries.sort(key=lambda p: (p == preferred, p.stat().st_mtime_ns))
    sizes = [int(subprocess.check_output(['du', '-sk', p]).split()[0]) * 1024 for p in entries]
    used = sum(sizes)
    for path, size in zip(entries, sizes):
        if used <= budget and shutil.disk_usage(builds).free >= reserve:
            return
        print(f'Evicting local CI cache: {path.name} ({size / GIB:.2f} GiB)', flush=True)
        shutil.rmtree(path)
        used -= size
    missing = reserve - shutil.disk_usage(builds).free
    if missing > 0:
        needed = (missing + MIB - 1) // MIB
        raise SpaceError(f'Free another {needed} MiB for the {reserve // GIB} GiB local CI reserve')


@contextmanager
def snapshot(cache):
    """Keep checkout paths stable without carrying source files between checks."""
    checkout = root() / 'checkout'
    if checkout.exists():
        shutil.rmtree(checkout)
    trim(cache)
    if cache.is_symlink():
        raise SpaceError(f'Refusing symlinked build directory: {cache}')
    cache.mkdir(exist_ok=True)
    os.utime(cache)
    try:
        yield checkout
    finally:
        if checkout.exists():
            shutil.rmtree(checkout)
        trim()


def stop_group(process):
    """Give workers time to clean up, including children outliving the leader."""
    with suppress(ProcessLookupError):
        os.killpg(process.pid, signal.SIGINT)
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            process.poll()
            # Darwin can return EPERM while the last worker is exiting.
            with suppress(PermissionError):
                os.killpg(process.pid, 0)
            time.sleep(0.05)
        os.killpg(process.pid, signal.SIGKILL)
    process.wait()


@contextmanager
def defer_interrupts():
    """Delay cancellation without passing blocked signals to the child process."""
    pending = []
    with ExitStack() as restore:
        for sig in (signal.SIGINT, signal.SIGTERM):
            previous = signal.signal(sig, lambda signum, frame: pending.append(signum))
            restore.callback(signal.signal, sig, previous)
        yield
    if pending:
        signal.raise_signal(pending[0])


def run_worker(args, **options):
    """Keep the CI slot until the interrupted suite has shut down."""
    process = None
    try:
        with defer_interrupts():
            process = subprocess.Popen(args, start_new_session=True, **options)
        status = process.wait()
    except BaseException:
        if process is not None:
            stop_group(process)
        raise
    if status:
        raise subprocess.CalledProcessError(status, args)
