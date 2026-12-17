"""Exercise simulator execution and local recipe behavior."""

import contextlib
import importlib.util
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import Mock, patch

SCRIPTS = Path(__file__).parents[1] / "scripts"
sys.path.insert(0, str(SCRIPTS))


def load(name, filename):
    spec = importlib.util.spec_from_file_location(name, SCRIPTS / filename)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


runner = load("ios_runner", "test-ios.py")
selector = load("ios_selector", "select-ios-tests.py")


class RecipeTests(unittest.TestCase):
    def test_actual_recipe_preserves_caller_destination_and_adhoc_ci_failure(self):
        recipe = SCRIPTS.parents[1] / "justfile"
        for ci, exit_code, verbose in [(True, 65, "true"), (True, 65, "false")]:
            with self.subTest(ci=ci, exit_code=exit_code, verbose=verbose), tempfile.TemporaryDirectory() as temp:
                root = Path(temp)
                (root / "justfile").write_text(recipe.read_text())
                cargo = root / "cargo"
                cargo.write_text(f"#!{sys.executable}\n" + """import json, os, sys
with open(os.environ["CARGO_CAPTURE"], "a") as log:
    log.write(json.dumps(sys.argv[1:]) + "\\n")
if "exec" in sys.argv:
    command = sys.argv[sys.argv.index("xcodebuild"):]
    os.execvp(command[0], command)
""")
                xcode = root / "xcodebuild"
                xcode.write_text(f"#!{sys.executable}\n" + """import json, os, sys
with open(os.environ["XCODE_CAPTURE"], "w") as log:
    json.dump(sys.argv[1:], log)
sys.exit(int(os.environ["XCODE_EXIT"]))
""")
                cargo.chmod(0o755)
                xcode.chmod(0o755)
                env = {key: value for key, value in os.environ.items() if not key.startswith("IOS_TEST_")}
                env.update(PATH=f"{root}:{env['PATH']}", CARGO_CAPTURE=str(root / "cargo.jsonl"),
                           XCODE_CAPTURE=str(root / "xcode.json"), XCODE_EXIT=str(exit_code))
                if ci:
                    env.update(IOS_TEST_JOBS="3", IOS_TEST_DESTINATION="platform=iOS Simulator,id=ci-device",
                               IOS_TEST_RESULT_BUNDLE=str(root / "results with spaces.xcresult"),
                               IOS_TEST_AD_HOC_SIGNING="true", IOS_TEST_PACKAGES=str(root / "packages"),
                               IOS_TEST_DERIVED_DATA=str(root / "build data"))
                result = subprocess.run(["just", "test", "ios", "--verbose"] if verbose == "true"
                                        else ["just", "test", "ios"], cwd=root, env=env,
                                        capture_output=True, text=True)
                self.assertEqual(result.returncode, exit_code, result.stderr)
                args = json.loads((root / "xcode.json").read_text())
                self.assertEqual(args[args.index("-jobs") + 1], "3")
                self.assertEqual(args[args.index("-scheme") + 1], "EiginDev")
                self.assertIn("-onlyUsePackageVersionsFromResolvedFile", args)
                self.assertIn("-skip-testing:EiginTests/ProviderIntegrationTests", args)
                self.assertEqual(args[-1], "test")
                calls = [json.loads(line) for line in (root / "cargo.jsonl").read_text().splitlines()]
                self.assertTrue(any(call[-3:] == ["config", "export", "ios"] for call in calls))
                self.assertTrue(any(call[-2:] == ["generate", "ios"] for call in calls))
                if ci:
                    self.assertEqual(args[args.index("-destination") + 1], env["IOS_TEST_DESTINATION"])
                    self.assertEqual(args[args.index("-resultBundlePath") + 1], env["IOS_TEST_RESULT_BUNDLE"])
                    self.assertEqual(args[args.index("-clonedSourcePackagesDirPath") + 1], env["IOS_TEST_PACKAGES"])
                    self.assertEqual(args[args.index("-derivedDataPath") + 1], env["IOS_TEST_DERIVED_DATA"])
                    for setting in ["CODE_SIGNING_ALLOWED=YES", "CODE_SIGNING_REQUIRED=YES",
                                    "CODE_SIGN_IDENTITY=-", "CODE_SIGN_STYLE=Manual", "DEVELOPMENT_TEAM="]:
                        self.assertIn(setting, args)

    def test_generated_local_project_builds_only_the_test_host_without_regenerating(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "justfile").write_text((SCRIPTS.parents[1] / "justfile").read_text())
            for name, script in (("cargo", "exit 42"), ("xcodebuild", 'echo "$@"')):
                tool = root / name
                tool.write_text("#!/bin/sh\n" + script + "\n")
                tool.chmod(0o755)
            env = dict(os.environ, PATH=f"{root}:{os.environ['PATH']}", IOS_TEST_DESTINATION="simulator")
            with patch.object(runner, "run"), patch.object(runner, "prepare_xcode", return_value=root):
                project, command = runner.test_command(root, root, True)
            output = subprocess.check_output(command, cwd=project, env=env, text=True)
            self.assertIn("-scheme Eigin -destination simulator", output)
            self.assertNotIn("EiginDev", output)


