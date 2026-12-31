"""Tests for release_notes.py's parsing and grouping. No network, no git.

    python -m unittest discover -s .github/scripts -p "test_*.py"
"""

import contextlib
import io
import os
import subprocess
import sys
import tempfile
import unittest
from unittest import mock
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from release_notes import (  # noqa: E402
    MAX_BODY_CHARS,
    PullRequest,
    apply_supersedes,
    classify,
    extract_release_note,
    extract_superseded,
    find_pr_numbers,
    fit,
    group_notes,
    is_ancestor,
    parse_previous_experimental,
    pick_previous_tag,
    render,
    summary_version,
)

TEMPLATE_UNFILLED = """<!--
Release note: one plain-language line for players, or "none" for internal work.
-->
Release note: <one plain-language line for players, or "none">

## Summary
"""


class ExtractReleaseNote(unittest.TestCase):
    def test_plain_line(self):
        body = "Release note: Fixed: The game no longer crashes on the first frame.\n\n## Cause\n..."
        self.assertEqual(
            extract_release_note(body), "Fixed: The game no longer crashes on the first frame."
        )

    def test_case_insensitive_and_crlf(self):
        self.assertEqual(extract_release_note("intro\r\nRELEASE NOTE:  New: Split demos\r\n"), "New: Split demos")

    def test_bold_and_bullet_forms(self):
        self.assertEqual(extract_release_note("**Release note:** Faster scans"), "Faster scans")
        self.assertEqual(extract_release_note("**Release note**: Faster scans"), "Faster scans")
        self.assertEqual(extract_release_note("- Release notes: Faster scans"), "Faster scans")

    def test_first_match_wins(self):
        body = "Release note: first\nRelease note: second"
        self.assertEqual(extract_release_note(body), "first")

    def test_none_and_empty_are_skipped(self):
        for value in ("none", "None.", "NONE", "n/a", "", "   ", "`none`"):
            with self.subTest(value=value):
                self.assertIsNone(extract_release_note(f"Release note: {value}\nmore"))

    def test_none_with_its_reason_in_brackets_is_skipped(self):
        for value in (
            "none (the unfinished new look, off by default)",
            "none (part of the new look (#1111))",
            "None (docs only).",
            "`none (tests)`",
            "`none` (tests)",
            "**none** (tests)",
            "**none (tests)**",
            "none\u00a0(tests)",
        ):
            with self.subTest(value=value):
                self.assertIsNone(extract_release_note(f"Release note: {value}"))
        self.assertEqual(classify("Changed: none (tests)"), ("Changed", ""))

    def test_a_note_that_starts_with_none_counts(self):
        for value in (
            "None of the demos are scanned twice (faster)",
            "none (or few) of the clips flicker",
            "none (or few) of the clips flicker (faster)",
        ):
            with self.subTest(value=value):
                self.assertEqual(extract_release_note(f"Release note: {value}"), value)

    def test_unfilled_template_is_skipped(self):
        self.assertIsNone(extract_release_note(TEMPLATE_UNFILLED))

    def test_repo_pr_template_unfilled_is_skipped(self):
        template = Path(__file__).resolve().parent.parent / "pull_request_template.md"
        body = template.read_text(encoding="utf-8")
        self.assertIsNone(extract_release_note(body))
        filled = body.replace('<one plain-language line for players, or "none">', "New: Split demos")
        self.assertEqual(extract_release_note(filled), "New: Split demos")

    def test_comment_is_ignored_but_filled_line_counts(self):
        body = TEMPLATE_UNFILLED.replace(
            'Release note: <one plain-language line for players, or "none">',
            "Release note: Changed: Settings open faster",
        )
        self.assertEqual(extract_release_note(body), "Changed: Settings open faster")

    def test_missing_line_or_body(self):
        self.assertIsNone(extract_release_note(None))
        self.assertIsNone(extract_release_note(""))
        self.assertIsNone(extract_release_note("## Summary\nNo note here."))

    def test_mid_line_mention_and_no_colon_do_not_count(self):
        self.assertIsNone(extract_release_note("Adds a release note: section to the template"))
        self.assertIsNone(extract_release_note("Release notes are built by a script"))


