"""The web analyzer is built in one place, and only a release can publish it (#238).

deploy_web.yml runs in full only on main, so a mistake in it shows up after a
release. These read the workflow files as text (no YAML package needed).

    python -m unittest discover -s .github/scripts -p "test_*.py"
"""

import re
import unittest
from pathlib import Path

GITHUB = Path(__file__).resolve().parent.parent
BUILD_ACTION = "uses: ./.github/actions/build-web-analyzer"


def without_comments(text):
    return re.sub(r"(?m)^\s*#.*\n", "", text)


def workflow(name):
    return without_comments((GITHUB / "workflows" / name).read_text(encoding="utf-8"))


def jobs(text):
    """{job id: its text} of a workflow: the two-space keys under `jobs:`."""
    body = text.split("\njobs:\n", 1)[1]
    parts = re.split(r"(?m)^  ([\w-]+):\n", body)
    return dict(zip(parts[1::2], parts[2::2]))


class SharedBuildTests(unittest.TestCase):
    def test_ci_and_the_deploy_build_the_site_with_the_shared_action(self):
        self.assertIn(BUILD_ACTION, jobs(workflow("ci.yml"))["web-and-python"])
        self.assertIn(BUILD_ACTION, jobs(workflow("deploy_web.yml"))["build"])

    def test_no_workflow_has_a_build_step_of_its_own(self):
        action = (GITHUB / "actions" / "build-web-analyzer" / "action.yml").read_text(encoding="utf-8")
        for step in ("-p web-analyzer", "wasm-bindgen", "build:web", "test:web"):
            self.assertIn(step, action)
            for path in (GITHUB / "workflows").glob("*.yml"):
                self.assertNotIn(step, workflow(path.name), path.name)


class PublishTests(unittest.TestCase):
    def setUp(self):
        self.text = workflow("deploy_web.yml")
        self.head = self.text.split("\njobs:\n", 1)[0]
        self.jobs = jobs(self.text)

    def test_every_push_to_main_deploys(self):
        self.assertRegex(self.head, r"(?m)^  push:\n    branches: \[main\]$")
        self.assertRegex(self.head, r"(?m)^  workflow_dispatch:$")
        # A filter that misses an input leaves the old site up with nothing failing.
        self.assertNotIn("paths", self.head)

    def test_the_build_job_ends_by_uploading_the_built_site(self):
        # web-analyzer/www would upload too, and publish a page that can't load its modules.
        self.assertRegex(
            self.jobs["build"],
            r"      - " + re.escape(BUILD_ACTION) + r"\n\s*- name: [^\n]+\n"
            r"        uses: actions/upload-pages-artifact@\S+\n"
            r"        with:\n          path: '\./web-analyzer/dist'\s*\Z",
        )

    def test_the_publish_job_has_the_environment_and_permissions_pages_needs(self):
        deploy = self.jobs["deploy"]
        self.assertRegex(deploy, r"(?m)^    environment:\n      name: github-pages$")
        self.assertRegex(deploy, r"(?m)^    permissions:\n      pages: write\n      id-token: write\n(?!      )")

    def test_the_build_job_cannot_publish(self):
        self.assertRegex(self.head, r"(?m)^permissions:\n  contents: read\n(?!  )")
        for word in ("permissions:", "environment:", "deploy-pages"):
            self.assertNotIn(word, self.jobs["build"])

    def test_only_main_publishes_and_only_what_the_build_job_made(self):
        self.assertEqual(set(self.jobs), {"build", "deploy"})
        deploy = self.jobs["deploy"]
        self.assertRegex(deploy, r"(?m)^    needs: build$")
        self.assertRegex(deploy, r"(?m)^    if: github\.ref == 'refs/heads/main'$")
        # No code of ours or npm's runs beside the publish token.
        self.assertNotIn("run:", deploy)
        self.assertEqual(re.findall(r"uses: ([\w./-]+)@", deploy), ["actions/configure-pages", "actions/deploy-pages"])


if __name__ == "__main__":
    unittest.main()
