"""Merge approved PRs into dev in groups of five, each group with one test run.

    python -I tools/agent-kit/merge_batch.py 2538 2539 2546 2487 2308 2387
    python -I tools/agent-kit/merge_batch.py 2538 2539 --dry-run
    python -I tools/agent-kit/merge_batch.py 2538 2539 --note "Both reworded one line; it keeps both."
    python -I tools/agent-kit/merge_batch.py 2538 2539 --skip-findings-check 2539   # owner's waiver only

merge_train.py gives every PR a full test run of its own, because each merge puts the rest
behind dev. This puts up to five on one branch, each as its own merge commit, opens one PR for
that branch, waits for its checks, and merges it. GitHub then marks each PR as merged, and
close_issues_on_dev.yml and the release notes treat it as if it had been merged alone (they read
the PR's own events and the "Merge pull request #N from ..." subject). For each group:
  1. every PR must be open, ready (not a draft), based on dev, green on its own required checks
     and have a finished `## Review findings` comment; its head commit is noted;
  2. the branch `batch/<numbers>` is built in a worktree beside the main checkout;
  3. it is pushed and its PR opened (never as a draft), then the checks the dev ruleset
     requires are waited for;
  4. everything in step 1 is checked again, heads included: GitHub marks a PR carried by another
     as merged even when that PR's own rules are not met, so nothing else would catch a late push;
  5. the PR is merged with a merge commit, and every PR in it must then read as merged.
It stops at the first problem and nothing in that group lands. Run the same command again to go
on: what is built, pushed or open is found and used.

A clash stops it with the merge open in the worktree. Solve it there, commit, run the same command
again; the PR text names the files joined by hand, and a join in code gets a review like any other
change (docs/pr_rules.md, "The review loop"). Or leave that PR out, in a later group.
A red check: re-run the job once if the test is known to be unsteady. Red again, run the command
with half the numbers, which finds the PR that breaks it.

GitHub is reached through `gh api` (REST) only, so it works where `gh pr` does not. It shares
merge_train.py's lock, so the two never merge at once.
"""
import argparse
import json
import re
import sys
import time
from dataclasses import dataclass
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import gh_util  # noqa: E402
import kit_paths  # noqa: E402
import merge_queue  # noqa: E402
import review_findings  # noqa: E402
from gh_util import ToolError  # noqa: E402
from merge_train import (  # noqa: E402
    BASE, CHECKS_TIMEOUT_SECS, FAIL, MAX_UPDATES_PER_PR, MERGED_TIMEOUT_SECS, PASS, POLL_INTERVAL_SECS,
    SHORT_POLL_SECS, checks_verdict, pr_numbers,
)

GROUP_SIZE = 5
SUBJECT = re.compile(r"^Merge pull request #(\d+) from ")
# What the REST API calls a check's result, in checks_verdict's words.
BUCKETS = {"success": "pass", "neutral": "pass", "skipped": "skipping", "cancelled": "cancel"}


class Stop(Exception):
    """The run stops here; the message says why and what to do."""


@dataclass(frozen=True)
class Member:
    """A PR of the group as it was when it was checked."""
    number: int
    title: str
    head: str
    branch: str  # owner/branch, as in GitHub's own merge subject


# --- Decisions (pure) --------------------------------------------------------------

def groups(prs, size=GROUP_SIZE):
    """`prs` in order, cut into groups of at most `size`."""
    return [prs[i:i + size] for i in range(0, len(prs), size)]


def newest_checks(check_runs):
    """{check name: bucket} from the REST check runs, the newest run of each name."""
    newest = {}
    for run in check_runs:
        if run["name"] not in newest or run["id"] > newest[run["name"]]["id"]:
            newest[run["name"]] = run
    return {name: "pending" if run["status"] != "completed" else BUCKETS.get(run["conclusion"], "fail")
            for name, run in newest.items()}


def merged_heads(log):
    """{PR number: the head merged} from `git log --first-parent --format=%P%x09%s` lines."""
    found = {}
    for line in log.splitlines():
        parents, _tab, subject = line.partition("\t")
        match = SUBJECT.match(subject)
        if match and len(parents.split()) == 2:
            found[int(match.group(1))] = parents.split()[1]
    return found


def branch_name(prs):
    return "batch/" + "-".join(str(n) for n in prs)


def pr_title(prs):
    return f"Merge {len(prs)} approved PRs together, tested in one run: " + ", ".join(f"#{n}" for n in prs)


