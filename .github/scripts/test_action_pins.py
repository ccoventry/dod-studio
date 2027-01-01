"""Third-party actions are pinned by commit, and PR-author text never reaches `run:` (#2165).

A tag such as `@v2` can be moved by the action's owner to any commit, and the
composite web-analyzer action builds the site deploy_web.yml publishes. GitHub's
own `actions/*` stay on tags, as in the release workflows. These read the
workflow files as text (no YAML package needed).

    python -m unittest discover -s .github/scripts -p "test_*.py"
"""

import re
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from test_workflow_limits import jobs, without_comments  # noqa: E402

GITHUB = Path(__file__).resolve().parent.parent
REPO = GITHUB.parent
FILES = sorted((GITHUB / "workflows").glob("*.yml")) + sorted((GITHUB / "actions").glob("*/action.yml"))

# `uses: owner/repo@<40 hex> # <what it is>`, the release workflows' form.
PINNED = re.compile(r"^[\w.-]+/[\w.-]+(/[\w./-]+)?@[0-9a-f]{40} # \S")

# Expressions a PR's author controls: branch names, title, body, labels.
AUTHOR_TEXT = re.compile(r"\$\{\{[^}]*(head_ref|pull_request\.head\.(label|ref)|\.title|\.body)")


def uses_lines(text):
    return [m.group(1).strip() for m in re.finditer(r"(?m)^\s*-?\s*uses:\s*(.+)$", text)]


def run_scripts(text):
    """The text of every `run:` step, one-line or block."""
    scripts = []
    lines = text.split("\n")
    for i, line in enumerate(lines):
        m = re.match(r"^( *)(?:- )?run:\s*(.*)$", line)
        if not m:
            continue
        indent, rest = len(m.group(1)), m.group(2)
        if rest not in ("|", ">", "|-", ">-"):
            scripts.append(rest)
            continue
        block = []
        for nxt in lines[i + 1:]:
            if nxt.strip() and len(nxt) - len(nxt.lstrip()) <= indent:
                break
            block.append(nxt)
        scripts.append("\n".join(block))
    return scripts


class PinTests(unittest.TestCase):
    def test_every_third_party_action_is_pinned_by_commit(self):
        self.assertTrue(FILES)
        for path in FILES:
            for ref in uses_lines(path.read_text(encoding="utf-8")):
                if ref.startswith(("./", "actions/")):
                    continue
                with self.subTest(file=path.name, uses=ref):
                    self.assertRegex(ref, PINNED)

    def test_each_action_is_pinned_to_one_commit_everywhere(self):
        # One bump moves them all, and the releases build with the commit CI tested.
        commits = {}
        for path in FILES:
            for ref in uses_lines(path.read_text(encoding="utf-8")):
                m = re.match(r"^([\w.-]+/[\w.-]+)(?:/[\w./-]+)?@([0-9a-f]{40})", ref)
                if m:
                    commits.setdefault(m.group(1), set()).add(m.group(2))
        self.assertTrue(commits)
        for action, shas in commits.items():
            with self.subTest(action=action):
                self.assertEqual(len(shas), 1, sorted(shas))

    def test_rust_toolchain_is_pinned_to_its_master_branch(self):
        # Upstream deletes and remakes its `stable` and per-version branches on
        # every update, so a commit of theirs stops being on any branch; master's
        # commits stay.
        for path in FILES:
            for ref in uses_lines(path.read_text(encoding="utf-8")):
                if ref.startswith("dtolnay/rust-toolchain@"):
                    with self.subTest(file=path.name, uses=ref):
                        self.assertRegex(ref, r"@[0-9a-f]{40} # master$")

    def test_rust_toolchain_always_names_its_toolchain(self):
        # Master's action requires `toolchain:`; naming it in every use also
        # keeps a job from getting another Rust than the pinned one.
        for path in FILES:
            lines = path.read_text(encoding="utf-8").split("\n")
            for i, line in enumerate(lines):
                if not re.match(r"^\s*(- )?uses: dtolnay/rust-toolchain@", line):
                    continue
                step = []
                for nxt in lines[i + 1:]:
                    if not nxt.strip() or nxt.lstrip().startswith("- "):
                        break
                    step.append(nxt)
                with self.subTest(file=path.name, line=i + 1):
                    self.assertRegex("\n".join(step), r"(?m)^\s+toolchain: \S+$")


