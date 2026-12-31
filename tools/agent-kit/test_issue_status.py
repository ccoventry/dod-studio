import unittest

import issue_status as st

US, RS = st.FIELD_SEP, st.COMMIT_SEP


def issue(number=900, title="Kill-feed icons", labels=("area:hd",), body="", comments=()):
    return {"number": number, "title": title, "state": "OPEN", "url": None,
            "labels": [{"name": n} for n in labels], "body": body,
            "comments": [{"author": {"login": "a"}, "createdAt": "t", "body": b} for b in comments]}


def pr(number, title="", body="", merged=True, closes=()):
    return {"number": number, "title": title, "body": body, "state": "MERGED" if merged else "OPEN",
            "mergedAt": "2026-10-24" if merged else None, "baseRefName": "dev", "headRefName": f"b-{number}",
            "closingIssuesReferences": [{"number": n} for n in closes]}


class CiteTests(unittest.TestCase):
    def test_a_whole_number_is_a_cite(self):
        self.assertTrue(st.cites("Round 4 (#900; VERSION 11)", 900))
        self.assertTrue(st.cites("#900", 900))

    def test_a_longer_number_or_an_html_entity_is_not(self):
        self.assertFalse(st.cites("#9001 and #1900", 900))
        self.assertFalse(st.cites("&#900;", 900))
        self.assertFalse(st.cites("issue900", 900))

    def test_prs_cite_by_title_body_or_closing_reference(self):
        prs = [pr(1, title="x (#45)"), pr(2, body="Part of #45."), pr(3, closes=[45]), pr(4, body="#450")]
        self.assertEqual([p["number"] for p in st.citing_prs(45, prs)], [3, 2, 1])
        self.assertTrue(st.citing_prs(45, prs)[0]["closes"])

    def test_a_closing_keyword_in_the_body_closes_without_link_data(self):
        # close_issues_on_dev.yml closes on the body's keywords too, so the audit says so.
        prs = [pr(5, body="Release note: none\n\nFixes #45"), pr(6, body="Part of #45"),
               pr(7, body="This doesn't fix #45 yet")]
        self.assertEqual({p["number"]: p["closes"] for p in st.citing_prs(45, prs)}, {5: True, 6: False, 7: False})


class LogTests(unittest.TestCase):
    LOG = (f"aaa{US}Kill-feed icons: wire guards (VERSION 11){US}Part of #900.\n{RS}\n"
           f"bbb{US}Other (#841){US}{RS}\n")

    def test_the_log_is_split_into_commits_with_their_cites(self):
        commits = st.parse_log(self.LOG)
        self.assertEqual([c["sha"] for c in commits], ["aaa", "bbb"])
        self.assertEqual(commits[0]["refs"], {900})
        self.assertEqual([c["sha"] for c in st.citing_commits(841, commits)], ["bbb"])

    def test_a_merge_subject_names_its_pr(self):
        self.assertEqual(st.merge_pr_number("Merge pull request #860 from ccoventry/feat/x"), 860)
        self.assertIsNone(st.merge_pr_number("Merge branch 'dev' into feat/x"))


