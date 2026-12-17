import unittest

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
        self.assertEqual(it.plan_for(node(title="[Chore] x", issue_type="Task"))["skip"], "already typed")

    def test_only_a_leading_chore_prefix_is_dropped(self):
        self.assertEqual(it.plan_for(node(title="Mention [Chore] later"))["type"], "Feature")


class SummaryTests(unittest.TestCase):
    def test_counts(self):
        plans = [it.plan_for(n) for n in (node(1, "[Chore] a"), node(2, "b", ("bug",)), node(3, "c"),
                                           node(4, "[R&D] d"), node(5, "e", issue_type="Bug"))]
        self.assertEqual(it.summarize(plans),
                         {"Task": 1, "Bug": 1, "Feature": 1, "retitled": 1, "skipped": 2})


if __name__ == "__main__":
    unittest.main()
