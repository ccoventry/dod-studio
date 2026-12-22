import contextlib
import io
import unittest
from unittest import mock

import gh_util
import issue_types as it


def node(number=1, title="Something", labels=(), issue_type=None, priority=None):
    return {"number": number, "id": f"I_{number}", "title": title,
            "issueType": {"name": issue_type} if issue_type else None,
            "labels": {"nodes": [{"name": n} for n in labels]},
            "issueFieldValues": {"nodes": [{"name": priority, "field": {"name": "Priority"}}] if priority else []}}


class PlanTests(unittest.TestCase):
    def test_chore_becomes_task_and_loses_its_prefix(self):
        plan = it.plan_for(node(title="[Chore] Tidy the kit", labels=("area:infra",)))
        self.assertEqual((plan["type"], plan["new_title"]), ("Task", "Tidy the kit"))

    def test_chore_wins_over_the_bug_label(self):
        self.assertEqual(it.plan_for(node(title="[Chore] x", labels=("bug",)))["type"], "Task")

    def test_bug_label_becomes_bug_and_the_title_stays(self):
        plan = it.plan_for(node(title="Crash on open", labels=("bug",)))
        self.assertEqual((plan["type"], plan["new_title"]), ("Bug", None))

    def test_everything_else_is_a_feature(self):
        self.assertEqual(it.plan_for(node(title="Add a thing"))["type"], "Feature")

    def test_rnd_is_left_alone(self):
        plan = it.plan_for(node(title="[R&D] Does HLAE keep up?", labels=("bug",)))
        self.assertIn("skip", plan)

    def test_an_issue_with_a_type_is_skipped_so_a_second_run_changes_nothing(self):
        self.assertEqual(it.plan_for(node(title="x", issue_type="Task"))["skip"], "typed")

    def test_a_typed_issue_that_kept_its_chore_prefix_is_still_retitled(self):
        plan = it.plan_for(node(title="[Chore] x", issue_type="Task"))
        self.assertEqual((plan["type"], plan["new_title"]), (None, "x"))

    def test_a_priority_label_moves_into_the_field_and_comes_off(self):
        plan = it.plan_for(node(title="x", labels=("priority-low",), issue_type="Feature"))
        self.assertEqual((plan["priority"], plan["drop_labels"], plan["type"]), ("Low", ["priority-low"], None))

    def test_the_highest_priority_label_wins(self):
        plan = it.plan_for(node(labels=("priority-low", "priority-high")))
        self.assertEqual((plan["priority"], plan["drop_labels"]), ("High", ["priority-high", "priority-low"]))

    def test_a_field_already_set_is_kept_and_only_the_label_comes_off(self):
        plan = it.plan_for(node(labels=("priority-low",), issue_type="Bug", priority="Urgent"))
        self.assertEqual((plan["priority"], plan["drop_labels"]), (None, ["priority-low"]))

    def test_another_fields_value_does_not_count_as_priority_set(self):
        issue = node(labels=("priority-low",), issue_type="Bug")
        issue["issueFieldValues"] = {"nodes": [{}, {"name": "Large", "field": {"name": "Size"}}]}
        plan = it.plan_for(issue)
        self.assertEqual((plan["priority"], plan["drop_labels"]), ("Low", ["priority-low"]))

    def test_an_rnd_issue_keeps_its_prefix_and_no_type_but_its_priority_label_moves(self):
        plan = it.plan_for(node(title="[R&D] x", labels=("priority-medium",)))
        self.assertEqual((plan["type"], plan["new_title"], plan["priority"], plan["rnd"]),
                         (None, None, "Medium", True))

    def test_the_standing_lists_become_tasks(self):
        for number in (1936, 1909, 2273):
            self.assertEqual(it.plan_for(node(number, "Owner questions"))["type"], "Task")

    def test_only_a_leading_chore_prefix_is_dropped(self):
        self.assertEqual(it.plan_for(node(title="Mention [Chore] later"))["type"], "Feature")


class SummaryTests(unittest.TestCase):
    def test_counts(self):
        plans = [it.plan_for(n) for n in (node(1, "[Chore] a"), node(2, "b", ("bug",)), node(3, "c"),
                                           node(4, "[R&D] d"), node(5, "e", issue_type="Bug"),
                                           node(6, "f", ("priority-low",), "Bug"))]
        self.assertEqual(it.summarize(plans), {"Task": 1, "Bug": 1, "Feature": 1, "retitled": 1, "rnd": 1,
                                               "typed": 1, "priority": 1, "labels": 1})


TYPES = [{"id": "T_task", "name": "Task", "isEnabled": True}, {"id": "T_bug", "name": "Bug", "isEnabled": True},
         {"id": "T_feat", "name": "Feature", "isEnabled": True}]


FIELDS = [{"id": "F_prio", "name": "Priority", "options": [{"id": "O_low", "name": "Low"},
                                                           {"id": "O_med", "name": "Medium"}]}]


