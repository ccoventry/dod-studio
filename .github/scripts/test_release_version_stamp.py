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
    "${{ github.event.inputs.ref }}": "",
    "${{ steps.version.outputs.RELEASE_VERSION }}": "0.11.7",
    "${{ secrets.GITHUB_TOKEN }}": "",
}
# Each release workflow's step that checks the version input, and the variable
# that carries the input there.
VERSION_CHECKS = {
    "release_experimental.yml": ("Check the version input", "RELEASE_VERSION"),
    "release_stable.yml": ("Compute release version", "MANUAL_VERSION"),
}

# release_experimental.yml's comparison with the release that is out.
COMPARE = "Check the version is above the current experimental release"
NO_RELEASE = 'gh() { echo "gh: Not Found (HTTP 404)" >&2; return 1; }\n'


def gh(manifest, name="DoD Studio (experimental)"):
    """A `gh` that answers with a release called `name`, whose latest.json names
    version `manifest`, or that has none."""
    download = "return 1" if manifest is None else f"echo '{json.dumps({'version': manifest})}'"
    return f'gh() {{ if [ "$1" = api ]; then echo "{name}"; else {download}; fi; }}\n'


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
    def run_step(self, workflow, edit=None, name=None, env_over=None, stand_ins=""):
        """Run `workflow`'s stamp step (or step `name`) in a scratch copy; (finished process, {manifest: text}).

        `stand_ins`: bash functions put before the script, for a command it calls."""
        env, script = step(workflow, name or STEPS[workflow][0])
        env.update(env_over or {})
        with tempfile.TemporaryDirectory() as tmp:
            for rel in MANIFESTS:
                (Path(tmp) / rel).parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(REPO / rel, Path(tmp) / rel)
            # On the line of the versions below, whatever line the repo is on.
            cargo = Path(tmp) / MANIFESTS[2]
            cargo.write_text(re.sub(r'(?m)^version = ".*"', 'version = "0.11.0"', cargo.read_text(encoding="utf-8")), encoding="utf-8")
            if edit:
                edit(Path(tmp))
            env = {**os.environ, **env, "GITHUB_RUN_NUMBER": "42", "GITHUB_OUTPUT": str(Path(tmp) / "out")}
            # GitHub runs a `shell: bash` step as `bash --noprofile --norc -eo pipefail`.
            done = subprocess.run(
                ["bash", "--noprofile", "--norc", "-eo", "pipefail", "-c", stand_ins + script],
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

    def test_a_version_that_is_not_x_y_z_is_refused_before_the_build(self):
        # Blank (experimental only: stable computes a version when it's blank),
        # a leading `v`, a space, and two parts all fail the check, which runs
        # before the hook DLL is built or experimental-latest is deleted.
        bad = {
            "release_experimental.yml": ["", "v0.11.0", " 0.11.0", "0.11"],
            "release_stable.yml": ["v0.11.0", " 0.11.0", "0.11"],
        }
        for workflow, (name, var) in VERSION_CHECKS.items():
            text = (WORKFLOWS / workflow).read_text(encoding="utf-8")
            self.assertLess(text.index(f"- name: {name}"), text.index("- name: Build goldsrc-hooks"), workflow)
            for version in bad[workflow]:
                with self.subTest(workflow=workflow, version=version):
                    done, _ = self.run_step(workflow, name=name, env_over={var: version})
                    self.assertNotEqual(done.returncode, 0)
                    self.assertIn("is not X.Y.Z", done.stdout)
            with self.subTest(workflow=workflow, version="0.11.0"):
                done, _ = self.run_step(workflow, name=name, env_over={var: "0.11.0"})
                self.assertEqual(done.returncode, 0, done.stdout + done.stderr)

    def compare(self, version, stand_ins):
        """The comparison step for `version` in run 42, with `stand_ins` for `gh`."""
        return self.run_step("release_experimental.yml", name=COMPARE, env_over={"RELEASE_VERSION": version}, stand_ins=stand_ins)[0]

    def test_an_experimental_version_must_be_above_the_current_one(self):
        # Studio refuses a lower version on the build's own channel (#2163), so
        # such a build would never reach experimental users. The run is 42.
        text = (WORKFLOWS / "release_experimental.yml").read_text(encoding="utf-8")
        self.assertLess(text.index(f"- name: {COMPARE}"), text.index("- name: Build goldsrc-hooks"))
        cases = [
            # (current release's version or None, version input, passes)
            ("0.11.0-41", "0.11.0", True),
            ("0.11.0-42", "0.11.0", False),
            ("0.11.0-43", "0.11.0", False),
            ("0.11.1-9", "0.11.0", False),
            ("0.9.9-99", "0.11.0", True),
            (None, "0.11.0", True),
        ]
        for current, version, passes in cases:
            with self.subTest(current=current, version=version):
                done = self.compare(version, NO_RELEASE if current is None else gh(manifest=current))
                self.assertEqual(done.returncode == 0, passes, done.stdout + done.stderr)
                if not passes:
                    self.assertIn("::error::", done.stdout)

    def test_a_run_that_published_already_is_told_to_start_a_new_one(self):
        # A re-run keeps its run number, so its version is the published one.
        done = self.compare("0.11.0", gh(manifest="0.11.0-42"))
        self.assertIn("start a new run", done.stdout)
        self.assertNotIn("Enter a version", done.stdout)

    def test_a_release_without_its_manifest_is_compared_by_its_name(self):
        # What a run that died while uploading leaves behind.
        for named, passes in (("0.11.0-41", True), ("0.11.1-41", False)):
            with self.subTest(named=named):
                done = self.compare("0.11.0", gh(manifest=None, name=f"DoD Studio {named} (experimental)"))
                self.assertEqual(done.returncode == 0, passes, done.stdout + done.stderr)
                if not passes:
                    self.assertIn(f"not above the current experimental release, {named}", done.stdout)

    def test_no_release_to_compare_with_says_what_to_check(self):
        # Also what a run that failed after deleting the old release leaves.
        done = self.compare("0.11.0", NO_RELEASE)
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
        self.assertIn("::warning::", done.stdout)
        self.assertIn("at least as high", done.stdout)

    def test_a_current_experimental_release_that_cannot_be_read_stops_the_run(self):
        # Neither may read as "no release yet", which skips the comparison.
        cases = {
            "Could not look up experimental-latest": 'gh() { echo "gh: Bad Gateway (HTTP 502)" >&2; return 1; }\n',
            "Could not read which version experimental-latest is": gh(manifest=None, name="Something else"),
        }
        for message, stand_in in cases.items():
            with self.subTest(message):
                done = self.compare("0.11.0", stand_in)
                self.assertNotEqual(done.returncode, 0)
                self.assertIn("::error::", done.stdout)
                self.assertIn(message, done.stdout)

    def test_a_version_of_another_line_is_refused(self):
        # Typed too high, it can't be taken back: Studio refuses every release
        # up to it (#2163). The scratch Cargo.toml is on 0.11.
        cases = {
            "release_experimental.yml": {"0.11.9": True, "0.12.0": True, "0.13.0": False, "0.110.0": False, "0.10.9": False, "1.11.0": False},
            "release_stable.yml": {"0.11.9": True, "0.12.0": False, "0.110.0": False, "0.10.9": False, "1.11.0": False},
        }
        for workflow, versions in cases.items():
            name, var = VERSION_CHECKS[workflow]
            for version, passes in versions.items():
                with self.subTest(workflow=workflow, version=version):
                    done, _ = self.run_step(workflow, name=name, env_over={var: version})
                    self.assertEqual(done.returncode == 0, passes, done.stdout + done.stderr)
                    if not passes:
                        self.assertIn("Check the number", done.stdout)

    def test_a_rebuild_of_a_published_release_keeps_its_own_version(self):
        # `ref` is that release's tag, whose Cargo.toml may be on another line.
        name, var = VERSION_CHECKS["release_stable.yml"]
        done, _ = self.run_step("release_stable.yml", name=name, env_over={var: "0.2.0", "REF": "v0.2.0"})
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)


if __name__ == "__main__":
    unittest.main()
