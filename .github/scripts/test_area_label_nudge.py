"""A new issue with no `area:` label gets one comment listing the area labels (#2039).

These run the workflow's step as written, with a stand-in `gh` on PATH that
answers from environment variables and records what would be posted, and check
the workflow's trigger, permissions and that issue text reaches the script
only through `env:`.

    python -m unittest discover -s .github/scripts -p "test_*.py"
"""

import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from test_release_ref import run_script  # noqa: E402
from test_workflow_limits import without_comments  # noqa: E402

WORKFLOW = "area_label_nudge.yml"
STEP = "Comment when the new issue has no area label"
WORKFLOWS = Path(__file__).resolve().parent.parent / "workflows"

# Answers each GET from a JSON file named by an environment variable, put
# through the call's own `--jq` as gh would, and appends each posted comment's
# body to $FAKE_LOG.
FAKE_GH = r"""#!/usr/bin/env bash
post="" jq_expr="" endpoint="" body=""
while [ $# -gt 0 ]; do
  case "$1" in
    -X) [ "$2" = POST ] && post=1; shift ;;
    --jq) jq_expr="$2"; shift ;;
    -f) case "$2" in body=*) body="${2#body=}" ;; esac; shift ;;
    --paginate|--silent) ;;
    api) ;;
    *) endpoint="$1" ;;
  esac
  shift
done
if [ -n "$post" ]; then
  case "$endpoint" in
    */comments) printf '%s\n----\n' "$body" >> "$FAKE_LOG"; exit 0 ;;
  esac
  echo "unexpected post: $endpoint" >&2; exit 2
fi
case "$endpoint" in
  */issues/*/labels) data="$FAKE_LABELS_NOW" ;;
  */issues/*/comments) data="$FAKE_COMMENTS" ;;
  */labels) data="$FAKE_REPO_LABELS" ;;
  *) echo "unexpected gh call: $endpoint" >&2; exit 2 ;;
esac
printf '%s' "$data" | jq -r "${jq_expr:-.}"
"""


def labels_json(*names):
    return json.dumps([{"name": n} for n in names])


REPO_LABELS = labels_json("bug", "area:ui", "area:capture", "enhancement", "area:docs")


@unittest.skipUnless(shutil.which("bash") and shutil.which("jq"), "needs bash and jq")
class NudgeTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        bin_dir = Path(cls.tmp.name) / "bin"
        bin_dir.mkdir()
        gh = bin_dir / "gh"
        gh.write_text(FAKE_GH, encoding="utf-8")
        gh.chmod(0o755)
        cls.path = f"{bin_dir}{os.pathsep}{os.environ.get('PATH', '')}"
        cls.script = run_script(WORKFLOW, STEP)

    @classmethod
    def tearDownClass(cls):
        cls.tmp.cleanup()

    def run_step(self, labels, labels_now="[]", comments="[]", repo_labels=REPO_LABELS, association="OWNER"):
        log = Path(self.tmp.name) / f"posted-{self.id()}.txt"
        log.unlink(missing_ok=True)
        env = {
            **os.environ,
            "PATH": self.path,
            "GH_TOKEN": "x",
            "REPO": "owner/repo",
            "NUMBER": "7",
            "ASSOCIATION": association,
            "LABELS": labels,
            "FAKE_LABELS_NOW": labels_now,
            "FAKE_COMMENTS": comments,
            "FAKE_REPO_LABELS": repo_labels,
            "FAKE_LOG": str(log),
        }
        done = subprocess.run(["bash", "--noprofile", "--norc", "-e", "-c", self.script],
                              cwd=self.tmp.name, env=env, capture_output=True, text=True)
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
        posts = log.read_text(encoding="utf-8").split("\n----\n")[:-1] if log.exists() else []
        return posts

    def test_an_issue_with_no_area_label_gets_one_comment_listing_them(self):
        posts = self.run_step('["bug"]')
        self.assertEqual(len(posts), 1)
        self.assertIn("`area:capture`, `area:docs`, `area:ui`.", posts[0])
        self.assertNotIn("`bug`", posts[0])
        self.assertIn("<!-- area-label-nudge -->", posts[0])

    def test_an_issue_with_no_labels_at_all_gets_the_comment(self):
        self.assertEqual(len(self.run_step("[]")), 1)

    def test_an_issue_with_an_area_label_gets_none(self):
        self.assertEqual(self.run_step('["bug", "area:render"]'), [])

    def test_an_area_label_added_after_opening_counts(self):
        self.assertEqual(self.run_step("[]", labels_now=labels_json("area:hooks")), [])

    def test_a_rerun_does_not_comment_twice(self):
        earlier = json.dumps([{"body": "Thanks"},
                              {"body": "<!-- area-label-nudge -->\nThis issue has no `area:` label."}])
        self.assertEqual(self.run_step("[]", comments=earlier), [])

    def test_a_label_that_only_mentions_area_is_not_one(self):
        self.assertEqual(len(self.run_step('["needs area: triage", "Area:ui"]')), 1)

    def test_odd_label_text_is_data_not_script(self):
        # Labels come through env; a quote or `$(...)` in one runs nothing.
        posts = self.run_step('["it\'s $(touch pwned) \\"x\\""]')
        self.assertEqual(len(posts), 1)
        self.assertFalse((Path(self.tmp.name) / "pwned").exists())

    def test_only_those_who_can_set_labels_are_asked(self):
        for association in ("OWNER", "MEMBER", "COLLABORATOR"):
            with self.subTest(association=association):
                self.assertEqual(len(self.run_step("[]", association=association)), 1)
        for association in ("NONE", "CONTRIBUTOR", "FIRST_TIME_CONTRIBUTOR", "FIRST_TIMER", ""):
            with self.subTest(association=association):
                self.assertEqual(self.run_step("[]", association=association), [])

    def test_no_area_labels_in_the_repo_means_no_comment(self):
        self.assertEqual(self.run_step("[]", repo_labels=labels_json("bug")), [])


class ShapeTests(unittest.TestCase):
    def setUp(self):
        self.text = without_comments((WORKFLOWS / WORKFLOW).read_text(encoding="utf-8"))

    def test_runs_only_when_an_issue_is_opened(self):
        on = re.search(r"(?m)^on:\n((?:  .*\n)+)", self.text).group(1)
        self.assertEqual(on, "  issues:\n    types: [opened]\n")

    def test_may_only_write_issues(self):
        perms = re.search(r"(?m)^permissions:\n((?:  .*\n)+)", self.text).group(1)
        self.assertEqual(perms, "  issues: write\n")

    def test_issue_text_reaches_the_script_only_through_env(self):
        script = run_script(WORKFLOW, STEP)
        self.assertNotIn("${{", script)
        self.assertIn("LABELS: ${{ toJSON(github.event.issue.labels.*.name) }}", self.text)
        self.assertIn("ASSOCIATION: ${{ github.event.issue.author_association }}", self.text)


if __name__ == "__main__":
    unittest.main()