def pr_body(members, joined, note):
    """The group PR's text. No closing keywords: each PR closes its own issues."""
    lines = ["Release note: none", "",
             "**Before:** each approved PR waited for a full test run of its own.", "",
             "**After:** these PRs share one run and go in together, each as its own merge commit:", ""]
    lines += [f"- #{m.number}: {m.title} (head {m.head[:9]})" for m in members]
    if joined:
        lines += ["", "Joined by hand, where two of them or dev changed the same lines:", ""]
        lines += [f"- #{n}: " + ", ".join(f"`{f}`" for f in files) for n, files in joined.items()]
    if note:
        lines += ["", note]
    lines += ["", "Each PR was reviewed on its own, and its findings comment is there. Their heads are checked again"
              " right before the merge.", ""]
    return "\n".join(lines)


# --- GitHub and git ------------------------------------------------------------------

class GitHub:
    """Every GitHub call, so the tests can swap in a fake."""

    def _get(self, path):
        return gh_util.gh_json(["api", f"repos/{{owner}}/{{repo}}/{path}"])

    def _pages(self, path, key=None):
        found, page = [], 1
        while True:
            data = self._get(f"{path}{'&' if '?' in path else '?'}per_page=100&page={page}")
            rows = data[key] if key else data
            found += rows
            if len(rows) < 100:
                return found
            page += 1

    def _send(self, method, path, **fields):
        args = ["api", "-X", method, f"repos/{{owner}}/{{repo}}/{path}"]
        for name, value in fields.items():
            args += ["-F" if isinstance(value, bool) else "-f", f"{name}={str(value).lower() if isinstance(value, bool) else value}"]
        return gh_util.gh_json(args)

    def required_checks(self):
        names = [c["context"] for rule in self._get(f"rules/branches/{BASE}")
                 if rule["type"] == "required_status_checks"
                 for c in rule["parameters"]["required_status_checks"]]
        if not names:
            raise ToolError(f"the {BASE} ruleset lists no required checks; refusing to merge on nothing")
        return names

    def pull(self, number):
        return self._get(f"pulls/{number}")

    def checks(self, sha):
        return newest_checks(self._pages(f"commits/{sha}/check-runs", "check_runs"))

    def findings_inputs(self, number):
        """(comments oldest first, commit hashes): what review_findings reads."""
        comments = [{"body": c["body"], "createdAt": c["created_at"], "authorAssociation": c["author_association"],
                     "isMinimized": False} for c in self._pages(f"issues/{number}/comments")]
        commits = {c["sha"] for c in self._pages(f"pulls/{number}/commits")}
        return review_findings.comments_from_view({"comments": comments}), commits

    def open_pr(self, branch):
        """The open PR of this repo's `branch` into dev, or None."""
        for pr in self._pages(f"pulls?state=open&base={BASE}"):
            if pr["head"]["ref"] == branch and (pr["head"]["repo"] or {}).get("full_name") == pr["base"]["repo"]["full_name"]:
                return pr
        return None

    def create_pr(self, branch, title, body):
        return self._send("POST", "pulls", title=title, body=body, head=branch, base=BASE, draft=False)

    def update_pr(self, number, title, body):
        self._send("PATCH", f"pulls/{number}", title=title, body=body)

    def merge(self, number, sha):
        self._send("PUT", f"pulls/{number}/merge", merge_method="merge", sha=sha)


