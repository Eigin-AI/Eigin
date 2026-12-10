#!/usr/bin/env python3
"""Require iOS tests for relevant MRs; uncertain diffs require tests."""

import json
import os

def pipeline(branch):
    """Return the selected simulator job with a branch-scoped cache."""
    scope = "main" if branch == "main" else "mr"
    steps = [{
        "label": ":apple: iOS simulator tests", "key": "ios-tests",
        "agents": {"queue": "macos-medium"},
        "timeout_in_minutes": 60, "concurrency": 1,
        "concurrency_group": "eigin/ios-tests",
        "cache": {"name": f"ios-{scope}-xcode-17c52-rust-1-99-1-v2", "size": "30g",
                  "paths": ["~/.cache/eigin-ios"]},
        "artifact_paths": ["logs/ios-ci/**/*"],
        "command": "python3 .buildkite/scripts/test-ios.py",
    }]
    return {"steps": steps}


if __name__ == "__main__":
    branch = os.environ.get("BUILDKITE_BRANCH", "")
    print(json.dumps(pipeline(branch)))