def page(nodes, types=TYPES, more=False):
    return {"data": {"repository": {"issueTypes": {"nodes": types}, "issueFields": {"nodes": FIELDS}, "issues": {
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
            mock.patch.object(it.time, "sleep") as fake.sleep, contextlib.redirect_stdout(out), \
            contextlib.redirect_stderr(err):
        code = it.main(argv)
    return code, out.getvalue(), err.getvalue()


NODES = [node(1, "[Chore] a"), node(2, "b", ("bug",)), node(3, "[R&D] c", ("priority-medium",))]


class CommandTests(unittest.TestCase):
    def test_dry_run_makes_no_changing_call(self):
        fake = FakeGh([page(NODES)])
        code, out, _ = run_main(fake, [])
        self.assertEqual((code, fake.changing()), (0, []))
        self.assertIn("Dry run (nothing changed): 3 open issues: 1 Task, 1 Bug, 0 Feature, 1 retitled, "
                      "1 Priority set, 1 priority labels removed, 1 [R&D] left untyped, 0 already typed", out)

    def test_fetch_follows_every_page(self):
        fake = FakeGh([page([node(1, "a")], more=True), page([node(2, "b")])])
        with mock.patch.object(gh_util, "gh_json", fake.gh_json):
            nodes, types, field = it.fetch("o", "r")
        self.assertEqual([n["number"] for n in nodes], [1, 2])
        self.assertIn("after=C1", fake.calls[1])
        self.assertNotIn("after=C1", " ".join(fake.calls[0]))
        self.assertEqual((types["Task"], field["options"]["Low"]), ("T_task", "O_low"))

    def test_apply_sets_the_type_then_the_title_then_priority_then_drops_the_label(self):
        fake = FakeGh([page(NODES)])
        code, _, _ = run_main(fake, ["--apply"])
        calls = [" ".join(c) for c in fake.changing()]
        self.assertEqual(code, 0)
        self.assertEqual(len(calls), 5)
        self.assertIn("issueId=I_1", calls[0])
        self.assertIn("typeId=T_task", calls[0])
        self.assertEqual(calls[1], "gh issue edit 1 --title a")
        self.assertIn("typeId=T_bug", calls[2])
        self.assertIn("optionId=O_med", calls[3])
        self.assertIn("fieldId=F_prio", calls[3])
        self.assertEqual(calls[4], "gh issue edit 3 --remove-label priority-medium")
        self.assertTrue(all("-F" not in c for c in fake.changing()))
        self.assertEqual(fake.sleep.call_count, 3)

    def test_a_rerun_after_a_stop_between_priority_and_label_only_drops_the_label(self):
        done = node(3, "x", ("priority-medium",), "Bug", priority="Medium")
        fake = FakeGh([page([done])])
        run_main(fake, ["--apply"])
        self.assertEqual([" ".join(c) for c in fake.changing()], ["gh issue edit 3 --remove-label priority-medium"])

    def test_set_priority_refuses_an_unknown_level_or_a_missing_field(self):
        one = {"data": {"repository": {"issueFields": {"nodes": FIELDS}, "issue": {"id": "I_9"}}}}
        fake = FakeGh([one])
        code, _, err = run_main(fake, ["--set-priority", "9", "Urgent"])  # the fake field has no Urgent option
        self.assertEqual((code, fake.changing()), (2, []))
        self.assertIn("no such issue, field or option", err)
        fake = FakeGh([{"data": {"repository": {"issueFields": {"nodes": []}, "issue": {"id": "I_9"}}}}])
        code, _, _ = run_main(fake, ["--set-priority", "9", "Low"])
        self.assertEqual((code, fake.changing()), (2, []))
        fake = FakeGh([{"data": {"repository": {"issueFields": {"nodes": FIELDS}, "issue": None}}}])
        self.assertEqual(run_main(fake, ["--set-priority", "9", "Low"])[0], 2)

    def test_set_priority_refuses_a_bad_number_or_level_before_any_call(self):
        for argv in (["--set-priority", "x", "High"], ["--set-priority", "9", "Critical"]):
            fake = FakeGh([])
            with self.assertRaises(SystemExit):
                run_main(fake, argv)
            self.assertEqual(fake.changing(), [])

    def test_set_priority_sets_one_field(self):
        one = {"data": {"repository": {"issueFields": {"nodes": FIELDS}, "issue": {"id": "I_9"}}}}
        fake = FakeGh([one])
        code, out, _ = run_main(fake, ["--set-priority", "9", "Low"])
        self.assertEqual(code, 0)
        self.assertIn("optionId=O_low", " ".join(fake.changing()[0]))
        self.assertIn("issueId=I_9", " ".join(fake.changing()[0]))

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
        self.assertIn("run it again to finish", err)

    def test_a_failed_title_edit_says_the_issue_may_be_half_done(self):
        fake = FakeGh([page([node(1, "[Chore] a")])], fail_on="issue edit")
        code, _, err = run_main(fake, ["--apply"])
        self.assertEqual(code, 2)
        self.assertIn("#1 may be half done", err)


if __name__ == "__main__":
    unittest.main()
