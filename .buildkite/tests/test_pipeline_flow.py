"""Exercise scheduling contracts from the checked-in Buildkite pipeline."""

from pathlib import Path
from types import SimpleNamespace
import re
import unittest

import yaml

PIPELINE = Path(__file__).parents[1] / "pipeline.yml"


def selected_steps(branch, source, mr=None, fork=False, flags=None):
    """Evaluate the pipeline's Buildkite conditions for one provider event."""
    repository = "https://code.eigin.ai/dev/eigin.git"
    build = SimpleNamespace(branch=branch, source=source,
                            pull_request=SimpleNamespace(id=str(mr) if mr is not None else None, repository="https://example.com/fork.git" if fork else repository))
    context = {"build": build, "pipeline": SimpleNamespace(repository=repository), "null": None}
    rendered = re.sub(r'\$\{(EIGIN_\w+):-([^}]+)}', lambda m: (flags or {}).get(m[1], m[2]), PIPELINE.read_text())
    steps = yaml.safe_load(rendered)["steps"]
    selected = {}
    for step in steps:
        condition = step.get("if", "True").replace("&&", " and ").replace("||", " or ")
        if eval(condition, {"__builtins__": {}}, context):
            selected[step["key"]] = step
    return selected


def ready(steps, passed):
    """Return eligible steps; conditionally excluded dependencies are skipped."""
    eligible = set()
    for key, step in steps.items():
        dependencies = step.get("depends_on", [])
        if isinstance(dependencies, str):
            dependencies = [dependencies]
        if key not in passed and (set(dependencies) & steps.keys()) <= passed:
            eligible.add(key)
    return eligible


class PipelineFlowTests(unittest.TestCase):
    def test_main_docs_complete_while_application_tests_wait(self):
        steps = selected_steps("main", "webhook")
        self.assertEqual(ready(steps, set()), {"versions", "ci-tests"})
        checks = {"versions", "ci-tests"}
        self.assertEqual(ready(steps, checks), {"docs-publish", "main-test-approval"})
        self.assertIn("input", steps["main-test-approval"])
        self.assertEqual(ready(steps, checks | {"docs-publish"}), {"main-test-approval"})
        self.assertEqual(ready(steps, checks | {"docs-publish", "main-test-approval"}),
                         {"linux-select", "ios-select"})

    def test_provider_gate_precedes_repository_upload(self):
        steps = yaml.safe_load(PIPELINE.with_name("bootstrap.yml").read_text())["steps"]
        gate, upload = steps
        self.assertIn("block", gate)
        self.assertEqual(gate["blocked_state"], "running")
        self.assertNotIn("agents", gate)
        self.assertTrue(gate["allowed_teams"])
        self.assertEqual(gate["if"], "build.pull_request.id != null && build.pull_request.repository == pipeline.repository")
        self.assertEqual(upload["depends_on"], gate["key"])
        mr_steps = selected_steps("feature/test", "webhook", mr=1)
        self.assertEqual(ready({**mr_steps, gate["key"]: gate}, set()), {gate["key"]})

    def test_mr_suites_can_start_together_after_approval(self):
        steps = selected_steps("feature/tests", "webhook", mr=12)
        self.assertEqual(ready(steps, set()), {"versions", "ci-tests", "linux-select", "ios-select", "cla"})
        self.assertFalse(any("input" in step or "block" in step for step in steps.values()))
        self.assertNotIn("docs-publish", steps)

    def test_docs_only_mr_runs_only_cla_after_the_gate(self):
        flags = dict.fromkeys(('EIGIN_VERSIONS', 'EIGIN_CI_TESTS', 'EIGIN_LINUX', 'EIGIN_IOS'), 'no')
        self.assertEqual(set(selected_steps('feature/docs', 'webhook', mr=12, flags=flags)), {'cla'})

    def test_forks_do_not_schedule_application_tests(self):
        steps = selected_steps("feature/tests", "webhook", mr=12, fork=True)
        self.assertEqual(set(steps), {"ci-tests"})

    def test_non_mr_branches_do_not_schedule_ios(self):
        for source in ("ui", "webhook", "schedule"):
            with self.subTest(source=source):
                steps = selected_steps("feature/tests", source)
                self.assertNotIn("ios-select", steps)
                self.assertNotIn("ios-tests", steps)


if __name__ == "__main__":
    unittest.main()
