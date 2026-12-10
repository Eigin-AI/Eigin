"""Exercise MR selection and required approval with real comparison history."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'scripts'))
from ci_selection import selected

SCRIPT = Path(__file__).resolve().parents[1] / 'scripts/plan-mr.py'


class SelectionTests(unittest.TestCase):
    def test_shared_inputs_require_tests(self):
        for path in ("src/eigin_ios/App.swift", "src/eigin_sdk/Cargo.lock", "design/prompts/a",
                     "design/tokens.json", "config/default.toml", "tools/src/main.rs",
                     ".buildkite/pipeline.yml", ".cargo/config.toml", "justfile", ".env.example",
                     "Cargo.lock", "rust-toolchain.toml"):
            with self.subTest(path=path):
                self.assertIn('ios', selected({path}))

    def run_selector(self, directory, **context):
        result = subprocess.run([sys.executable, str(SCRIPT)], cwd=directory,
                                env={**os.environ, "BUILDKITE_BRANCH": "feature/test",
                                     "BUILDKITE_PULL_REQUEST": "12", "MR_DIFF_TARGET": "",
                                     "BUILDKITE_COMMIT": "", **context},
                                capture_output=True, text=True, check=True)
        return set(result.stdout.split()), result.stderr

    def test_missing_invalid_or_unavailable_comparison_requires_tests(self):
        with tempfile.TemporaryDirectory() as directory:
            for context in ({}, {"MR_DIFF_TARGET": "--bad"},
                            {"MR_DIFF_TARGET": "a" * 40, "BUILDKITE_COMMIT": "b" * 40}):
                pipeline, log = self.run_selector(directory, **context)
                self.assertIn("ios", pipeline)
                self.assertIn("comparison unavailable", log)

    def test_full_mr_diff_keeps_earlier_ios_deletion_after_docs_push(self):
        with tempfile.TemporaryDirectory() as directory:
            def git(*args):
                return subprocess.check_output(["git", "-C", directory, *args],
                                               stderr=subprocess.DEVNULL).decode().strip()

            git("init")
            git("config", "user.email", "ci@example.test")
            git("config", "user.name", "CI")
            root = Path(directory)
            source = root / "src/eigin_ios/space\nname.swift"
            source.parent.mkdir(parents=True)
            source.write_text("source")
            git("add", ".")
            git("commit", "-m", "base")
            base = git("rev-parse", "HEAD")
            source.unlink()
            git("add", ".")
            git("commit", "-m", "delete iOS source")
            (root / "README.md").write_text("docs")
            git("add", ".")
            git("commit", "-m", "docs follow-up")
            pipeline, _ = self.run_selector(directory, MR_DIFF_TARGET=base,
                                            BUILDKITE_COMMIT=git("rev-parse", "HEAD"))
            self.assertIn("ios", pipeline)
            pipeline, _ = self.run_selector(directory, MR_DIFF_TARGET=base, BUILDKITE_COMMIT=base)
            self.assertNotIn("ios", pipeline)


if __name__ == "__main__":
    unittest.main()