class Git:
    """The group branch in a worktree of its own, beside the main checkout."""

    def __init__(self, tree=None):
        self.tree = Path(tree or kit_paths.main_checkout().parent / "wt-merge-batch")

    def _in_tree(self, *args):
        return gh_util.run(["git", *args], cwd=self.tree).strip()

    def fetch(self, prs):
        refs = [f"+refs/heads/{BASE}:refs/remotes/origin/{BASE}"]
        gh_util.git(["fetch", "--quiet", "origin", *refs, *(f"refs/pull/{n}/head" for n in prs)])

    def open_branch(self, branch):
        """Checks `branch` out in the worktree: as it is, or new from dev."""
        if not self.tree.exists():
            gh_util.git(["worktree", "prune"])
            gh_util.git(["worktree", "add", "--quiet", "--detach", str(self.tree), f"origin/{BASE}"])
        if self.clash():
            raise Stop(f"a merge is still open in {self.tree} ({', '.join(self.clash())}): solve and commit it,"
                       " or `git merge --abort` there")
        if self._in_tree("status", "--porcelain", "--untracked-files=no"):
            raise Stop(f"{self.tree} holds changes that aren't committed")
        known = gh_util.git(["branch", "--list", branch]).strip()
        self._in_tree("switch", "--quiet", *([branch] if known else ["-c", branch, f"origin/{BASE}"]))

    def clash(self):
        """The files a half-done merge still has to join."""
        return self._in_tree("diff", "--name-only", "--diff-filter=U").splitlines()

    def merged(self):
        return merged_heads(self._in_tree("log", "--first-parent", "--format=%P%x09%s", f"origin/{BASE}..HEAD"))

    def merge(self, commit, subject):
        """Merges `commit`; the clashing files, with the merge left open, or []."""
        try:
            self._in_tree("merge", "--quiet", "--no-ff", "-m", subject, commit)
        except ToolError:
            files = self.clash()
            if not files:
                raise
            return files
        return []

    def joined(self):
        """{PR number: files} of the merges git could not have made by itself."""
        found = {}
        log = self._in_tree("log", "--first-parent", "--reverse", "--format=%H%x09%s", f"origin/{BASE}..HEAD")
        for line in log.splitlines():
            commit, _tab, subject = line.partition("\t")
            match = SUBJECT.match(subject)
            files = match and self._in_tree("show", "--remerge-diff", "--format=", "--name-only", commit)
            if files:
                found[int(match.group(1))] = files.splitlines()
        return found

    def has_dev(self):
        return self._in_tree("rev-list", "--count", f"HEAD..origin/{BASE}") == "0"

    def head(self):
        return self._in_tree("rev-parse", "HEAD")

    def push(self, branch):
        self._in_tree("push", "--quiet", "origin", f"HEAD:refs/heads/{branch}")

    def clean_up(self, branch):
        gh_util.git(["worktree", "remove", str(self.tree)])
        gh_util.git(["branch", "--quiet", "-D", branch])


# --- One group -------------------------------------------------------------------------

@dataclass
class Options:
    waived: frozenset = frozenset()
    note: str = ""
    interval_secs: float = POLL_INTERVAL_SECS
    timeout_secs: float = CHECKS_TIMEOUT_SECS