class Classify(unittest.TestCase):
    def test_prefixes(self):
        self.assertEqual(classify("New: Highlights tab"), ("New", "Highlights tab"))
        self.assertEqual(classify("fixed: crash on exit"), ("Fixed", "crash on exit"))
        self.assertEqual(classify("Changed:Default FOV is 90"), ("Changed", "Default FOV is 90"))

    def test_default_is_changed(self):
        self.assertEqual(classify("Default FOV is 90"), ("Changed", "Default FOV is 90"))

    def test_labels_imply_group(self):
        self.assertEqual(classify("Crash on exit", ["bug"]), ("Fixed", "Crash on exit"))
        self.assertEqual(classify("Highlights tab", ["Enhancement"]), ("New", "Highlights tab"))

    def test_prefix_beats_label(self):
        self.assertEqual(classify("Changed: Crash dialog wording", ["bug"]), ("Changed", "Crash dialog wording"))


class Grouping(unittest.TestCase):
    def test_groups_sorted_and_skips(self):
        prs = [
            PullRequest(12, "b", "Release note: Fixed: B"),
            PullRequest(3, "a", "Release note: New: A"),
            PullRequest(7, "c", "Release note: none"),
            PullRequest(9, "d", "no note at all"),
            PullRequest(5, "e", "Release note: E", ["bug"]),
            PullRequest(4, "f", "Release note: F"),
        ]
        groups = group_notes(prs)
        self.assertEqual(groups["New"], [("A", 3)])
        self.assertEqual(groups["Fixed"], [("E", 5), ("B", 12)])
        self.assertEqual(groups["Changed"], [("F", 4)])

    def test_render(self):
        prs = [
            PullRequest(2, "Fix <crash>", "Release note: Fixed: No crash"),
            PullRequest(1, "Internal refactor", "Release note: none"),
        ]
        text = render(prs, "o/r", "v0.1.4", "abc123", summary="Big release.\n", header="Built from abc.")
        self.assertTrue(text.startswith("Built from abc.\n\n## What's new\n\nBig release.\n"))
        self.assertIn("## Fixed\n\n- No crash (#2)\n", text)
        self.assertNotIn("## New", text)
        self.assertNotIn("## Changed", text)
        self.assertIn("<details><summary>All 2 pull requests</summary>", text)
        self.assertLess(text.index("Internal refactor (#1)"), text.index("Fix &lt;crash&gt; (#2)"))
        self.assertIn("https://github.com/o/r/compare/v0.1.4...abc123", text)

    def test_render_without_notes(self):
        text = render([PullRequest(1, "x")], "o/r", "v0.1.4", "abc")
        self.assertIn("No release notes were written", text)
        self.assertNotIn("What's new", text)


class ExtractSuperseded(unittest.TestCase):
    def test_forms(self):
        cases = {
            "Supersedes release note: #710, #731": [710, 731],
            "Supersedes release notes: 710 731": [710, 731],
            "supersedes RELEASE NOTE:#710,731": [710, 731],
            "**Supersedes release note:** #710 and #731": [710, 731],
            "**Supersedes release notes**: #710": [710],
            "- Supersedes release note: `#710`, #731.": [710, 731],
            "Supersedes release note: #710, #710": [710],
        }
        for line, expected in cases.items():
            with self.subTest(line=line):
                self.assertEqual(extract_superseded(f"Release note: x\n{line}\r\nmore"), expected)

    def test_several_lines_add_up(self):
        body = "Supersedes release note: #1\nSupersedes release note: #2, #1"
        self.assertEqual(extract_superseded(body), [1, 2])

    def test_absent_comment_and_mid_line(self):
        self.assertEqual(extract_superseded(None), [])
        self.assertEqual(extract_superseded("Release note: Supersedes release note: #5"), [])
        self.assertEqual(extract_superseded("<!--\nSupersedes release note: #5\n-->"), [])
        self.assertEqual(extract_superseded("This supersedes release note: #5"), [])

    def test_does_not_count_as_the_release_note(self):
        body = "Supersedes release note: #5\nRelease note: New: Ds names"
        self.assertEqual(extract_release_note(body), "New: Ds names")

    def test_repo_pr_template_hint_is_not_a_line(self):
        template = Path(__file__).resolve().parent.parent / "pull_request_template.md"
        self.assertEqual(extract_superseded(template.read_text(encoding="utf-8")), [])


