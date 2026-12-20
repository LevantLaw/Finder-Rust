import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from finder_rust_tools import bundle, dmg  # noqa: E402


class DmgTests(unittest.TestCase):
    def test_dmg_retries_only_when_busy(self):
        calls = []
        results = [
            type("R", (), {"returncode": 1, "stdout": "", "stderr": "Resource busy"})(),
            type("R", (), {"returncode": 0, "stdout": "", "stderr": ""})(),
        ]

        def fake_run(command, capture_output, text):
            calls.append(command)
            return results.pop(0)

        sleeps = []
        code = dmg.create_dmg("src", "out.dmg", run=fake_run, sleep=sleeps.append)
        self.assertEqual(code, 0)
        self.assertEqual(len(calls), 2)
        self.assertEqual(sleeps, [3])


class BundleTests(unittest.TestCase):
    def test_helper_sources_exist(self):
        self.assertEqual(bundle.HELPERS, {"ShellBridge": "ShellBridge.swift", "DeliveryMenuBar": "DeliveryMenuBar.swift"})
        for source in bundle.HELPERS.values():
            self.assertTrue((bundle.helper_sources_dir() / source).is_file(), source)

    def test_helpers_output_in_desktop_resources(self):
        self.assertEqual(
            bundle.helpers_output_dir(),
            Path(__file__).resolve().parents[2] / "app" / "resources" / "bridges",
        )

    def test_package_app_runs_helpers_then_cargo_packager(self):
        calls = []

        def fake_run(command, cwd=None):
            calls.append((command, cwd))
            return type("R", (), {"returncode": 0, "stdout": "", "stderr": ""})()

        code = bundle.package_app(run=fake_run)
        self.assertEqual(code, 0)
        self.assertEqual([command[0] for command, _ in calls], ["swiftc", "swiftc", "cargo"])
        self.assertEqual(
            calls[-1],
            (
                ["cargo", "packager", "--release", "-p", "finder-desktop", "--formats", "app,dmg"],
                bundle.REPO_ROOT,
            ),
        )


if __name__ == "__main__":
    unittest.main()
