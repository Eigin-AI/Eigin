"""Run repository checks with host tools and an isolated Postgres service."""

from contextlib import contextmanager, nullcontext
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import time
import uuid

from local_resources import defer_interrupts, limit, run_worker

RUST = '1.99.1'


def llvm_bin():
    """Prefer Homebrew LLVM over Apple's clang, which lacks the Wasm backend."""
    for directory in ('/opt/homebrew/opt/llvm/bin', '/usr/local/opt/llvm/bin'):
        if Path(directory, 'llvm-ar').is_file():
            return directory
    if shutil.which('llvm-ar') and shutil.which('clang'):
        return str(Path(shutil.which('llvm-ar')).parent)
    raise ValueError('Install LLVM with clang and llvm-ar (brew install llvm) for SDK Wasm')


def probe(*command):
    """Fail with the missing prerequisite rather than reusing an old pass."""
    try:
        return subprocess.check_output(command, text=True, stderr=subprocess.PIPE, timeout=15).strip()
    except (OSError, subprocess.SubprocessError) as error:
        raise ValueError(f'Check native CI prerequisite: {" ".join(command)}') from error


def require_wasm_tools():
    """Report missing SDK components before starting the native compilation."""
    installed = probe('rustup', 'component', 'list', '--toolchain', RUST, '--installed')
    if not all(name in installed for name in ('rustfmt', 'clippy')):
        raise ValueError(f'Run rustup component add --toolchain {RUST} rustfmt clippy')
    if 'rust-std-wasm32-unknown-unknown' not in installed:
        raise ValueError(f'Run rustup target add --toolchain {RUST} wasm32-unknown-unknown')


def native_identity(check):
    """Fingerprint tools used in place of the hosted Linux image."""
    tools = [platform.system(), platform.machine(), sys.version]
    if check == 'ci-tests':
        tools.append(shutil.which('rsync'))
    if check in ('ci-tests', 'versions'):
        tools.append(probe('just', '--version'))
    tools.append(probe('rustc', '+' + RUST, '-Vv'))
    if check == 'versions':
        tools.extend([probe('node', '--version'), probe('npm', '--version')])
    if check == 'sdk':
        require_wasm_tools()
        tools.append(probe(str(Path(llvm_bin()) / 'clang'), '--version'))
    if check == 'postgres':
        tools.append(probe('docker', 'info', '--format', '{{.ID}}/{{.ServerVersion}}'))
    return json.dumps(tools)


def ready(name):
    """Bound the entire wait, including unresponsive Docker commands."""
    deadline = time.monotonic() + 60
    while (remaining := deadline - time.monotonic()) > 0:
        result = subprocess.run(['docker', 'exec', name, 'pg_isready', '-h', '127.0.0.1',
                                 '-U', 'postgres', '-q', '-t', '1'], timeout=remaining)
        if result.returncode == 0:
            return
        time.sleep(1)
    raise RuntimeError('Postgres readiness timed out')


@contextmanager
def postgres(workspace, output):
    """Keep service cleanup in the lock owner even if the test worker dies."""
    name = 'eigin-local-' + uuid.uuid4().hex
    image = subprocess.check_output(['bash', '-c', 'source .buildkite/scripts/linux-images.sh; echo "$POSTGRES_IMAGE"'],
                                    cwd=workspace, text=True).strip()
    try:
        run_worker(['docker', 'run', '--detach', '--name', name, '-p', '127.0.0.1::5432',
                    '--env', 'POSTGRES_PASSWORD=postgres', image], stdout=output, stderr=subprocess.STDOUT)
        ready(name)
        address = probe('docker', 'port', name, '5432/tcp')
        url = f'postgres://postgres:postgres@{address}/postgres'
        yield {'DATABASE_URL': url, 'POOL_TEST_DATABASE_URL': url}
    finally:
        remove_postgres(name, output)


def remove_postgres(name, output):
    """Stop CI if Docker cannot remove the test database."""
    with defer_interrupts():
        try:
            subprocess.run(['docker', 'rm', '--force', '--volumes', name], stdout=output,
                           check=True, timeout=15)
        except (OSError, subprocess.SubprocessError) as error:
            raise SystemExit(f'Postgres cleanup failed for {name}: {error}') from error


def command(check):
    """Use the hosted suite commands without Linux provisioning."""
    if check == 'ios':
        return ['test-ios.py', '--local-xcode']
    if check == 'ci-tests':
        return ['check-ci.py', '--local']
    if check == 'versions':
        return ['check-versions.py', '--local']
    return ['check-linux.py', check, '--local']


def run_native(check, workspace, cache, log):
    """Send all managed build output to the selected shared family."""
    jobs = str(limit('JOBS', 3))
    env = dict(os.environ, CARGO_BUILD_JOBS=jobs, IOS_TEST_JOBS=jobs, CARGO_INCREMENTAL='0',
               CARGO_TARGET_DIR=str(cache / 'target'), IOS_CACHE_DIR=str(cache),
               RUSTUP_TOOLCHAIN=RUST, PYTHONDONTWRITEBYTECODE='1')
    if check == 'sdk':
        env['PATH'] = llvm_bin() + os.pathsep + env['PATH']
    script, *args = command(check)
    with log.open('wb') as output:
        with postgres(workspace, output) if check == 'postgres' else nullcontext({}) as service:
            run_worker([sys.executable, '.buildkite/scripts/' + script, *args], cwd=workspace,
                       env={**env, **service}, stdout=output, stderr=subprocess.STDOUT)