class Supersedes(unittest.TestCase):
    def numbers(self, prs):
        return [pr.number for pr in prs]

    def test_drops_superseded_in_range_and_logs_it(self):
        prs = [
            PullRequest(710, "old", "Release note: New: dodstudio_spec_x"),
            PullRequest(731, "older", "Release note: New: dodstudio_hud_y"),
            PullRequest(800, "other", "Release note: Fixed: Z"),
            PullRequest(1013, "rename", "Release note: Changed: Commands are ds_*\nSupersedes release note: #710, #731"),
        ]
        kept, log = apply_supersedes(prs)
        self.assertEqual(self.numbers(kept), [800, 1013])
        self.assertIn("#710 dropped: superseded by #1013", log)
        self.assertIn("#731 dropped: superseded by #1013", log)
        groups = group_notes(kept)
        self.assertEqual(groups["Changed"], [("Commands are ds_*", 1013)])
        self.assertEqual(groups["New"], [])
        text = render(kept, "o/r", "v0.1.4", "abc")
        self.assertNotIn("dodstudio_", text)
        self.assertIn("All 2 pull requests", text)

    def test_out_of_range_is_ignored_with_a_notice(self):
        prs = [PullRequest(1013, "rename", "Release note: X\nSupersedes release note: #600, #710"),
               PullRequest(710, "old", "Release note: Y")]
        kept, log = apply_supersedes(prs)
        self.assertEqual(self.numbers(kept), [1013])
        notices = [line for line in log if line.startswith("notice:")]
        self.assertEqual(len(notices), 1)
        self.assertIn("#600", notices[0])
        self.assertIn("cannot be dropped", notices[0])

    def test_chain_keeps_only_the_head(self):
        prs = [
            PullRequest(1, "c", "Release note: C"),
            PullRequest(2, "b", "Release note: B\nSupersedes release note: #1"),
            PullRequest(3, "a", "Release note: A\nSupersedes release note: #2"),
        ]
        kept, log = apply_supersedes(prs)
        self.assertEqual(self.numbers(kept), [3])
        self.assertEqual(group_notes(kept)["Changed"], [("A", 3)])
        self.assertIn("#1 dropped: superseded by #2 (in turn superseded by #3)", log)
        self.assertIn("#2 dropped: superseded by #3", log)
        self.assertFalse(any(line.startswith("warning:") for line in log))

    def test_superseder_without_a_note_warns_and_still_drops(self):
        for own in ("Release note: none", "Release note: Changed: none", "no note line at all"):
            with self.subTest(own=own):
                prs = [
                    PullRequest(5, "old", "Release note: New: Old thing"),
                    PullRequest(6, "internal", "Release note: none"),
                    PullRequest(7, "internal too", "Release note: Changed: none"),
                    PullRequest(9, "remove", f"{own}\nSupersedes release note: #5 #6 #7"),
                ]
                kept, log = apply_supersedes(prs)
                self.assertEqual(self.numbers(kept), [9])
                warnings = [line for line in log if line.startswith("warning:")]
                self.assertEqual(len(warnings), 1)
                # Only #5 had a note to lose.
                self.assertIn("#9 supersedes #5 but has no release note", warnings[0])

    def test_superseded_pr_leaves_the_full_list_too(self):
        prs = [PullRequest(5, "Old title"), PullRequest(9, "New title", "Supersedes release note: #5")]
        kept, _ = apply_supersedes(prs)
        text = render(kept, "o/r", "v0.1.4", "abc")
        self.assertNotIn("Old title", text)
        self.assertIn("New title (#9)", text)

    def test_cycle_keeps_the_latest(self):
        prs = [
            PullRequest(4, "a", "Release note: A\nSupersedes release note: #8"),
            PullRequest(8, "b", "Release note: B\nSupersedes release note: #4"),
        ]
        kept, log = apply_supersedes(prs)
        self.assertEqual(self.numbers(kept), [8])
        self.assertTrue(any("supersede each other" in line for line in log))

    def test_self_reference_and_no_lines_change_nothing(self):
        prs = [PullRequest(3, "a", "Release note: A\nSupersedes release note: #3"), PullRequest(4, "b")]
        kept, log = apply_supersedes(prs)
        self.assertEqual(self.numbers(kept), [3, 4])
        self.assertEqual(log, [])