class LandingTests(unittest.TestCase):
    """Made-up histories as `path_to_dev` lists them: (commit, parents, subject), newest first."""

    def test_a_pr_merged_inside_another_is_named_not_the_outer_one(self):
        path = [("later", ["outer", "x"], "Merge pull request #2600 from o/other"),
                ("outer", ["dev0", "inner"], "Merge pull request #2597 from o/batch/2593-2594"),
                ("inner", ["dev0", "fix"], "Merge pull request #2593 from o/fix-a")]
        self.assertEqual(st.landing_merge("fix", path), (2593, "inner"))

    def test_a_pr_merged_into_the_commits_own_branch_did_not_bring_it_in(self):
        path = [("outer", ["dev0", "stacked"], "Merge pull request #10 from o/feature"),
                ("stacked", ["mine", "theirs"], "Merge pull request #11 from o/on-top-of-feature")]
        self.assertEqual(st.landing_merge("mine", path), (10, "outer"))

    def test_a_branch_taking_dev_in_is_passed_over(self):
        path = [("outer", ["dev0", "sync"], "Merge pull request #10 from o/feature"),
                ("sync", ["feature", "fix"], "Merge branch 'dev' into feature")]
        self.assertEqual(st.landing_merge("fix", path), (10, "outer"))

    def test_a_commit_straight_on_dev_has_no_pr(self):
        path = [("next", ["straight", "x"], "Merge pull request #12 from o/next")]
        self.assertEqual(st.landing_merge("straight", path), (None, None))

    def test_a_release_pr_from_dev_did_not_bring_a_straight_commit_in(self):
        for branch in ("dev", "main", "release/0.3.0"):
            with self.subTest(branch=branch):
                # The release, then main merged back into dev through a branch off dev.
                path = [("back", ["straight", "sync"], "Merge pull request #1800 from o/chore/sync-main-into-dev"),
                        ("sync", ["straight", "release"], "Merge main into dev after the release"),
                        ("release", ["main0", "straight"], f"Merge pull request #1582 from o/{branch}")]
                self.assertEqual(st.landing_merge("straight", path), (None, None))

    def test_a_branch_whose_name_only_ends_like_a_trunk_is_named(self):
        path = [("merge", ["dev0", "fix"], "Merge pull request #13 from o/docs/main")]
        self.assertEqual(st.landing_merge("fix", path), (13, "merge"))


class RecordTests(unittest.TestCase):
    def record(self, prs, merge_of, open_files=None, the_issue=None):
        commits = st.parse_log(f"aaa{US}Kill-feed icons: wire guards{US}Part of #900.{RS}")
        return st.status_record(the_issue or issue(body="See `goldsrc-hooks/tools/hd/killfeed_icons.py`."),
                                prs, ["feat/icons-900", "feat/icons-9000"], commits, merge_of,
                                open_files or {}, {})

    def test_work_merged_in_a_pr_made_for_another_issue_is_flagged(self):
        prs = [pr(860, title="Kill-feed icons from the models (#841)", body="Round 4 (#900)", closes=[841])]
        rec = self.record(prs, {"aaa": (860, "m1")})
        self.assertEqual(rec["shipped_under_other"], [{"pr": 860, "made_for": [841]}])
        self.assertIn("shipped under another number: the PR is for #841", st.to_markdown(rec))

    def test_work_merged_in_its_own_pr_is_not_flagged(self):
        prs = [pr(901, title="Guards (#900)", closes=[900])]
        rec = self.record(prs, {"aaa": (901, "m1")})
        self.assertEqual(rec["shipped_under_other"], [])

    def test_branches_ending_in_the_number_and_open_prs_on_its_files_are_listed(self):
        rec = self.record([], {"aaa": (None, None)},
                          {1294: ["goldsrc-hooks/tools/hd/killfeed_icons.py"], 7: ["other.py"]})
        self.assertEqual(rec["branches"], ["feat/icons-900"])
        self.assertEqual(rec["open_prs_touching"], {1294: ["goldsrc-hooks/tools/hd/killfeed_icons.py"]})

    def test_the_table_row_names_the_other_issue(self):
        prs = [pr(860, title="Icons (#841)", body="#900", closes=[841])]
        row = st.table_row(self.record(prs, {"aaa": (860, "m1")}))
        self.assertIn("#860(for #841)", row)


class NamedFileTests(unittest.TestCase):
    def test_paths_and_file_names_are_found_once_and_versions_are_not(self):
        texts = ["Edit `studio/src/strings.js` and strings.js, cfg_scan.rs too; version 0.10.0 ships.",
                 "Also docs/coding_standards.md."]
        self.assertEqual(st.named_files(texts),
                         ["studio/src/strings.js", "strings.js", "cfg_scan.rs", "docs/coding_standards.md"])


