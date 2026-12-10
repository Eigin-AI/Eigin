"""Run selected MR checks locally; only verified passes are reusable."""

import argparse
from datetime import datetime, timezone
import fcntl
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tempfile
import time
from urllib.parse import urlencode

from ci_selection import CHECKS, selected
from ios_xcode import RESOLUTION, select_xcode, validate_runtimes
from local_inputs import changed, copy_checkout, fingerprint, git


def execute(check, state, expected, log):
    """Run the hosted suite against an isolated copy of the current inputs."""
    with tempfile.TemporaryDirectory() as temp:
        workspace = Path(temp) / 'checkout'
        copy_checkout(workspace)
        previous = Path.cwd()
        try:
            os.chdir(workspace)
            if expected != fingerprint('worktree', '', all_inputs=True):
                raise ValueError('Inputs changed while preparing the checkout; rerun just ci')
        finally:
            os.chdir(previous)
        cache = state / 'build' / check
        if check == 'ios':
            cache /= select_xcode(local=True).split()[-1]
        cache.mkdir(parents=True, exist_ok=True)
        env = {**os.environ, 'LINUX_CACHE_DIR': str(cache), 'IOS_CACHE_DIR': str(cache),
               'DOCKER_DEFAULT_PLATFORM': 'linux/amd64'}
        if check == 'ios':
            args = [sys.executable, '.buildkite/scripts/test-ios.py', '--local-xcode']
        elif check in ('versions', 'ci-tests'):
            args = ['bash', '.buildkite/scripts/run-baseline.sh', 'ci' if check == 'ci-tests' else check]
        else:
            args = ['bash', '.buildkite/scripts/run-linux-tests.sh', check]
        with log.open('wb') as output:
            subprocess.run(args, cwd=workspace, env=env, check=True, stdout=output, stderr=subprocess.STDOUT)


def identity(check):
    if check == 'ios':
        if platform.system() != 'Darwin':
            raise ValueError('iOS requires a Mac with Xcode 26.x and the required simulator runtimes')
        if not shutil.which('rustup'):
            raise ValueError('Install rustup to provide the pinned Rust toolchain for iOS')
        version = select_xcode(local=True)
        runtimes = subprocess.check_output(['xcrun', 'simctl', 'list', 'runtimes', '--json'])
        formatter = subprocess.check_output(['swiftformat', '--version'], text=True).strip()
        return json.dumps([version, platform.machine(), platform.mac_ver()[0], formatter,
                           validate_runtimes(json.loads(runtimes))], sort_keys=True)
    if check == 'postgres' and not (shutil.which('timeout') or shutil.which('gtimeout')):
        raise ValueError('Install GNU coreutils for the Postgres readiness timeout')
    try:
        engine = subprocess.check_output(['docker', 'info', '--format', '{{.ID}}/{{.ServerVersion}}'],
                                       text=True, stderr=subprocess.PIPE, timeout=15).strip() + '/linux-amd64'
        return engine
    except (OSError, subprocess.SubprocessError) as error:
        raise ValueError('Start a responsive local Docker engine with linux/amd64 support') from error


class RunReport:
    """Keep the status summary and combined suite output outside disposable checkouts."""

    def __init__(self, plan):
        self.directory = None
        if not plan:
            stamp = datetime.now(timezone.utc).strftime('%Y%m%dT%H%M%S.%fZ')
            self.directory = Path('logs/ci') / stamp
            self.directory.mkdir(mode=0o700, parents=True)
            self.note(f'CI report: {self.directory}/summary.log')

    def note(self, message):
        print(message, flush=True)
        if self.directory:
            with (self.directory / 'summary.log').open('a') as summary:
                print(message, file=summary)


def pass_key(check, state, inputs):
    """Tie an iOS pass to the package resolution left by its successful build."""
    if check != 'ios' or not inputs:
        return inputs
    build = select_xcode(local=True).split()[-1]
    resolution = state / 'build' / 'ios' / build / 'workspace' / RESOLUTION
    if not resolution.is_file():
        return None
    return hashlib.sha256(inputs.encode() + resolution.read_bytes()).hexdigest()


def matches_pass(record, check, key):
    """Bound local reuse when upstream package repositories may have changed."""
    if not key or not record.is_file():
        return False
    if check in {'ios', 'sdk'} and not 0 <= time.time() - record.stat().st_mtime < 86400:
        return False
    return record.read_bytes() == key.encode()