class Ranges(unittest.TestCase):
    def test_find_pr_numbers(self):
        merges = [
            "Merge pull request #746 from ccoventry/fix/hook-crash-first-frame",
            "Merge remote-tracking branch 'origin/dev' into feat/x",
            "Merge branch 'dev' into feat/keep-game-behind",
            "Merge pull request #12 from someone/dev",
        ]
        first_parent = ["Add split button (#700)", "Fix typo in docs", "Mention #5 in passing"]
        self.assertEqual(find_pr_numbers(merges, first_parent), [12, 700, 746])

    def test_pick_previous_tag(self):
        tags = ["v0.1.3", "v0.1.4", "experimental-latest", "v0.1.10-rc", "v0.1.2", "v0.0.9"]
        self.assertEqual(pick_previous_tag(tags), "v0.1.4")
        self.assertEqual(pick_previous_tag(tags, before="0.1.4"), "v0.1.3")
        self.assertEqual(pick_previous_tag(tags, before="0.2.0"), "v0.1.4")
        self.assertEqual(pick_previous_tag(["v0.1.9", "v0.1.10"]), "v0.1.10")
        self.assertIsNone(pick_previous_tag(["experimental-latest"]))

    def test_summary_version(self):
        self.assertEqual(summary_version("0.2.0-57"), "0.2.0")
        self.assertEqual(summary_version("v0.2.0"), "0.2.0")
        self.assertEqual(summary_version("0.2.0"), "0.2.0")
        self.assertIsNone(summary_version(""))
        self.assertIsNone(summary_version(None))


