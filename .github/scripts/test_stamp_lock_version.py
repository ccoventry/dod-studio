"""stamp_lock_version.py stamps one package's version into Cargo.lock and
nothing else, so the stamped release still builds with `--locked` (#2158).

    python -m unittest discover -s .github/scripts -p "test_*.py"
"""

import re
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from stamp_lock_version import stamp  # noqa: E402

REPO = Path(__file__).resolve().parent.parent.parent
LOCK = (REPO / "Cargo.lock").read_text(encoding="utf-8")


class StampTests(unittest.TestCase):
    def test_only_the_named_packages_version_line_changes(self):
        new = stamp(LOCK, "desktop-studio", "0.11.0-42")
        changed = [(a, b) for a, b in zip(LOCK.split("\n"), new.split("\n")) if a != b]
        self.assertEqual(len(changed), 1, changed)
        self.assertEqual(changed[0][1], 'version = "0.11.0-42"')
        self.assertIn('name = "desktop-studio"\nversion = "0.11.0-42"\n', new)

    def test_a_package_named_like_another_is_left_alone(self):
        # `native` must not match `native-tls` or anything else that starts with it.
        text = '[[package]]\nname = "native-tls"\nversion = "0.2.0"\n\n[[package]]\nname = "native"\nversion = "0.10.0"\n'
        new = stamp(text, "native", "1.0.0")
        self.assertIn('name = "native-tls"\nversion = "0.2.0"', new)
        self.assertIn('name = "native"\nversion = "1.0.0"', new)

    def test_a_missing_or_repeated_package_is_refused(self):
        with self.assertRaises(ValueError):
            stamp(LOCK, "no-such-crate", "1.0.0")
        twice = '[[package]]\nname = "a"\nversion = "1.0.0"\n\n[[package]]\nname = "a"\nversion = "2.0.0"\n'
        with self.assertRaises(ValueError):
            stamp(twice, "a", "3.0.0")

    def test_crlf_line_endings_are_kept(self):
        text = '[[package]]\r\nname = "desktop-studio"\r\nversion = "0.2.0"\r\n'
        self.assertEqual(stamp(text, "desktop-studio", "0.3.0"), text.replace("0.2.0", "0.3.0"))


class WorkflowTests(unittest.TestCase):
    """Each release workflow stamps the lock with the version it stamps the
    manifest with, and proves the lock matches before the publishing build."""

    def test_each_release_stamps_the_lock_and_checks_it_before_building(self):
        for name, var in (("release_stable.yml", "RELEASE_VERSION"),
                          ("release_experimental.yml", "EXPERIMENTAL_VERSION")):
            text = (REPO / ".github" / "workflows" / name).read_text(encoding="utf-8")
            with self.subTest(workflow=name):
                stamp_at = re.search(r'stamp_lock_version\.py"? --package desktop-studio', text).start()
                self.assertRegex(text[stamp_at:stamp_at + 200], rf'--version "\${var}"')
                check_at = text.index("cargo fetch --locked")
                build_at = text.index("uses: tauri-apps/tauri-action@")
                self.assertLess(text.index("sed -i"), stamp_at)
                self.assertLess(stamp_at, check_at)
                self.assertLess(check_at, build_at)


if __name__ == "__main__":
    unittest.main()