def check_one(check, reason, state, plan, force, expected=None, report=None):
    """A miss or forced run invalidates the previous result before executing."""
    if report is None:
        report = RunReport(plan)
    record = state / (check + '.pass')
    runner = identity(check)
    inputs = fingerprint(check, runner)
    reused = not force and matches_pass(record, check, pass_key(check, state, inputs))
    log = report.directory / f'{check}.log' if report.directory and not reused else None
    detail = f'; log: {log}' if log else ''
    report.note(f'{check}: {"reused" if reused else "run"} ({reason}){detail}')
    if plan or reused:
        return
    record.unlink(missing_ok=True)
    execute(check, state, expected, log)
    if inputs and inputs != fingerprint(check, identity(check)):
        raise ValueError('Inputs changed while testing; rerun just ci')
    key = pass_key(check, state, inputs)
    if key:
        tmp = record.with_suffix('.tmp')
        tmp.write_text(key)
        tmp.replace(record)
    report.note(f'{check}: passed')


def target_ref():
    """Use the open MR target, or the default branch before MR creation."""
    try:
        branch = git('symbolic-ref', '--short', 'HEAD').decode().strip()
        query = urlencode({'state': 'opened', 'source_branch': branch})
        data = subprocess.check_output(['glab', 'api', 'projects/:id/merge_requests?' + query],
                                       stderr=subprocess.PIPE, timeout=8)
        targets = {mr['target_branch'] for mr in json.loads(data)
                   if mr['source_project_id'] == mr['target_project_id']}
        if not targets:
            return 'origin/HEAD'
        if len(targets) == 1:
            return 'origin/' + targets.pop()
    except (OSError, ValueError, KeyError, subprocess.SubprocessError):
        pass
    print('MR target unavailable; selecting all. Use --base <ref> for offline comparison.', file=sys.stderr)
    return None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--base', help='target ref; defaults to the open MR target or origin/HEAD')
    parser.add_argument('--plan', action='store_true')
    parser.add_argument('--force', action='store_true')
    args = parser.parse_args()
    os.chdir(os.fsdecode(git('rev-parse', '--show-toplevel').rstrip(b'\n')))
    state = Path(os.fsdecode(git('rev-parse', '--absolute-git-dir').strip())) / 'local-ci'
    # Keep large build caches outside both checkout and Git metadata.
    worktree = hashlib.sha256(os.fsencode(state)).hexdigest()[:20]
    state = Path.home() / '.cache' / 'eigin-local-ci' / worktree
    state.mkdir(parents=True, exist_ok=True)
    base = args.base or target_ref()
    errors = []
    with (state / 'lock').open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        head = git('rev-parse', 'HEAD')
        checks = selected(changed(base) if base else None)
        report = RunReport(args.plan)
        report.note(f'Head: {head.decode().strip()} | Target: {base or "unknown"} | Cloud only: CLA')
        if not checks:
            report.note('No local CI checks required.')
            return 0
        expected = fingerprint('worktree', '', all_inputs=True) if not args.plan else None
        if 'ios' in checks and not args.plan:
            try:
                identity('ios')
            except (OSError, ValueError, RuntimeError, subprocess.CalledProcessError) as error:
                report.note(f'ios: unavailable: {error} No suites started.')
                return 1
        for check in CHECKS:
            if check not in checks:
                continue
            try:
                check_one(check, checks[check], state, args.plan, args.force, expected, report)
            except (ValueError, OSError, RuntimeError, subprocess.CalledProcessError) as error:
                errors.append(check)
                report.note(f'{check}: unavailable or failed ({checks[check]}): {error}')
            except KeyboardInterrupt:
                report.note(f'{check}: interrupted')
                raise
        if not args.plan and (head != git('rev-parse', 'HEAD') or
                              expected != fingerprint('worktree', '', all_inputs=True) or
                              selected(changed(base) if base else None) != checks):
            report.note('Worktree or comparison changed during CI; rerun just ci.')
            return 1
    if errors:
        report.note('Incomplete: ' + ', '.join(errors))
        return 1
    report.note(('Selected checks: ' if args.plan else 'Passed or reused: ') + ', '.join(checks))
    return 0


if __name__ == '__main__':
    sys.exit(main())
