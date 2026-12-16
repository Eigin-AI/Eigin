"""Exercise the app's package resolution hook with XcodeGen."""

from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

import yaml

APP = Path(__file__).resolve().parents[2] / "src/eigin_ios"


@unittest.skipUnless(shutil.which("xcodegen") and shutil.which("plutil"), "Requires XcodeGen and plutil")
class ResolutionTests(unittest.TestCase):
    def test_generation_restores_the_app_lockfile_and_requires_its_source(self):
        project = yaml.safe_load((APP / "project.yml").read_text())
        spec = {"name": project["name"], "options": project["options"],
                "targets": {"App": {"type": "application", "platform": "iOS"}}}
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "project.yml").write_text(yaml.safe_dump(spec))
            source = root / "Package.resolved"
            source.write_bytes((APP / "Package.resolved").read_bytes())
            generated = root / "Eigin-iOS.xcodeproj/project.xcworkspace/xcshareddata/swiftpm/Package.resolved"
            for scenario in ("clean", "stale"):
                with self.subTest(scenario=scenario):
                    if scenario == "stale":
                        generated.write_text("old resolution")
                    subprocess.run(["xcodegen", "generate"], cwd=root, check=True)
                    self.assertEqual(generated.read_bytes(), source.read_bytes())

            source.unlink()
            result = subprocess.run(["xcodegen", "generate"], cwd=root, capture_output=True, text=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("Package.resolved", result.stdout + result.stderr)