class SinceExperimental(unittest.TestCase):
    SHA = "f34b36d3747321fc8dfdad040c68ce1c0ab94031"

    def test_previous_build_found(self):
        body = "On-demand experimental build from `dev`. Built from commit " + self.SHA + ".\n\n## New"
        self.assertEqual(
            parse_previous_experimental("DoD Studio 0.2.1-15 (experimental)", body),
            ("0.2.1-15", self.SHA),
        )

    def test_no_previous_build(self):
        self.assertIsNone(parse_previous_experimental(None, None))
        self.assertIsNone(parse_previous_experimental("", ""))
        # An older body without the commit line, or a name without a build number.
        self.assertIsNone(parse_previous_experimental("DoD Studio 0.2.1-15 (experimental)", "## New"))
        self.assertIsNone(parse_previous_experimental("DoD Studio (experimental)", "Built from commit " + self.SHA))

    def test_ancestor_check(self):
        with tempfile.TemporaryDirectory() as tmp:
            def git_in(*args):
                return subprocess.run(
                    ["git", "-C", tmp, "-c", "user.name=t", "-c", "user.email=t@example.com", *args],
                    capture_output=True, text=True, check=True,
                ).stdout.strip()

            git_in("init", "-q", "-b", "main")
            git_in("commit", "-q", "--allow-empty", "-m", "one")
            first = git_in("rev-parse", "HEAD")
            git_in("commit", "-q", "--allow-empty", "-m", "two")
            second = git_in("rev-parse", "HEAD")
            git_in("checkout", "-q", "-b", "side", first)
            git_in("commit", "-q", "--allow-empty", "-m", "side")
            side = git_in("rev-parse", "HEAD")
            old_cwd = os.getcwd()
            os.chdir(tmp)
            try:
                self.assertTrue(is_ancestor(first, second))
                self.assertTrue(is_ancestor(second, second))
                self.assertFalse(is_ancestor(side, second))  # a different line of history
                self.assertFalse(is_ancestor(self.SHA, second))  # not in this repo at all
            finally:
                os.chdir(old_cwd)

    def test_render_opens_with_the_new_section_and_folds_the_rest(self):
        old = PullRequest(2, "Old thing", "Release note: New: Old feature")
        new_fix = PullRequest(5, "Fix it", "Release note: Fixed: Fresh fix")
        new_internal = PullRequest(6, "CI", "Release note: none")
        prs = [old, new_fix, new_internal]
        text = render(prs, "o/r", "v0.2.0", "abc", header="Built.", since=("0.2.1-15", [new_fix, new_internal]))
        self.assertTrue(text.startswith("Built.\n\n## New since 0.2.1-15\n\n### Fixed\n\n- Fresh fix (#5)\n"))
        head, _, rest = text.partition("<details>")
        self.assertNotIn("Old feature", head)
        self.assertIn("Everything since v0.2.0</summary>", rest)
        self.assertIn("### New\n\n- Old feature (#2)", rest)
        self.assertIn("### All 3 pull requests", rest)
        self.assertEqual(text.count("<details>"), 1)
        self.assertTrue(text.rstrip().endswith("compare/v0.2.0...abc"))

    def test_render_nothing_new(self):
        prs = [PullRequest(2, "Old thing", "Release note: New: Old feature")]
        text = render(prs, "o/r", "v0.2.0", "abc", since=("0.2.1-16", []))
        self.assertIn("## New since 0.2.1-16\n\nNothing new since 0.2.1-16.", text)
        self.assertIn("Old feature (#2)", text)

    def test_bom_does_not_hide_the_notes(self):
        bom = "\ufeff"
        self.assertEqual(extract_release_note(bom + "Release note: New: X"), "New: X")
        self.assertEqual(extract_superseded(bom + "Supersedes release note: #5, #6"), [5, 6])

    def test_main_wiring_filters_to_prs_after_the_previous_build(self):
        import release_notes as rn

        prs = [
            PullRequest(2, "Old", "Release note: New: Old feature"),
            PullRequest(5, "Fresh", "Release note: Fixed: Fresh fix"),
        ]

        def subjects(previous, target):
            # Only #5 merged after the previous build; #2 and #5 since the stable tag.
            if previous == "v0.2.0":
                return ["Merge pull request #2 from o/a", "Merge pull request #5 from o/b"], []
            return ["Merge pull request #5 from o/b"], []

        with tempfile.TemporaryDirectory() as tmp:
            out = os.path.join(tmp, "notes.md")
            argv = ["--from", "v0.2.0", "--target", "T", "--repo", "o/r", "--output", out]
            with mock.patch.object(rn, "git", return_value="deadbeef"),                     mock.patch.object(rn, "range_subjects", side_effect=subjects),                     mock.patch.object(rn, "fetch_prs", return_value=prs),                     mock.patch.object(rn, "is_ancestor", return_value=True):
                rn.main(argv + ["--since-commit", "abc", "--since-version", "0.2.1-15"])
                with open(out, encoding="utf-8") as f:
                    text = f.read()
                head, _, rest = text.partition("<details>")
                self.assertIn("## New since 0.2.1-15", head)
                self.assertIn("Fresh fix (#5)", head)
                self.assertNotIn("Old feature", head)
                self.assertIn("Old feature (#2)", rest)
                with self.assertRaises(SystemExit):
                    rn.main(argv + ["--since-version", "0.2.1-15"])
            with mock.patch.object(rn, "git", return_value="deadbeef"),                     mock.patch.object(rn, "range_subjects", side_effect=subjects),                     mock.patch.object(rn, "fetch_prs", return_value=prs),                     mock.patch.object(rn, "is_ancestor", return_value=False):
                rn.main(argv + ["--since-commit", "abc", "--since-version", "0.2.1-15"])
                with open(out, encoding="utf-8") as f:
                    self.assertNotIn("New since", f.read())

    def test_render_without_since_is_unchanged(self):
        prs = [PullRequest(2, "Old thing", "Release note: New: Old feature")]
        text = render(prs, "o/r", "v0.2.0", "abc")
        self.assertNotIn("New since", text)
        self.assertIn("## New\n\n- Old feature (#2)", text)
        self.assertIn("<details><summary>All 1 pull requests</summary>", text)

    def test_supersedes_drops_the_old_note_from_the_new_section(self):
        # #5 (new since the build) renames what #2 (older) added; #7 (also new) is
        # superseded by #8, so it never shows in the new section either.
        prs = [
            PullRequest(2, "A", "Release note: New: Old name"),
            PullRequest(5, "B", "Release note: New: New name\nSupersedes release note: #2"),
            PullRequest(7, "C", "Release note: New: Middle"),
            PullRequest(8, "D", "Release note: New: Final\nSupersedes release note: #7"),
        ]
        kept, _ = apply_supersedes(prs)
        text = render(kept, "o/r", "v0.2.0", "abc", since=("0.2.1-15", [p for p in kept if p.number >= 5]))
        head, _, rest = text.partition("<details>")
        self.assertIn("- New name (#5)", head)
        self.assertIn("- Final (#8)", head)
        self.assertNotIn("Middle", text)
        self.assertNotIn("Old name", text)


