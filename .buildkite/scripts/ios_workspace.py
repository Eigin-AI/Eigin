"""Prepare stable source paths and preserve unchanged Cargo inputs across jobs."""

import json
from pathlib import Path
import subprocess


def sync_inputs(source, destination, *excludes):
    """Keep mtimes for identical content, including freshly regenerated inputs."""
    destination.mkdir(parents=True, exist_ok=True)
    subprocess.run([
        "rsync", "--recursive", "--links", "--perms", "--checksum", "--delete",
        "--exclude=/.git", "--exclude=/tools/target", "--exclude=/src/eigin_sdk/target",
        "--exclude=/src/eigin_ios/DerivedData", "--exclude=/logs", *excludes,
        f"{source}/", f"{destination}/",
    ], check=True)


def prepare_xcode(generated, cache):
    """Sync after generation so Xcode never sees unchanged files deleted and recreated."""
    workspace = cache / "xcode"
    sync_inputs(generated, workspace, "--exclude=node_modules/", "--exclude=/src/eigin_ios/Build/")
    return workspace


def prepare(source, cache):
    """Sync the clean checkout while retaining Cargo targets for generation."""
    source, cache = Path(source).resolve(), Path(cache).resolve()
    if cache.is_relative_to(source) or source.is_relative_to(cache):
        raise ValueError("iOS cache and checkout must be separate directories")
    workspace = cache / "workspace"
    sync_inputs(source, workspace)
    metadata = workspace / ".git"
    metadata.unlink(missing_ok=True)
    metadata.symlink_to(source / ".git", target_is_directory=True)
    actual = subprocess.check_output(["git", "rev-parse", "--show-toplevel"], cwd=workspace, text=True)
    if Path(actual.strip()).resolve() != workspace:
        raise RuntimeError("Git did not resolve the stable iOS workspace")
    return workspace


def checkout_pin(dependency):
    """Express a SwiftPM source checkout in the committed lockfile format."""
    package = dependency["packageRef"]
    state = dependency["state"]
    if package["kind"] != "remoteSourceControl" or state["name"] != "sourceControlCheckout":
        raise ValueError("Unsupported SwiftPM checkout")
    return {"identity": package["identity"], "kind": package["kind"],
            "location": package["location"], "state": state["checkoutState"]}


def matches_resolution(state, resolution):
    """Treat unreadable or unfamiliar SwiftPM state as a cold cache."""
    try:
        workspace = json.loads(state.read_bytes())
        lock = json.loads(resolution.read_bytes())
        if workspace["version"] != 7 or lock["version"] != 2:
            return False
        cached = [checkout_pin(item) for item in workspace["object"]["dependencies"]]
        pins = lock["pins"]
        if not pins or any(not pin["state"]["revision"] for pin in pins):
            return False
        return sorted(cached, key=lambda p: p["identity"]) == sorted(pins, key=lambda p: p["identity"])
    except (OSError, ValueError, KeyError, TypeError):
        return False


def prepare_packages(checkout, cache, *, local_xcode):
    """Keep matching local checkouts without letting cached state supply a missing pin."""
    state = cache / "swift-packages/workspace-state.json"
    if local_xcode and matches_resolution(state, checkout / "src/eigin_ios/Package.resolved"):
        print("Reusing SwiftPM checkouts matching Package.resolved", flush=True)
        return
    state.unlink(missing_ok=True)
