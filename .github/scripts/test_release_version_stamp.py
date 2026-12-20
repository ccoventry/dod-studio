"""The release workflows' version stamp reaches all three manifests (#2189).

The experimental stamp once set its version as a plain shell variable that the
`node -e` script never saw, so tauri.conf.json and package.json lost their
version and nothing failed. These run each workflow's stamp step as written, in
a scratch copy of the three files, with the step's `env:` filled in.

    python -m unittest discover -s .github/scripts -p "test_*.py"
"""

import json
import os
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent.parent
WORKFLOWS = REPO / ".github" / "workflows"
MANIFESTS = ("studio/src-tauri/tauri.conf.json", "studio/package.json", "studio/src-tauri/Cargo.toml")

# Each release workflow's stamp step, and what its `env:` expressions stand for here.
STEPS = {
    "release_experimental.yml": ("Set experimental build version", "0.11.0-42"),
    "release_stable.yml": ("Set release version", "0.11.7"),
}
INPUTS = {
    "${{ github.event.inputs.version }}": "0.11.0",
    "${{ steps.version.outputs.RELEASE_VERSION }}": "0.11.7",
}


def step(workflow, name):
    """(env, script) of the step called `name`: its `env:` map and its `run: |` block."""
    lines = (WORKFLOWS / workflow).read_text(encoding="utf-8").split("\n")
    start = lines.index(f"      - name: {name}")
    body = []
    for line in lines[start + 1:]:
        if line.startswith("      - ") or (line.strip() and not line.startswith("        ")):
            break
        body.append(line)
    env, script, section = {}, [], None
    for line in body:
        if re.match(r"^        \S", line):
            section = line.strip().split(":", 1)[0]
            continue
        if section == "env" and line.strip():
            key, value = line.strip().split(": ", 1)
            env[key] = INPUTS[value.strip()]
        elif section == "run":
            script.append(line[10:])
    return env, "\n".join(script)


@unittest.skipUnless(shutil.which("node") and shutil.which("bash"), "needs node and bash")
class StampTests(unittest.TestCase):
    def run_step(self, workflow, edit=None):
        """Run `workflow`'s stamp step in a scratch copy; (finished process, {manifest: text})."""
        env, script = step(workflow, STEPS[workflow][0])
        with tempfile.TemporaryDirectory() as tmp:
            for rel in MANIFESTS:
                (Path(tmp) / rel).parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(REPO / rel, Path(tmp) / rel)
            if edit:
                edit(Path(tmp))
            env = {**os.environ, **env, "GITHUB_RUN_NUMBER": "42", "GITHUB_OUTPUT": str(Path(tmp) / "out")}
            # GitHub runs a `shell: bash` step as `bash --noprofile --norc -eo pipefail`.
            done = subprocess.run(
                ["bash", "--noprofile", "--norc", "-eo", "pipefail", "-c", script],
                cwd=tmp, env=env, capture_output=True, text=True,
            )
            return done, {rel: (Path(tmp) / rel).read_text(encoding="utf-8") for rel in MANIFESTS}

    def test_each_release_stamps_its_version_into_all_three_manifests(self):
        for workflow, (_, version) in STEPS.items():
            with self.subTest(workflow=workflow):
                done, read = self.run_step(workflow)
                self.assertEqual(done.returncode, 0, done.stderr)
                for rel in MANIFESTS[:2]:
                    self.assertEqual(json.loads(read[rel]).get("version"), version, rel)
                self.assertRegex(read[MANIFESTS[2]], rf'(?m)^version = "{re.escape(version)}"$')

    def test_a_stamp_that_does_not_land_fails_the_step(self):
        # A Cargo.toml with no top-level version line: sed changes nothing, so
        # the step must fail rather than build with the old version.
        def drop_cargo_version(tmp):
            cargo = tmp / MANIFESTS[2]
            cargo.write_text(re.sub(r"(?m)^version = .*\n", "", cargo.read_text(encoding="utf-8")))

        for workflow in STEPS:
            with self.subTest(workflow=workflow):
                done, _ = self.run_step(workflow, drop_cargo_version)
                self.assertNotEqual(done.returncode, 0)
                self.assertIn("lacks version", done.stdout)

if __name__ == "__main__":
    unittest.main()
