import contextlib
import io
import unittest
from unittest import mock

import gh_util
import issue_types as it


def node(number=1, title="Something", labels=(), issue_type=None):
    return {"number": number, "id": f"I_{number}", "title": title,
            "issueType": {"name": issue_type} if issue_type else None,
            "labels": {"nodes": [{"name": n} for n in labels]}}


class PlanTests(unittest.TestCase):
    def test_chore_becomes_task_and_loses_its_prefix(self):
        self.assertEqual(it.plan_for(node(title="[Chore] Tidy the kit", labels=("area:infra",))),
                         {"number": 1, "type": "Task", "new_title": "Tidy the kit"})

    def test_chore_wins_over_the_bug_label(self):
        self.assertEqual(it.plan_for(node(title="[Chore] x", labels=("bug",)))["type"], "Task")

    def test_bug_label_becomes_bug_and_the_title_stays(self):
        self.assertEqual(it.plan_for(node(title="Crash on open", labels=("bug",))),
                         {"number": 1, "type": "Bug", "new_title": None})

    def test_everything_else_is_a_feature(self):
        self.assertEqual(it.plan_for(node(title="Add a thing"))["type"], "Feature")

    def test_rnd_is_left_alone(self):
        plan = it.plan_for(node(title="[R&D] Does HLAE keep up?", labels=("bug",)))
        self.assertIn("skip", plan)

    def test_an_issue_with_a_type_is_skipped_so_a_second_run_changes_nothing(self):
        self.assertEqual(it.plan_for(node(title="x", issue_type="Task"))["skip"], "already typed")

    def test_a_typed_issue_that_kept_its_chore_prefix_is_still_retitled(self):
        self.assertEqual(it.plan_for(node(title="[Chore] x", issue_type="Task")),
                         {"number": 1, "type": None, "new_title": "x"})

    def test_the_standing_lists_become_tasks(self):
        for number in (1936, 1909):
            self.assertEqual(it.plan_for(node(number, "Owner questions"))["type"], "Task")

    def test_only_a_leading_chore_prefix_is_dropped(self):
        self.assertEqual(it.plan_for(node(title="Mention [Chore] later"))["type"], "Feature")


class SummaryTests(unittest.TestCase):
    def test_counts(self):
        plans = [it.plan_for(n) for n in (node(1, "[Chore] a"), node(2, "b", ("bug",)), node(3, "c"),
                                           node(4, "[R&D] d"), node(5, "e", issue_type="Bug"))]
        self.assertEqual(it.summarize(plans),
                         {"Task": 1, "Bug": 1, "Feature": 1, "retitled": 1, "rnd": 1, "typed": 1})


TYPES = [{"id": "T_task", "name": "Task", "isEnabled": True}, {"id": "T_bug", "name": "Bug", "isEnabled": True},
         {"id": "T_feat", "name": "Feature", "isEnabled": True}]


def page(nodes, types=TYPES, more=False):
    return {"data": {"repository": {"issueTypes": {"nodes": types}, "issues": {
        "pageInfo": {"hasNextPage": more, "endCursor": "C1"}, "nodes": nodes}}}}


class FakeGh:
    """Stands in for gh_util.gh_json / gh_util.run and records every call."""

    def __init__(self, pages, fail_on=None):
        self.pages, self.calls, self.fail_on = list(pages), [], fail_on

    def gh_json(self, args):
        self.calls.append(args)
        if args[:2] == ["repo", "view"]:
            return {"owner": {"login": "o"}, "name": "r"}
        return self.pages.pop(0)

    def run(self, cmd):
        self.calls.append(cmd)
        if self.fail_on and self.fail_on in " ".join(cmd):
            raise gh_util.ToolError("rate limited")
        return ""

    def changing(self):
        return [c for c in self.calls if c[:2] == ["gh", "api"] or c[:3] == ["gh", "issue", "edit"]]


def run_main(fake, argv):
    out, err = io.StringIO(), io.StringIO()
    with mock.patch.object(gh_util, "gh_json", fake.gh_json), mock.patch.object(gh_util, "run", fake.run), \
            mock.patch.object(it.time, "sleep"), contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
        code = it.main(argv)
    return code, out.getvalue(), err.getvalue()


NODES = [node(1, "[Chore] a"), node(2, "b", ("bug",)), node(3, "[R&D] c")]


class CommandTests(unittest.TestCase):
    def test_dry_run_makes_no_changing_call(self):
        fake = FakeGh([page(NODES)])
        code, out, _ = run_main(fake, [])
        self.assertEqual((code, fake.changing()), (0, []))
        self.assertIn("Dry run (nothing changed): 3 open issues: 1 Task, 1 Bug, 0 Feature, 1 retitled, "
                      "1 left as [R&D], 0 already typed", out)

    def test_fetch_follows_every_page(self):
        fake = FakeGh([page([node(1, "a")], more=True), page([node(2, "b")])])
        with mock.patch.object(gh_util, "gh_json", fake.gh_json):
            nodes, types = it.fetch("o", "r")
        self.assertEqual([n["number"] for n in nodes], [1, 2])
        self.assertIn("after=C1", fake.calls[1])
        self.assertNotIn("after=C1", " ".join(fake.calls[0]))
        self.assertEqual(types["Task"], "T_task")

    def test_apply_sets_the_type_then_the_title(self):
        fake = FakeGh([page(NODES)])
        code, _, _ = run_main(fake, ["--apply"])
        calls = [" ".join(c) for c in fake.changing()]
        self.assertEqual(code, 0)
        self.assertEqual(len(calls), 3)
        self.assertIn("issueId=I_1", calls[0])
        self.assertIn("typeId=T_task", calls[0])
        self.assertEqual(calls[1], "gh issue edit 1 --title a")
        self.assertIn("typeId=T_bug", calls[2])

    def test_a_missing_type_stops_before_any_change(self):
        fake = FakeGh([page(NODES, types=TYPES[:2])])
        code, _, err = run_main(fake, ["--apply"])
        self.assertEqual((code, fake.changing()), (2, []))
        self.assertIn("Feature", err)

    def test_a_failed_call_reports_how_far_it_got(self):
        fake = FakeGh([page([node(1, "a"), node(2, "b")])], fail_on="issueId=I_2")
        code, _, err = run_main(fake, ["--apply"])
        self.assertEqual(code, 2)
        self.assertIn("Stopped at #2 after 1 issue(s) changed", err)


if __name__ == "__main__":
    unittest.main()
