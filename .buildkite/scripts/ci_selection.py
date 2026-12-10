"""Shared MR check selection and the repository inputs each suite consumes."""

COMPONENTS = {'relay', 'postgres', 'sdk'}
CHECKS = ('ci-tests', 'versions', 'relay', 'postgres', 'sdk', 'ios')
SHARED = {'justfile', 'Cargo.toml', 'Cargo.lock', 'rust-toolchain', 'rust-toolchain.toml'}


IOS_VERSION_INPUTS = {'package.json', 'package-lock.json', 'src/eigin_relay/Cargo.toml',
                      'src/eigin_relay/Cargo.lock', 'src/eigin_cli/Cargo.toml', 'src/eigin_cli/Cargo.lock'}


def affects(check, path):
    """Return whether the check consumes this repository input."""
    if path.startswith(('.buildkite/scripts/', '.buildkite/tests/')) or path in ('.buildkite/pipeline.yml', '.buildkite/bootstrap.yml', 'justfile'):
        return True
    if check == 'ci-tests':
        return path == 'src/eigin_ios/project.yml'
    if path.startswith(('tools/', '.cargo/')) or path in SHARED:
        return True
    if check == 'versions':
        name = path.rsplit('/', 1)[-1]
        return (name in {'Cargo.toml', 'Cargo.lock', 'package.json', 'package-lock.json', '.npmrc',
                         'THIRD-PARTY-NOTICES.txt', 'NOTICES.json', 'SDK-NOTICES.txt'} or
                path.startswith(('LICENSES/', 'config/', 'src/eigin_sdk/crates/eigin_prompt_template/',
                                 'src/eigin_sdk/crates/eigin_screening/')) or
                (path.startswith(('src/eigin_sdk/', 'src/eigin_cli/')) and
                 (name.upper().startswith(('LICENSE', 'COPYING', 'NOTICE', 'COPYRIGHT')) or
                  name in {'build.rs', 'lib.rs', 'main.rs'})) or
                path in {'LICENSE', 'src/eigin_ios/project.yml', 'design/tokens.json'})
    if check in ('relay', 'postgres'):
        return path.startswith('src/eigin_relay/')
    if check == 'sdk':
        return path.startswith(('src/eigin_sdk/', 'design/knowledge/'))
    if check == 'ios':
        return (path.startswith(('src/eigin_ios/', 'src/eigin_sdk/', 'config/', 'design/')) or
                path in IOS_VERSION_INPUTS or path == '.env.example')
    raise ValueError(f'Unknown check: {check}')


def selected(paths):
    """Map selected checks to the reason they must run."""
    if paths is None:
        return dict.fromkeys(CHECKS, 'comparison unavailable')
    reasons = {}
    for path in sorted(paths):
        for check in CHECKS:
            if affects(check, path):
                reasons.setdefault(check, path)
    return reasons