class Fit(unittest.TestCase):
    """A body GitHub would refuse is caught before the build, not at the publish."""

    def body(self, prs, since=None):
        return fit(lambda with_titles: render(prs, "o/r", "v0.2.0", "abc", header="Built.", since=since, with_titles=with_titles))

    def test_notes_that_fit_keep_the_list_of_pull_requests(self):
        prs = [PullRequest(2, "Old thing", "Release note: New: Old feature")]
        self.assertEqual(self.body(prs), (render(prs, "o/r", "v0.2.0", "abc", header="Built."), True))

    def test_notes_that_are_too_long_leave_only_the_titles_out(self):
        prs = [PullRequest(n, "t" * 200, "Release note: Fixed: " + "n" * 100) for n in range(1000, 1500)]
        for since in (None, ("0.2.1-15", prs[:50])):
            with self.subTest(since=bool(since)):
                self.assertGreater(len(render(prs, "o/r", "v0.2.0", "abc", header="Built.", since=since)), MAX_BODY_CHARS)
                text, has_titles = self.body(prs, since)
                self.assertFalse(has_titles)
                self.assertLessEqual(len(text), MAX_BODY_CHARS)
                self.assertNotIn("ttt", text)
                self.assertNotIn("pull requests", text)
                for pr in prs:
                    self.assertIn(f"(#{pr.number})", text)
                self.assertEqual(text.count("<details>"), 1 if since else 0)
                self.assertEqual(text.count("</details>"), 1 if since else 0)
                self.assertTrue(text.rstrip().endswith("compare/v0.2.0...abc"))

    def test_notes_too_long_without_the_titles_fail_with_their_length(self):
        prs = [PullRequest(n, "t", "Release note: Fixed: " + "n" * 300) for n in range(1000, 1500)]
        with self.assertRaisesRegex(SystemExit, "shorten the longest notes"):
            self.body(prs)

    def test_a_list_that_is_left_out_is_not_pointed_at(self):
        prs = [PullRequest(2, "Internal", "Release note: none")]
        self.assertIn("the full list is below", render(prs, "o/r", "v0.2.0", "abc"))
        self.assertNotIn("below", render(prs, "o/r", "v0.2.0", "abc", with_titles=False))

    def test_main_writes_only_notes_that_fit(self):
        import release_notes as rn

        def run(note, out):
            prs = [PullRequest(n, "t" * 200, "Release note: Fixed: " + note) for n in range(1000, 1500)]
            stderr = io.StringIO()
            with mock.patch.object(rn, "git", return_value="deadbeef"), \
                    mock.patch.object(rn, "range_subjects", return_value=([], [])), \
                    mock.patch.object(rn, "fetch_prs", return_value=prs), \
                    contextlib.redirect_stderr(stderr):
                rn.main(["--from", "v0.2.0", "--target", "T", "--repo", "o/r", "--output", str(out)])
            return stderr.getvalue()

        with tempfile.TemporaryDirectory() as tmp:
            fits, too_long = Path(tmp) / "fits.md", Path(tmp) / "too_long.md"
            self.assertIn("without the list of pull requests", run("n" * 100, fits))
            text = fits.read_text(encoding="utf-8")
            self.assertLessEqual(len(text), MAX_BODY_CHARS)
            self.assertNotIn("ttt", text)
            with self.assertRaises(SystemExit):
                run("n" * 300, too_long)
            self.assertFalse(too_long.exists())

    def test_the_limit_leaves_room_under_githubs(self):
        self.assertLess(MAX_BODY_CHARS, 125_000)

    def test_each_release_collects_its_notes_before_it_builds_or_deletes(self):
        workflows = Path(__file__).resolve().parents[1] / "workflows"
        for name in ("release_stable.yml", "release_experimental.yml"):
            text = (workflows / name).read_text(encoding="utf-8")
            notes_at = text.index("- name: Collect release notes")
            with self.subTest(workflow=name):
                self.assertLess(notes_at, text.index("- name: Build goldsrc-hooks"))
                if "gh release delete" in text:
                    self.assertLess(notes_at, text.index("gh release delete"))


if __name__ == "__main__":
    unittest.main()