class RunnerTests(unittest.TestCase):
    def test_installed_formatter_is_allowed_locally_and_pinned_on_hosted_macs(self):
        with patch.object(runner, "output", return_value="0.61.0"):
            runner.check_swiftformat(local=True)
            with self.assertRaisesRegex(RuntimeError, "found 0.61.0"):
                runner.check_swiftformat(local=False)
        with patch.object(runner, "output", return_value="0.64.8"):
            runner.check_swiftformat(local=False)

    def test_local_xcode_accepts_26_series_only(self):
        for version in ('26', '26.2', '26.3', '26.4.1', '25.9', '27.0'):
            output = f'Xcode {version}\nBuild version 17C529'
            with self.subTest(version=version), patch('ios_xcode.subprocess.check_output', return_value=output):
                if version.startswith('26'):
                    self.assertEqual(runner.select_xcode(local=True), output)
                else:
                    with self.assertRaisesRegex(ValueError, 'Select Xcode 26.x'):
                        runner.select_xcode(local=True)

    def test_runtime_selection_rejects_other_versions_and_unavailable(self):
        data = {"runtimes": [{"identifier": name, "isAvailable": True} for name in
                            (runner.RUNTIME, "com.apple.CoreSimulator.SimRuntime.watchOS-26-2")]}
        runner.validate_runtimes(data)
        data["runtimes"][0]["isAvailable"] = False
        with self.assertRaises(RuntimeError):
            runner.validate_runtimes(data)

    def test_xcode_skips_broken_and_rc_installations(self):
        versions = [subprocess.CalledProcessError(1, "xcodebuild"),
                    "Xcode 26.2\nBuild version 17C48", "Xcode 26.2\nBuild version 17C52"]
        apps = [Path(f"/Applications/Xcode-{n}.app") for n in range(3)]
        with patch.object(Path, "glob", return_value=apps), \
                patch.object(subprocess, "check_output", side_effect=versions), \
                patch.dict(os.environ, {}, clear=False), contextlib.redirect_stdout(io.StringIO()):
            runner.select_xcode()
            self.assertEqual(os.environ["DEVELOPER_DIR"], str(apps[2] / "Contents/Developer"))

    def test_suite_exit_status_reports_and_cleanup(self):
        for local, exit_code in ((False, 0), (False, 65), (True, 0)):
            with self.subTest(local=local, exit_code=exit_code), tempfile.TemporaryDirectory() as temp:
                previous = Path.cwd()
                os.chdir(temp)
                try:
                    state = Path(temp) / "cache/swift-packages/workspace-state.json"
                    state.parent.mkdir(parents=True)
                    state.write_text("cached graph")
                    process = Mock(stdout=iter(["test output\n"]))
                    process.wait.return_value = exit_code

                    def start_tests(*args, **kwargs):
                        self.assertFalse(state.exists())
                        return process

                    runtimes = {"runtimes": [{"identifier": name, "isAvailable": True} for name in
                                            (runner.RUNTIME, "com.apple.CoreSimulator.SimRuntime.watchOS-26-2")]}
                    with patch.dict(os.environ, {"IOS_CACHE_DIR": str(Path(temp) / "cache")}), \
                            patch.object(runner, "select_xcode"), patch.object(runner, "install_tools"), \
                            patch.object(runner, "prepare", return_value=Path(temp)) as prepare, \
                            patch.object(runner, "output", side_effect=[json.dumps(runtimes), "Xcode", "rustc", "device-id"]), \
                            patch.object(subprocess, "Popen", side_effect=start_tests) as command, \
                            patch.object(subprocess, "run") as cleanup, \
                            patch.object(runner, "reports") as reports, \
                            contextlib.redirect_stdout(io.StringIO()):
                        self.assertEqual(runner.main(local_xcode=local), exit_code)
                        prepare.assert_called_once_with(Path.cwd(), Path(temp) / "cache")
                        self.assertEqual(os.environ["EIGIN_CI_SIMULATOR_ONLY"], "1" if local else "0")
                        command.assert_called_once()
                        if local:
                            cleanup.assert_any_call(("just", "_generate-project", "ios"), cwd=Path(temp), check=True)
                            self.assertEqual(command.call_args.args[0], ["just", "_test-ios-generated", "production", "true"])
                            self.assertEqual(command.call_args.kwargs["cwd"], Path(temp) / "cache/xcode")
                        else:
                            self.assertEqual(command.call_args.args[0], ["just", "test", "ios", "--verbose"])
                        self.assertEqual(os.environ["CARGO_INCREMENTAL"], "0")
                        self.assertEqual(os.environ["IOS_TEST_AD_HOC_SIGNING"], "true")
                        self.assertIn("id=device-id", os.environ["IOS_TEST_DESTINATION"])
                        self.assertEqual(os.environ["IOS_TEST_DERIVED_DATA"], str(Path(temp) / "cache/DerivedData"))
                        self.assertFalse(Path(os.environ["IOS_TEST_RESULT_BUNDLE"]).is_relative_to(Path(temp) / "cache"))
                        reports.assert_called_once()
                        cleanup.assert_any_call(("npm", "ci", "--ignore-scripts", "--no-audit", "--no-fund"), cwd=Path(temp), check=True)
                        cleanup.assert_called_with(["xcrun", "simctl", "delete", "device-id"], check=False)
                        self.assertEqual(Path("logs/ios-ci/test.log").read_text(), "test output\n")
                finally:
                    os.chdir(previous)

    def test_raw_result_retained_if_summary_fails(self):
        with tempfile.TemporaryDirectory() as temp:
            directory = Path(temp)
            bundle = directory / "input.xcresult"
            bundle.mkdir()
            (bundle / "data").write_text("raw result")
            with patch.object(runner, "output", side_effect=RuntimeError("summary failed")):
                with self.assertRaises(RuntimeError):
                    runner.reports(bundle, directory)
            self.assertTrue((directory / "tests.xcresult.tar.gz").exists())

    def test_main_and_mr_cache_isolation(self):
        main = selector.pipeline("main")["steps"][0]
        mr = selector.pipeline("feature/tests")["steps"][-1]
        self.assertNotEqual(main["cache"]["name"], mr["cache"]["name"])
        for job in (main, mr):
            self.assertEqual(job["agents"], {"queue": "macos-medium"})
            self.assertNotIn("secrets", job)
            self.assertEqual(job["concurrency"], 1)
            self.assertEqual(job["timeout_in_minutes"], 60)


if __name__ == "__main__":
    unittest.main()
