"""Exercise the host upload entry point with fake external commands."""

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]


class UploadTests(unittest.TestCase):
    script = ".buildkite/scripts/upload-pipeline.sh"
    target_variable = "MR_DIFF_TARGET"

    def upload(self, failure="", branch="main", pull_request="12", checks="relay sdk"):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            command = '''#!/usr/bin/env python3
import json, os, pathlib, sys
name = pathlib.Path(sys.argv[0]).name
args = sys.argv[1:]
with open(os.environ["COMMAND_LOG"], "a") as log:
    log.write(json.dumps([name, args, os.environ.get(os.environ["TARGET_VARIABLE"]), {key: value for key, value in os.environ.items() if key.startswith("EIGIN_")}]) + "\\n")
if name == os.environ.get("FAIL_COMMAND"):
    sys.exit(7)
if name == "git" and args[0] == "rev-parse":
    print("a" * 40)
if name == "docker":
    print(os.environ["CHECKS"])
'''
            for name in ("git", "docker", "buildkite-agent"):
                path = root / name
                path.write_text(command)
                path.chmod(0o755)
            env = {**os.environ, "PATH": f"{root}:{os.environ['PATH']}",
                   "COMMAND_LOG": str(root / "log"), "FAIL_COMMAND": failure, "CHECKS": checks,
                   "TARGET_VARIABLE": self.target_variable,
                   "BUILDKITE_PULL_REQUEST": pull_request,
                   "BUILDKITE_PULL_REQUEST_BASE_BRANCH": branch}
            result = subprocess.run(["bash", self.script],
                                    cwd=ROOT, env=env, capture_output=True)
            calls = [json.loads(line) for line in (root / "log").read_text().splitlines()]
            return result, calls

    def test_fetched_sha_reaches_selector_and_pipeline_upload(self):
        result, calls = self.upload()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(["git", ["fetch", "--no-tags", "origin", "refs/heads/main"], ""], [call[:3] for call in calls])
        docker = next(call for call in calls if call[0] == "docker")
        self.assertEqual(docker[2], "a" * 40)
        self.assertEqual(calls[-1][0], "buildkite-agent")

    def test_selector_failure_prevents_upload(self):
        result, calls = self.upload(failure="docker")
        self.assertEqual(result.returncode, 7)
        self.assertFalse(any(call[0] == "buildkite-agent" for call in calls))

    def test_upload_failure_fails_job(self):
        result, _ = self.upload(failure="buildkite-agent")
        self.assertEqual(result.returncode, 7)

    def test_fetch_failure_selects_all_instead_of_skipping(self):
        result, calls = self.upload(failure="git")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(next(call[2] for call in calls if call[0] == "docker"), "")

    def test_main_never_assumes_previous_commit_is_push_base(self):
        result, calls = self.upload(pull_request="false")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertFalse(any(call[0] == "git" for call in calls))
        self.assertFalse(any(call[0] == "docker" for call in calls))

    def test_upload_exposes_only_selected_suites(self):
        for checks in ('', 'versions', 'ci-tests ios', 'relay postgres sdk'):
            with self.subTest(checks=checks):
                result, calls = self.upload(checks=checks)
                self.assertEqual(result.returncode, 0, result.stderr)
                env = calls[-1][3]
                for name in ('versions', 'ci-tests', 'ios'):
                    self.assertEqual(env['EIGIN_' + name.upper().replace('-', '_')],
                                     'yes' if name in checks.split() else 'no')
                components = [n for n in checks.split() if n in ('relay', 'postgres', 'sdk')]
                self.assertEqual(env['EIGIN_COMPONENTS'].split(), components)
                self.assertEqual(env['EIGIN_LINUX'], 'yes' if components else 'no')