class LintTests(unittest.TestCase):
    def test_a_clean_issue_has_no_problems(self):
        self.assertEqual(st.lint(issue(), set()), [])

    def test_on_dev_needs_a_merged_pr_or_commit(self):
        self.assertEqual(st.lint(issue(labels=("area:hd", "on-dev")), set()),
                         ["on-dev, but no merged PR cites it and no dev commit does"])
        self.assertEqual(st.lint(issue(labels=("area:hd", "on-dev")), {860}), [])

    def test_ready_with_needs_decision_and_a_missing_area_are_flagged(self):
        problems = st.lint(issue(labels=("ready", "needs-decision")), set())
        self.assertEqual(problems, ["both ready and needs-decision", "no area: label"])

    def test_area_prefixes_and_old_console_names_in_titles_are_flagged(self):
        problems = st.lint(issue(title="[Capture Studio] dodtools_seek and dodstudio_hide_hud"), set())
        self.assertEqual(len(problems), 3)
        self.assertIn("[Capture Studio]", problems[0])
        for ok in ("[R&D] x", "[Spec] x"):
            self.assertEqual(st.lint(issue(title=ok), set()), [])

    def test_a_chore_prefix_is_flagged(self):
        self.assertEqual(st.lint(issue(title="[Chore] x"), set()), ["title prefix [Chore] (use the Task issue type)"])

    def test_a_missing_issue_type_is_flagged_except_for_rnd(self):
        self.assertEqual(st.lint(dict(issue(), issueType=None), set()), ["no issue type (Bug, Feature or Task)"])
        self.assertEqual(st.lint(dict(issue(), issueType={"name": "Task"}), set()), [])
        self.assertEqual(st.lint(dict(issue(title="[R&D] x"), issueType=None), set()), [])

    def test_a_priority_label_on_an_open_issue_is_flagged(self):
        self.assertEqual(st.lint(issue(labels=("area:hd", "priority-low")), set()),
                         ["priority label: use the Priority field"])
        self.assertEqual(st.lint(dict(issue(labels=("area:hd", "priority-low")), state="CLOSED"), set()), [])

    def test_a_closed_issue_or_a_pr_without_a_type_is_not_flagged(self):
        self.assertEqual(st.lint(dict(issue(), state="CLOSED", issueType=None), set()), [])
        self.assertEqual(st.lint(dict(issue(), url="https://github.com/o/r/pull/5", issueType=None), set()), [])


class ForTests(unittest.TestCase):
    def test_a_pr_is_for_its_closing_refs_and_title_numbers(self):
        self.assertEqual(st.issues_pr_is_for(pr(1, title="x (part of #1085)", body="#900", closes=[841])),
                         {841, 1085})
        self.assertEqual(st.for_note([841], 900), ", for #841")

    def test_a_pr_is_for_the_issues_its_body_closes(self):
        self.assertEqual(st.issues_pr_is_for(pr(1, title="Icons", body="Closes #841\n\nRound 4 (#900)")), {841})
        self.assertEqual(st.issues_pr_is_for(pr(1, title="Icons", body="Part of #841")), set())
        self.assertEqual(st.issues_pr_is_for(pr(1, body="Closes other/repo#841")), set())

    def test_work_merged_in_a_pr_whose_body_closes_another_issue_is_flagged(self):
        prs = [pr(860, title="Kill-feed icons from the models", body="Closes #841\n\nRound 4 (#900)")]
        commits = st.parse_log(f"aaa{US}Guards (#900){US}{RS}")
        rec = st.status_record(issue(900), prs, [], commits, {"aaa": (860, "m1")}, {}, {})
        self.assertEqual(rec["shipped_under_other"], [{"pr": 860, "made_for": [841]}])
        self.assertEqual(st.for_note([900], 900), "")


if __name__ == "__main__":
    unittest.main()
