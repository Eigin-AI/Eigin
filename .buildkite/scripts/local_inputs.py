"""Local diff, suite fingerprints and clean copies of the developer's inputs."""

import hashlib
import os
from pathlib import Path
import shutil
import stat
import subprocess
import sys

from ci_selection import affects


def git(*args):
    return subprocess.check_output(['git', *args], stderr=subprocess.PIPE)


def names(*args):
    return {os.fsdecode(p) for p in git(*args).split(b'\0') if p}


def changed(base):
    """Include committed, staged, unstaged and untracked paths."""
    try:
        target = git('rev-parse', '--verify', '--end-of-options', base + '^{commit}').strip()
        ancestor = git('merge-base', target, 'HEAD').strip()
        return (names('diff', '--name-only', '--no-renames', '-z', ancestor, '--') |
                names('diff', '--cached', '--name-only', '--no-renames', '-z', ancestor, '--') |
                names('ls-files', '--others', '--exclude-standard', '-z'))
    except subprocess.CalledProcessError:
        print(f'Comparison against {base} unavailable; selecting all suites.', file=sys.stderr)
        return None


def files():
    return sorted(names('ls-files', '--cached', '--others', '--exclude-standard', '-z'))


def fingerprint(check, identity, *, all_inputs=False):
    """Hash path, mode and bytes for every input, independent of commit or mtime."""
    digest = hashlib.sha256(f'local-ci:1:{check}:{identity}'.encode())
    for name in files():
        if not all_inputs and not affects(check, name):
            continue
        p = Path(name)
        if not p.exists() and not p.is_symlink():
            continue
        mode = p.lstat().st_mode
        if stat.S_ISLNK(mode):
            # Target contents may lie outside this suite's ordinary input set.
            if not all_inputs:
                return None
            content = hashlib.sha256(os.fsencode(os.readlink(p)))
        elif stat.S_ISREG(mode):
            content = hashlib.sha256()
            with p.open('rb') as stream:
                for block in iter(lambda: stream.read(1024 * 1024), b''):
                    content.update(block)
        else:
            raise ValueError(f'Unsupported CI input: {name}')
        digest.update(os.fsencode(name) + b'\0' + str(mode).encode() + b':' + content.digest())
    return digest.hexdigest()


def copy_checkout(destination):
    """Give CI scripts a disposable checkout, without local .env or build outputs."""
    subprocess.run(['git', 'clone', '--quiet', '--local', '--no-checkout', '.', destination], check=True)
    subprocess.run(['git', '-C', destination, 'read-tree', 'HEAD'], check=True)
    for name in files():
        source, target = Path(name), destination / name
        if source.is_symlink():
            if os.path.isabs(os.readlink(source)) or not source.resolve().is_relative_to(Path.cwd()):
                raise ValueError(f'Cannot run CI with an external symlink: {name}')
        elif not source.exists():
            continue
        elif not source.is_file():
            raise ValueError(f'Unsupported CI input: {name}')
        target.parent.mkdir(parents=True, exist_ok=True)
        # Fresh mtimes prevent Cargo from accepting a stale compiled artifact.
        shutil.copy(source, target, follow_symlinks=False)