def rust_versions():
    """{version: the files that install it}, from every `toolchain:` line."""
    versions = {}
    for path in FILES:
        for v in re.findall(r"(?m)^\s+toolchain: (\S+)$", path.read_text(encoding="utf-8")):
            versions.setdefault(v, set()).add(path.name)
    return versions


class OneRustTests(unittest.TestCase):
    """What ships is built by the compiler its tests ran on (#2158): CI, the web
    analyzer and the releases move to a new Rust together or not at all."""

    def test_every_toolchain_line_names_one_pinned_rust(self):
        versions = rust_versions()
        self.assertEqual(len(versions), 1, versions)
        self.assertRegex(next(iter(versions)), r"^\d+\.\d+\.\d+$")

    def test_a_job_that_runs_cargo_installs_the_pinned_rust(self):
        # Without the step it would get whatever Rust the runner image has.
        # `cargo audit` and `cargo install` don't build this repo's code.
        checked = 0
        for path in FILES:
            text = without_comments(path.read_text(encoding="utf-8"))
            # A composite action is one list of steps, so it counts as one job.
            for job, body in (jobs(text) if "\njobs:\n" in text else {"steps": text}).items():
                runs = "\n".join(run_scripts(body))
                with self.subTest(file=path.name, job=job):
                    self.assertNotRegex(runs, r"cargo \+|rustup (default|override)")
                    if re.search(r"\bcargo (?!install\b|audit\b)|\btauri (?:-- )?build\b", runs) or "tauri-apps/tauri-action@" in body:
                        checked += 1
                        self.assertIn("uses: dtolnay/rust-toolchain@", body)
        self.assertGreater(checked, 5)

    def test_the_commands_people_copy_name_the_same_rust(self):
        # A bump that misses one leaves someone formatting or linting with the
        # old Rust, and CI red on code their own check passed.
        # These files aren't in ci_changes.py's list for this job: a bump changes
        # a workflow, which runs everything, and a docs-only PR stays free of it
        # (the push to dev still checks it).
        pinned = next(iter(rust_versions()))
        docs = [p for p in (REPO / "docs").rglob("*.md") if "archive" not in p.parts]
        kit = (REPO / "tools" / "agent-kit").glob("*.md")
        named = re.compile(r"rustup (?:run|toolchain install) (\d\S+)|one pinned version \(([\d.]+)\)")
        found = 0
        for path in [REPO / "CLAUDE.md", *docs, *kit, *FILES]:
            for m in named.finditer(path.read_text(encoding="utf-8")):
                found += 1
                with self.subTest(file=path.name, text=m.group(0)):
                    self.assertEqual(m.group(1) or m.group(2), pinned)
        self.assertGreater(found, 5)


class DependabotTests(unittest.TestCase):
    def test_dependabot_reads_the_composite_actions(self):
        # Their SHA pins move only by Dependabot; if it skips them they freeze.
        text = (GITHUB / "dependabot.yml").read_text(encoding="utf-8")
        self.assertRegex(text, r'(?m)^    directories: \[.*"/\.github/actions/\*".*\]$')
        self.assertTrue(sorted((GITHUB / "actions").glob("*/action.yml")))


class ScriptInjectionTests(unittest.TestCase):
    def test_no_run_step_pastes_pr_author_text_into_its_script(self):
        for path in FILES:
            for script in run_scripts(path.read_text(encoding="utf-8")):
                with self.subTest(file=path.name, script=script[:80]):
                    self.assertNotRegex(script, AUTHOR_TEXT)


if __name__ == "__main__":
    unittest.main()
