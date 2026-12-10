"""Select the pinned simulator toolchain on developer and hosted Macs."""

import os
import re
from pathlib import Path
import subprocess

XCODE = "26.2"


RUNTIME = 'com.apple.CoreSimulator.SimRuntime.iOS-26-2'
WATCH_RUNTIME = 'com.apple.CoreSimulator.SimRuntime.watchOS-26-2'
RESOLUTION = Path('src/eigin_ios/Eigin-iOS.xcodeproj/project.xcworkspace/xcshareddata/swiftpm/Package.resolved')


def validate_runtimes(data):
    """Return the installed builds of the two required simulator runtimes."""
    builds = {r['identifier']: r.get('buildversion', r.get('version', '')) for r in data['runtimes']
              if r.get('isAvailable') and r['identifier'] in {RUNTIME, WATCH_RUNTIME}}
    missing = {RUNTIME, WATCH_RUNTIME} - builds.keys()
    if missing:
        raise RuntimeError(f'Missing simulator runtimes: {sorted(missing)}')
    return builds


def select_xcode(local=False):
    """Select an installed stable Xcode explicitly, never the queue default."""
    if local:
        version = subprocess.check_output(['xcodebuild', '-version'], text=True).strip()
        if not re.fullmatch(r'Xcode 26(?:\.\d+)*\nBuild version [A-Za-z0-9]+', version):
            raise ValueError(f'Select Xcode 26.x with xcode-select or DEVELOPER_DIR. Found: {version!r}')
        return version
    found = []
    for app in sorted(Path("/Applications").glob("Xcode*.app")):
        developer = app / "Contents/Developer"
        try:
            version = subprocess.check_output(
                ["xcodebuild", "-version"], text=True,
                env={**os.environ, "DEVELOPER_DIR": str(developer)},
            ).strip()
        except subprocess.CalledProcessError:
            continue
        found.append(version.replace("\n", ", "))
        if version == f"Xcode {XCODE}\nBuild version 17C52":
            os.environ["DEVELOPER_DIR"] = str(developer)
            print(version, flush=True)
            return
    raise ValueError(f"Install Xcode {XCODE} (17C52) alongside your current Xcode in /Applications. "
                     f"Found: {'; '.join(found) or 'no Xcode installation'}.")