class Batch:
    def __init__(self, github, git, options, clock=time.monotonic, sleep=time.sleep, out=print):
        self.github, self.git, self.opt = github, git, options
        self.clock, self.sleep, self.out = clock, sleep, out

    def check_members(self, prs):
        """Every PR of the group as a Member, or Stop naming each one that isn't ready."""
        members, problems = [], []
        for number in prs:
            pull = self.github.pull(number)
            problem = self.problem(number, pull)
            if problem:
                problems.append(f"#{number} {problem}")
            members.append(Member(number, pull["title"], pull["head"]["sha"], pull["head"]["label"].replace(":", "/", 1)))
        if problems:
            raise Stop("; ".join(problems))
        return members

    def problem(self, number, pull):
        """Why this PR can't go into a group, or None."""
        if pull["state"] != "open":
            return "is merged already" if pull.get("merged") else "is closed"
        if pull["draft"]:
            return "is a draft"
        if pull["base"]["ref"] != BASE:
            return f"targets {pull['base']['ref']}, not {BASE}"
        verdict, names = checks_verdict(self.required, self.github.checks(pull["head"]["sha"]))
        if verdict != PASS:
            return f"has no green run of its own ({', '.join(names)})"
        if number in self.opt.waived:
            self.out(f"#{number}: review-findings check WAIVED by the owner")
            return None
        findings = review_findings.findings_problem(*self.github.findings_inputs(number))
        return f"{findings} (docs/pr_rules.md, review findings)" if findings else None

    def dry_run(self, prs):
        self.required = self.github.required_checks()
        for member in self.check_members(prs):
            self.out(f"would merge #{member.number}: {member.title} (head {member.head[:9]})")

    def run(self, prs):
        self.required = self.github.required_checks()
        members = self.check_members(prs)
        branch = branch_name(prs)
        self.git.fetch(prs)
        self.git.open_branch(branch)
        self.build(members, branch)
        for _update in range(MAX_UPDATES_PER_PR + 1):
            head = self.git.head()
            number = self.publish(members, branch)
            self.wait_for_green(number, head)
            if [m.head for m in self.check_members(prs)] != [m.head for m in members]:
                raise Stop(f"a PR changed while the tests ran: delete the branch {branch} and run this again")
            self.git.fetch(prs)
            if self.git.has_dev():
                break
            self.out(f"{BASE} moved while the checks ran; taking it in and testing again")
            self.take_in_dev()
        else:
            raise Stop(f"{BASE} kept moving; updated {MAX_UPDATES_PER_PR} times without a current green run")
        self.github.merge(number, head)
        self.confirm_merged([number, *prs])
        self.git.clean_up(branch)
        self.out(f"#{number} merged, with " + ", ".join(f"#{n}" for n in prs))

    def build(self, members, branch):
        done = self.git.merged()
        for member in members:
            if done.get(member.number, member.head) != member.head:
                raise Stop(f"#{member.number} has new commits since {branch} was built: delete that branch and"
                           " run this again")
        for member in members:
            if member.number in done:
                continue
            files = self.git.merge(member.head, f"Merge pull request #{member.number} from {member.branch}")
            if files:
                raise Stop(f"#{member.number} clashes in {', '.join(files)}: solve it in {self.git.tree}, commit with"
                           " the message git offers and run this again, or leave that PR out")
            self.out(f"#{member.number} joined")
        if not self.git.has_dev():
            self.take_in_dev()

    def take_in_dev(self):
        files = self.git.merge(f"origin/{BASE}", f"Merge {BASE} into the group")
        if files:
            raise Stop(f"{BASE} now clashes in {', '.join(files)}: solve it in {self.git.tree}, commit and run this again")

    def publish(self, members, branch):
        """Pushes the branch and opens its PR, or brings the open one up to date. Its number."""
        self.git.push(branch)
        numbers = [m.number for m in members]
        title, body = pr_title(numbers), pr_body(members, self.git.joined(), self.opt.note)
        pr = self.github.open_pr(branch)
        if pr:
            self.github.update_pr(pr["number"], title, body)
        else:
            pr = self.github.create_pr(branch, title, body)
        self.out(f"#{pr['number']} holds the group; waiting for its checks")
        return pr["number"]

    def wait_for_green(self, number, head):
        deadline, last = self.clock() + self.opt.timeout_secs, None
        while True:
            verdict, names = checks_verdict(self.required, self.github.checks(head))
            if verdict == PASS:
                return
            if verdict == FAIL:
                raise Stop(f"#{number} has a red check ({', '.join(names)}): nothing was merged. Re-run it once if that"
                           " test is known to be unsteady, else run this with half the numbers")
            if names != last:
                self.out(f"waiting on {', '.join(names)}")
                last = names
            if self.clock() >= deadline:
                raise Stop(f"timed out after {self.opt.timeout_secs / 60:.0f} min waiting on {', '.join(names)}")
            self.sleep(self.opt.interval_secs)

    def confirm_merged(self, prs):
        deadline = self.clock() + MERGED_TIMEOUT_SECS
        while True:
            left = [n for n in prs if not self.github.pull(n).get("merged")]
            if not left:
                return
            if self.clock() >= deadline:
                raise Stop("the group is merged, but GitHub does not show " + ", ".join(f"#{n}" for n in left)
                           + " as merged: check them by hand")
            self.sleep(SHORT_POLL_SECS)


def main(argv=None, github=None, git=None, store=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("prs", nargs="+", type=int, help="PR numbers, merged in this order, five to a group")
    ap.add_argument("--dry-run", action="store_true", help="check the PRs and change nothing")
    ap.add_argument("--note", default="", help="a sentence for the group PR's text, on a clash joined by hand")
    ap.add_argument("--skip-findings-check", type=pr_numbers, action="extend", default=[], metavar="N[,M]",
                    help="waive the review-findings check for these PRs only; only when the owner says so")
    args = ap.parse_args(argv)
    prs = list(dict.fromkeys(args.prs))
    batch = Batch(github or GitHub(), git or Git(), Options(frozenset(args.skip_findings_check), args.note))
    store = store or merge_queue.QueueStore(merge_queue.default_dir())
    locked = False
    try:
        merged = [n for n in prs if batch.github.pull(n).get("merged")]
        if merged:
            print("Merged already: " + ", ".join(f"#{n}" for n in merged))
        prs = [n for n in prs if n not in merged]
        if not args.dry_run:
            if store.peek()["pending"]:
                raise Stop("merge_train.py still has PRs queued: finish or remove them first (merge_train.py status)")
            locked = store.acquire([])[0]
            if not locked:
                raise Stop("a merge train is running: wait for it")
        for group in groups(prs):
            print("group: " + ", ".join(f"#{n}" for n in group))
            batch.dry_run(group) if args.dry_run else batch.run(group)
    except (Stop, ToolError, json.JSONDecodeError) as e:
        print(f"STOP: {e}")
        return 1
    finally:
        if locked:
            store.release()
    return 0


if __name__ == "__main__":
    sys.exit(main())
