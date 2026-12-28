"""Tests for ffmpeg_tests.py and for the FFmpeg versions its CI job pins.

    python -m unittest discover -s .github/scripts -p "test_*.py"
"""

import re
import sys
import unittest
from pathlib import Path

GITHUB = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(GITHUB / "scripts"))

from ffmpeg_tests import FFMPEG_REASONS, IGNORED, all_tests, not_passed, source_texts, tests_in  # noqa: E402

SOURCE = '''\
fn helper() -> PathBuf {
    crate::test_support::test_ffmpeg().unwrap()
}

#[test]
fn needs_nothing() {
    assert!(true);
}

/// Skips without one.
#[test]
fn skips_without_ffmpeg() {
    let Some(ffmpeg) = crate::test_support::test_ffmpeg() else {
        return;
    };
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs FFmpeg: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
async fn is_ignored_without_ffmpeg() {
    let ffmpeg = helper();
}

#[test]
#[ignore = "needs an NVIDIA GPU and an FFmpeg: DODSTUDIO_TEST_FFMPEG"]
fn needs_a_graphics_card_too() {
    let ffmpeg = crate::test_support::test_ffmpeg().unwrap();
}

mod tests {
    #[test]
    #[allow(
        clippy::unwrap_used
    )]
    fn attribute_on_several_lines() {}

    #[test]
    fn in_a_module() {
        let ffmpeg = test_ffmpeg();
    }
}
'''


class NamesTests(unittest.TestCase):
    def test_finds_the_tests_that_need_only_ffmpeg(self):
        self.assertEqual(tests_in(SOURCE), ["skips_without_ffmpeg", "is_ignored_without_ffmpeg", "in_a_module"])

    def test_every_ignored_ffmpeg_test_in_the_sources_is_found(self):
        reasons = [m["reason"] or "" for text in source_texts() for m in IGNORED.finditer(text)]
        ignored = sum(reason.startswith(FFMPEG_REASONS) for reason in reasons)
        self.assertGreater(ignored, 0)
        skipping = sum(len(re.findall(r"let Some\(ffmpeg\) = (?:crate::test_support::)?test_ffmpeg\(\) else", text))
                       for text in source_texts())
        self.assertGreater(skipping, 0)
        self.assertEqual(len(all_tests()), ignored + skipping)

    def test_no_two_ffmpeg_tests_share_a_name(self):
        # The job checks them by name, so one of the two could go missing.
        self.assertEqual(len(all_tests()), len(set(all_tests())))


class LogTests(unittest.TestCase):
    LOG = "test a::tests::first ... ok\r\ntest a::second ... ignored, needs FFmpeg\ntest b::third ... FAILED\n"

    def test_a_test_that_did_not_run_or_pass_is_named(self):
        self.assertEqual(not_passed(["first"], self.LOG), [])
        self.assertEqual(not_passed(["first", "second", "third", "gone"], self.LOG), ["second", "third", "gone"])


class PinTests(unittest.TestCase):
    def test_every_version_ci_tests_has_a_list_of_packages_pinned_by_checksum(self):
        ci = (GITHUB / "workflows" / "ci.yml").read_text(encoding="utf-8")
        versions = re.search(r"ffmpeg: \[(.*)\]", ci)[1].replace('"', "").split(", ")
        self.assertEqual(sorted(versions), sorted(path.stem for path in (GITHUB / "ffmpeg").glob("*.txt")))
        for version in versions:
            with self.subTest(ffmpeg=version):
                text = (GITHUB / "ffmpeg" / f"{version}.txt").read_text(encoding="utf-8")
                lines = [line for line in text.splitlines() if not line.startswith("#")]
                # conda checks a package's checksum only in a list that starts so.
                self.assertEqual(lines[0], "@EXPLICIT")
                for line in lines[1:]:
                    self.assertRegex(line, r"^https://conda\.anaconda\.org/conda-forge/(win-64|noarch)/\S+#[0-9a-f]{64}$")
                self.assertRegex(text, rf"/ffmpeg-{re.escape(version)}\.\d+-gpl_")


if __name__ == "__main__":
    unittest.main()
