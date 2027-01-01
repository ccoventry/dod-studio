"""Merge approved PRs into dev, or a release branch, in groups of five, each group with one test run.

    python -I tools/agent-kit/merge_batch.py 2538 2539 2546 2487 2308 2387
    python -I tools/agent-kit/merge_batch.py 2538 2539 --dry-run
    python -I tools/agent-kit/merge_batch.py 2538 2539 --into release/0.3.2          # dev without it
    python -I tools/agent-kit/merge_batch.py 2538 2539 --note "Both reworded one line; it keeps both."
    python -I tools/agent-kit/merge_batch.py 2538 2539 --joins-reviewed 1a2b3c4      # see "By hand"
    python -I tools/agent-kit/merge_batch.py 2538 2539 --rebuild                     # start the group again
    python -I tools/agent-kit/merge_batch.py 2538 2539 --skip-findings-check 2539   # owner's waiver only

merge_train.py gives every PR a full test run of its own, because each merge puts the rest
behind dev. This puts up to five on one branch, each as its own merge commit, opens one PR for
that branch, waits for its checks, and merges it. GitHub then marks each PR as merged, and
close_issues_on_dev.yml and the release notes treat it as if it had been merged alone (they read
the PR's own events and the "Merge pull request #N from ..." subject). Every PR of every group
is checked before the first one is built. For each group:
  1. every PR must be open, ready (not a draft), based on the run's one branch (dev, or what
     --into names), green on its own required checks and have a finished `## Review findings`
     comment; its head commit is noted;
  2. the branch `batch/<numbers>` is built in a worktree beside the main checkout;
  3. it is pushed and its PR opened (never as a draft), then the checks the ruleset of
     that branch requires are waited for;
  4. everything in step 1 is checked again, heads included: GitHub marks a PR carried by another
     as merged even when that PR's own rules are not met, so nothing else would catch a late push.
     The group's own PR must still target that branch too;
  5. the PR is merged with a merge commit, and every PR in it must then read as merged.
It stops at the first problem; up to step 4 nothing in that group has landed then. Run the same
command again, from the main checkout, to go on: what is built, pushed or open is found and used,
from another clone too.

Into a release branch, a PR that brings commits of dev which neither that branch nor main has is
refused: its branch was made from dev, and would bring dev's new work into the release
(docs/versioning_and_releases.md, "Release branches").

By hand: a clash stops it with the merge open in the worktree. Solve it there, commit with the
message git offers, run the same command again. Or leave that PR out, in a later group. The PR
text lists every clash joined by hand and every commit of the branch's own, with their files. When
one of them touches more than Markdown it is opened but not merged: that change gets a review
(docs/pr_rules.md, "The review loop"), and `--joins-reviewed <commit>` then names the commit that
was read. A merge of a PR that isn't in the group is refused.
A red check: re-run the job once if the test is known to be unsteady. Red again, close the group's
PR and run the command with half the numbers, which finds the PR that breaks it.

GitHub is reached through `gh api` (REST) only, so it works where `gh pr` does not. In one clone
it shares merge_train.py's lock, so the two never merge at once; between clones the ruleset's
"up to date" rule keeps an untested mix out.
"""
import argparse
import itertools
import json
import re
import subprocess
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
    SHORT_POLL_SECS, FindingsCheck, Gh, checks_verdict, not_queued, not_queued_line, pr_numbers,
)

GROUP_SIZE = 5
SUBJECT = re.compile(r"^Merge pull request #(\d+) from ")
# What the REST API calls a check's result, in checks_verdict's words.
BUCKETS = {"success": "pass", "neutral": "pass", "skipped": "skipping", "cancelled": "cancel"}
TOOL = "merge_batch.py"
RELEASE_BRANCH = re.compile(r"release/[0-9]+\.[0-9]+\.[0-9]+")
NOTE = re.compile(r"<!-- note -->\n(.*?)\n<!-- /note -->", re.S)


class Stop(Exception):
    """The run stops here; the message says why and what to do."""


@dataclass(frozen=True)
class Member:
    """A PR of the group as it was when it was checked."""
    number: int
    title: str
    head: str
    branch: str  # owner/branch, as in GitHub's own merge subject


@dataclass(frozen=True)
class ByHand:
    """A change on the group branch that no PR of it brought: a clash joined by hand, or a
    commit of the branch's own."""
    commit: str
    what: str  # "#12", the branch merged into, or the commit's subject
    files: tuple

    def is_docs(self):
        return all(name.endswith(".md") for name in self.files)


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


def pr_title(prs, base=BASE):
    if len(prs) == 1:
        return f"Merge #{prs[0]}, tested on the newest {base}"
    return f"Merge {len(prs)} approved PRs together, tested in one run: " + ", ".join(f"#{n}" for n in prs)


def as_code(text):
    """`text` as inline code, which no reader of closing keywords or @names looks into."""
    return "`" + text.replace("`", "'") + "`"


def few(commits, most=3):
    """The first of `commits`, and how many more there are."""
    more = len(commits) - most
    return ", ".join(commits[:most]) + (f" and {more} more" if more > 0 else "")


def note_of(body):
    """The --note in a group PR's text, so that a later run keeps it."""
    match = NOTE.search((body or "").replace("\r\n", "\n"))
    return match.group(1) if match else ""


def pr_body(members, by_hand=(), note="", waived=(), base=BASE):
    """The group PR's text. A title goes in as code: one that says "Fixes #12" would close #12
    from here, and each PR closes its own issues."""
    lines = ["Release note: none", "",
             "**Before:** each approved PR waited for a full test run of its own.", "",
             "**After:** these PRs share one run and go in together, each as its own merge commit:", ""]
    lines += [f"- #{m.number}: {as_code(m.title)} (head {m.head[:9]})" for m in members]
    if by_hand:
        lines += ["", f"Changed by hand on this branch (a clash between two of them or with {base}, or a commit of its"
                  " own):", ""]
        lines += [f"- {h.what if re.fullmatch('#[0-9]+', h.what) else as_code(h.what)} in {h.commit[:9]}: "
                  + (", ".join(as_code(f) for f in h.files) or "no files") for h in by_hand]
    if note:
        lines += ["", "<!-- note -->", note, "<!-- /note -->"]
    waived = [m.number for m in members if m.number in waived]
    lines += ["", "Each PR was reviewed on its own, and its findings comment is there"
              + (", except " + ", ".join(f"#{n}" for n in waived) + ", which the owner let through without that check"
                 if waived else "")
              + ". Their heads are checked again right before the merge.", ""]
    return "\n".join(lines)


# --- GitHub and git ------------------------------------------------------------------

class GitHub(Gh):
    """Every GitHub call, so the tests can swap in a fake. The train's `Gh` has the reads both
    need (required checks, issue facts), which are `gh api` calls already."""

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

    def pull(self, number):
        return self._get(f"pulls/{number}")

    def checks(self, sha):
        return newest_checks(self._pages(f"commits/{sha}/check-runs", "check_runs"))

    def findings_inputs(self, number):
        """(comments oldest first, commit hashes): what review_findings reads. REST says null for a
        comment nobody hid; without that key it can't be told, so it counts as hidden."""
        comments = [{"body": c["body"], "createdAt": c["created_at"], "authorAssociation": c["author_association"],
                     "isMinimized": bool(c.get("minimized", True))} for c in self._pages(f"issues/{number}/comments")]
        commits = {c["sha"] for c in self._pages(f"pulls/{number}/commits")}
        return review_findings.comments_from_view({"comments": comments}), commits

    def open_pr(self, branch, base):
        """The open PR of this repo's `branch` into `base`, or None."""
        for pr in self._pages(f"pulls?state=open&base={base}"):
            if pr["head"]["ref"] == branch and (pr["head"]["repo"] or {}).get("full_name") == pr["base"]["repo"]["full_name"]:
                return pr
        return None

    def create_pr(self, branch, base, title, body):
        return self._send("POST", "pulls", title=title, body=body, head=branch, base=base, draft=False)

    def update_pr(self, number, title, body):
        self._send("PATCH", f"pulls/{number}", title=title, body=body)

    def merge(self, number, sha):
        self._send("PUT", f"pulls/{number}/merge", merge_method="merge", sha=sha)


class Git:
    """The group branch in a worktree of its own, beside the main checkout. `base` is the branch the
    group goes into, for the whole run."""

    def __init__(self, tree=None, base=BASE):
        self.base = base
        self.tree = Path(tree or kit_paths.main_checkout().parent / "wt-merge-batch")

    def _in_tree(self, *args):
        return gh_util.run(["git", *args], cwd=self.tree).strip()

    def fetch(self, prs):
        bases = [BASE] if self.base == BASE else [self.base, BASE, "main"]  # the others for dev_work
        refs = [f"+refs/heads/{b}:refs/remotes/origin/{b}" for b in bases]
        gh_util.git(["fetch", "--quiet", "origin", *refs, *(f"refs/pull/{n}/head" for n in prs)])

    def dev_work(self, head):
        """The commits of dev in `head` that neither the release branch nor main has, newest first, as
        "hash subject"."""
        shared = gh_util.git(["merge-base", "--all", head, f"origin/{BASE}"]).split()
        return gh_util.git(["log", "--abbrev=9", "--format=%h %s", *shared, "--not", f"origin/{self.base}",
                            "origin/main"]).splitlines()

    def is_worktree(self):
        """Whether the folder is a worktree of this clone, and not only a folder of that name. Git
        lists one whose own `.git` file is gone too; commands in it would reach the repo around it."""
        listed = gh_util.git(["worktree", "list", "--porcelain"]).splitlines()
        return (self.tree / ".git").is_file() and any(Path(line[len("worktree "):]).resolve() == self.tree.resolve()
                   for line in listed if line.startswith("worktree "))

    def holds_file(self, file):
        """Whether `file` is in the folder. The script can't delete the folder it runs from."""
        return Path(file).resolve().is_relative_to(self.tree.resolve())

    def open_tree(self):
        """The worktree, made when it isn't there, with nothing half-done in it."""
        if not self.tree.exists():
            gh_util.git(["worktree", "prune"])
            gh_util.git(["worktree", "add", "--quiet", "--detach", str(self.tree), f"origin/{self.base}"])
        elif not self.is_worktree():
            raise Stop(f"{self.tree} is in the way: it is not a worktree of this clone. Look at what it holds, then"
                       " move or delete it")
        if self.clash():
            raise Stop(f"a merge is still open in {self.tree} ({', '.join(self.clash())}): solve and commit it,"
                       " or `git merge --abort` there")
        if self._in_tree("status", "--porcelain", "--untracked-files=no"):
            raise Stop(f"{self.tree} holds changes that aren't committed")
        if self._in_tree("rev-list", "--count", "HEAD", "--not", "--branches", "--remotes") != "0":
            raise Stop(f"{self.tree} holds commits that are on no branch: keep them with `git branch <name>` there,"
                       f" or let them go with `git switch --detach origin/{self.base}`")

    def pushed(self, branch):
        """The commit GitHub has for `branch`, fetched, or None."""
        line = gh_util.git(["ls-remote", "origin", f"refs/heads/{branch}"]).split()
        if not line:
            return None
        gh_util.git(["fetch", "--quiet", "origin", f"refs/heads/{branch}"])
        return line[0]

    def known(self, branch):
        return bool(gh_util.git(["branch", "--list", branch]).strip())

    def holds(self, commit, tip="HEAD"):
        """Whether `commit` is in `tip`'s history."""
        return self._in_tree("rev-list", "--count", f"{tip}..{commit}") == "0"

    def open_branch(self, branch):
        """Checks `branch` out in the worktree: as it is here or on GitHub, or new from the base."""
        self.open_tree()
        pushed = self.pushed(branch)
        if self.known(branch):
            self._in_tree("switch", "--quiet", branch)
        else:
            self._in_tree("switch", "--quiet", "--no-track", "-c", branch, pushed or f"origin/{self.base}")
        if pushed and not self.holds(pushed):
            if not self.holds("HEAD", pushed):
                raise Stop(f"{branch} here and on GitHub have gone apart: look at both, or start again with --rebuild"
                           " --drop-joins")
            self._in_tree("merge", "--quiet", "--ff-only", pushed)

    def drop_branch(self, branch):
        """Deletes the group branch here and on GitHub, which closes its PR."""
        self._in_tree("switch", "--quiet", "--detach", f"origin/{self.base}")
        if self.known(branch):
            gh_util.git(["branch", "--quiet", "-D", branch])
        if self.pushed(branch):
            gh_util.git(["push", "--quiet", "origin", "--delete", branch])

    def clash(self):
        """The files a half-done merge still has to join."""
        return self._in_tree("diff", "--name-only", "--diff-filter=U").splitlines()

    def merged(self):
        return merged_heads(self._in_tree("log", "--first-parent", "--format=%P%x09%s", f"origin/{self.base}..HEAD"))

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

    def clashed(self, commit):
        """The files git can't join by itself when it makes the merge `commit` again. A binary file, or
        one deleted on one side, that was kept as git left it shows in no diff."""
        cmd = ["git", "merge-tree", "--write-tree", "--name-only", "--no-messages", f"{commit}^1", f"{commit}^2"]
        done = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8", errors="replace", cwd=self.tree)
        if done.returncode not in (0, 1):
            raise ToolError(f"{' '.join(cmd)} failed ({done.returncode}; it needs git 2.38 or later):"
                            f" {done.stderr.strip()[:400]}")
        return done.stdout.splitlines()[1:]  # the first line is the tree

    def by_hand(self, heads):
        """Every ByHand of the branch, oldest first. `heads` is {PR number: head} of the group; a
        merge of anything else but the base stops the run, as it would land unchecked."""
        found = []
        log = self._in_tree("log", "--first-parent", "--reverse", "--format=%H%x09%P%x09%s", f"origin/{self.base}..HEAD")
        for line in log.splitlines():
            commit, parents, subject = line.split("\t", 2)
            match, merged = SUBJECT.match(subject), parents.split()[1:]
            if not merged:
                what, show = subject, ["--no-renames"]  # both names of a moved file
            elif match and merged == [heads.get(int(match.group(1)))]:
                what, show = f"#{match.group(1)}", ["--remerge-diff", "--no-renames"]
            elif len(merged) == 1 and self.holds(merged[0], f"origin/{self.base}"):
                what, show = self.base, ["--remerge-diff", "--no-renames"]
            else:
                raise Stop(f"the branch holds a merge of something that is not in the group ({commit[:9]}, {subject}):"
                           " take it out, or start again with --rebuild --drop-joins")
            files = self._in_tree("show", *show, "--format=", "--name-only", commit).splitlines()
            files = tuple(dict.fromkeys(files + (self.clashed(commit) if merged else [])))
            if files or not merged:
                found.append(ByHand(commit, what, files))
        return found

    def has_base(self):
        return self.holds(f"origin/{self.base}")

    def head(self):
        return self._in_tree("rev-parse", "HEAD")

    def push(self, branch):
        self._in_tree("push", "--quiet", "origin", f"HEAD:refs/heads/{branch}")

    def remove_tree(self):
        """Deletes the worktree. What is left of it, or None.

        Windows refuses to delete a folder that a program stands in, and `git worktree remove` has by
        then emptied it and dropped its link: a folder nobody owns, in the next group's way. A rename is
        refused whole, so the folder is moved aside first and stays a working one when that fails. Only
        git deletes here, and only a folder it lists as this clone's worktree."""
        aside = next(p for n in itertools.count(1)
                     if not (p := self.tree.with_name(f"{self.tree.name}-old-{n}")).exists())
        try:
            gh_util.git(["worktree", "move", str(self.tree), str(aside)])
        except ToolError as e:
            return f"{self.tree} stays, for the next group to use: is it open in another program, or locked? ({e})"
        try:
            gh_util.git(["worktree", "remove", str(aside)])
        except ToolError as e:
            return f"{aside} is left: look at what it holds, then delete it by hand ({e})"
        return None

    def clean_up(self, branch):
        """Removes the merged branch, and the worktree when it is on that branch. Why it couldn't, or
        None: the group is in by then, so nothing here stops the run. A commit made while the checks
        ran is kept."""
        left = None
        try:
            self.fetch([])
            if not self.known(branch):
                return None
            if gh_util.git(["rev-list", "--count", f"origin/{self.base}..{branch}"]).strip() != "0":
                return f"{branch} holds commits that did not go in: kept, with {self.tree}"
            gh_util.git(["worktree", "prune"])  # a folder deleted by hand still holds the branch, and its name
            if self.tree.exists() and not self.is_worktree():
                left = f"{self.tree} is not a worktree of this clone: look at what it holds, then move or delete it"
            elif self.tree.exists() and self._in_tree("branch", "--show-current") == branch:
                if self._in_tree("status", "--porcelain", "--untracked-files=normal"):
                    return f"{self.tree} holds files that aren't committed: kept, with {branch}"
                self._in_tree("switch", "--quiet", "--detach")  # a folder that stays doesn't hold the branch
                left = self.remove_tree()
            gh_util.git(["branch", "--quiet", "-D", branch])
        except ToolError as e:
            return str(e)
        return left


# --- One group -------------------------------------------------------------------------

@dataclass
class Options:
    waived: frozenset = frozenset()
    note: str = ""
    joins_reviewed: str = ""  # the newest commit of the branch whose hand-made changes were read
    rebuild: bool = False
    drop_joins: bool = False
    interval_secs: float = POLL_INTERVAL_SECS
    timeout_secs: float = CHECKS_TIMEOUT_SECS


class Batch:
    def __init__(self, github, git, options, clock=time.monotonic, sleep=time.sleep, out=print):
        self.github, self.git, self.opt = github, git, options
        self.clock, self.sleep, self.out = clock, sleep, out
        self.findings = FindingsCheck(github)
        self.required = None

    def check_members(self, prs):
        """Every PR as a Member, or Stop naming each one that isn't ready."""
        self.required = self.required or self.github.required_checks(self.git.base)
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
            return f"is merged already, into {pull['base']['ref']}" if pull.get("merged") else "is closed"
        if pull["draft"]:
            return "is a draft"
        if pull["base"]["ref"] != self.git.base:
            return f"targets {pull['base']['ref']}, not {self.git.base}"
        verdict, names = checks_verdict(self.required, self.github.checks(pull["head"]["sha"]))
        if verdict != PASS:
            return f"has no green run of its own ({', '.join(names)})"
        if number in self.opt.waived:
            return None
        findings = self.findings.problem(number)
        return f"{findings} (docs/pr_rules.md, review findings)" if findings else None

    def stop_dev_work(self, members):
        """Stops a PR that would bring dev's new work into a release."""
        if self.git.base == BASE:
            return
        self.git.fetch([m.number for m in members])
        found = [f"#{m.number} ({few(work)})" for m in members if (work := self.git.dev_work(m.head))]
        if found:
            raise Stop(f"commits of {BASE} that {self.git.base} does not have would come in with {', '.join(found)}:"
                       f" make the branch again from {self.git.base}, with only the fix on it. A fix {BASE} already has"
                       " is brought over with `git cherry-pick -x` onto such a branch")

    def stop_dev_group(self, branch):
        """Stops a group branch that was built for dev, and is used again after its PRs changed target."""
        work = [] if self.git.base == BASE else self.git.dev_work(self.git.head())
        if work:
            raise Stop(f"{branch} holds commits of {BASE} that {self.git.base} does not have ({few(work)}): take them"
                       " out, or start it again with --rebuild --drop-joins, which drops clashes solved by hand too")

    def stop_other_target(self, number):
        """Stops when the group's PR no longer goes where the run does: GitHub's merge takes no target."""
        target = self.github.pull(number)["base"]["ref"]
        if target != self.git.base:
            raise Stop(f"#{number}, the group's PR, targets {target} now, not {self.git.base}: nothing was merged."
                       " Close it and run this again")

    def preview(self, prs):
        """Checks every PR of every group, so a problem in the last one shows before the first merge."""
        members = self.check_members(prs)
        self.stop_dev_work(members)
        for number in sorted(self.opt.waived & set(prs)):
            self.out(f"#{number}: review-findings check WAIVED by the owner")
        return members

    def dry_run(self, members):
        for group in groups(members):
            self.out(pr_title([m.number for m in group], self.git.base))
            for member in group:
                self.out(f"  would merge #{member.number}: {member.title} (head {member.head[:9]})")

    def run(self, prs):
        members = self.check_members(prs)
        self.stop_dev_work(members)
        branch = branch_name(prs)
        self.git.fetch(prs)
        if self.opt.rebuild:
            self.start_again(members, branch)
        self.git.open_branch(branch)
        self.build(members, branch)
        self.stop_dev_group(branch)
        for _update in range(MAX_UPDATES_PER_PR + 1):
            head = self.git.head()
            by_hand = self.git.by_hand({m.number: m.head for m in members})
            number = self.publish(members, branch, by_hand)
            self.stop_unreviewed(number, by_hand)
            self.wait_for_green(number, head)
            if [m.head for m in self.check_members(prs)] != [m.head for m in members]:
                raise Stop("a PR changed while the tests ran: run this again with --rebuild")
            self.git.fetch(prs)
            if self.git.has_base():
                break
            self.out(f"{self.git.base} moved while the checks ran; taking it in and testing again")
            self.take_in_base()
        else:
            raise Stop(f"{self.git.base} kept moving; updated {MAX_UPDATES_PER_PR} times without a current green run")
        self.stop_other_target(number)
        self.github.merge(number, head)
        self.confirm_merged([number, *prs])
        self.out(f"#{number} merged, with " + ", ".join(f"#{n}" for n in prs))
        self.clean_up(branch)

    def clean_up(self, branch):
        left = self.git.clean_up(branch)
        if left:
            self.out(f"not cleaned up, the group is in all the same: {left}")

    def start_again(self, members, branch):
        """--rebuild: drops the branch here and on GitHub, unless it holds work done by hand."""
        self.git.open_tree()
        if not self.opt.drop_joins and (self.git.known(branch) or self.git.pushed(branch)):
            self.git.open_branch(branch)
            by_hand = self.git.by_hand(self.git.merged())
            if by_hand:
                raise Stop(f"{branch} holds changes made by hand ({', '.join(h.commit[:9] for h in by_hand)}): add"
                           " --drop-joins if they may go")
        self.git.drop_branch(branch)

    def stop_unreviewed(self, number, by_hand):
        """Stops before the merge while a hand-made change in more than Markdown is unread."""
        unread = [h for h in by_hand if not h.is_docs()
                  and not (self.opt.joins_reviewed and self.git.holds(h.commit, self.opt.joins_reviewed))]
        if unread:
            raise Stop(f"#{number} holds changes made by hand in code ({', '.join(h.what for h in unread)}): nothing was"
                       f" merged. Have them reviewed, then run this again with --joins-reviewed {unread[-1].commit[:9]}")

    def build(self, members, branch):
        done = self.git.merged()
        for member in members:
            if done.get(member.number, member.head) != member.head:
                raise Stop(f"#{member.number} has new commits since {branch} was built: run this again with --rebuild")
        for member in members:
            if member.number in done:
                continue
            files = self.git.merge(member.head, f"Merge pull request #{member.number} from {member.branch}")
            if files:
                raise Stop(f"#{member.number} clashes in {', '.join(files)}: solve it in {self.git.tree}, commit with"
                           " the message git offers and run this again, or leave that PR out")
            if self.git.merged().get(member.number) != member.head:
                raise Stop(f"#{member.number} is on the branch with no merge commit of its own, so the release notes"
                           " would miss it. Either a PR before it holds its commits: start again with --rebuild and"
                           " the numbers in the other order. Or its clash was committed under another title: amend"
                           f" that to \"Merge pull request #{member.number} from {member.branch}\"")
            self.out(f"#{member.number} joined")
        if not self.git.has_base():
            self.take_in_base()

    def take_in_base(self):
        files = self.git.merge(f"origin/{self.git.base}", f"Merge {self.git.base} into the group")
        if files:
            raise Stop(f"{self.git.base} now clashes in {', '.join(files)}: solve it in {self.git.tree}, commit and"
                       " run this again")

    def publish(self, members, branch, by_hand):
        """Pushes the branch and opens its PR, or brings the open one up to date. Its number."""
        self.git.push(branch)
        numbers = [m.number for m in members]
        pr = self.github.open_pr(branch, self.git.base)
        note = self.opt.note or note_of(pr and pr["body"])
        title = pr_title(numbers, self.git.base)
        body = pr_body(members, by_hand, note, self.opt.waived, self.git.base)
        if pr:
            self.github.update_pr(pr["number"], title, body)
        else:
            pr = self.github.create_pr(branch, self.git.base, title, body)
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
                           f" test is known to be unsteady, else close #{number} and run this with half the numbers")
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


def base_branch(name):
    """`name` when PRs may be merged into it in groups: dev or a release branch, never main."""
    if name == BASE or RELEASE_BRANCH.fullmatch(name):
        return name
    raise argparse.ArgumentTypeError(f"{name!r} is neither {BASE} nor release/X.Y.Z")


def parse(argv):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("prs", nargs="+", type=int, help="PR numbers, merged in this order, five to a group")
    ap.add_argument("--into", type=base_branch, default=BASE, metavar="BRANCH",
                    help=f"the branch every PR targets: {BASE} (without it) or release/X.Y.Z")
    ap.add_argument("--dry-run", action="store_true", help="check the PRs and change nothing")
    ap.add_argument("--note", default="", help="a sentence for the group PR's text; one group only, kept by later runs")
    ap.add_argument("--joins-reviewed", default="", metavar="COMMIT",
                    help="the changes made by hand on the branch, up to this commit, had their review")
    ap.add_argument("--rebuild", action="store_true",
                    help="drop the group's branch, here and on GitHub (its PR closes), and build it again")
    ap.add_argument("--drop-joins", action="store_true", help="with --rebuild: changes made by hand may go too")
    ap.add_argument("--skip-findings-check", type=pr_numbers, action="extend", default=[], metavar="N[,M]",
                    help="waive the review-findings check for these PRs only; only when the owner says so")
    # Intermixed, so `1631 --dry-run 1633` works, as with merge_train.py.
    args = ap.parse_intermixed_args(argv)
    args.prs = list(dict.fromkeys(args.prs))
    if len(groups(args.prs)) > 1 and (args.note or args.joins_reviewed or args.rebuild):
        ap.error("--note, --joins-reviewed and --rebuild are for one group: give at most five PRs")
    # A name like HEAD would cover whatever is newest, read or not.
    if args.joins_reviewed and not re.fullmatch("[0-9a-f]{7,40}", args.joins_reviewed):
        ap.error("--joins-reviewed takes the commit's hash, 7 to 40 characters")
    if args.drop_joins and not args.rebuild:
        ap.error("--drop-joins goes with --rebuild")
    return args


def main(argv=None, github=None, git=None, store=None):
    args = parse(argv)
    if hasattr(sys.stdout, "reconfigure"):  # a PR title can hold what a piped Windows console can't
        sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    batch = Batch(github or GitHub(), git or Git(base=args.into),
                  Options(frozenset(args.skip_findings_check), args.note, args.joins_reviewed, args.rebuild,
                          args.drop_joins))
    store = store or merge_queue.QueueStore(merge_queue.default_dir())
    locked = False
    unused = not_queued(args.skip_findings_check, args.prs)
    if unused:
        print(not_queued_line(unused))
    try:
        pulls = {n: batch.github.pull(n) for n in args.prs}
        # A fix that went into dev is not in the release: left in the list, it stops the run.
        merged = [n for n, pull in pulls.items()
                  if pull.get("merged") and (args.into == BASE or pull["base"]["ref"] == args.into)]
        if merged:
            targets = {n: pulls[n]["base"]["ref"] for n in merged}
            print("Merged already: " + ", ".join(
                f"#{n}" + (f" (into {target})" if target != args.into else "") for n, target in targets.items()))
        if not args.dry_run:
            if store.peek()["pending"]:
                raise Stop("merge_train.py still has PRs queued: finish or remove them first (merge_train.py status)")
            locked = store.acquire([], tool=TOOL)[0]
            if not locked:
                raise Stop("another merge is running (merge_train.py status): wait for it")
            if batch.git.holds_file(__file__):
                raise Stop(f"this copy of the script is in {batch.git.tree}, the folder it works in and deletes: run"
                           " it from the main checkout")
            for group in groups(args.prs):
                if set(group) <= set(merged):
                    batch.clean_up(branch_name(group))  # a run that ended between the merge and this
        prs = [n for n in args.prs if n not in merged]
        members = batch.preview(prs)
        if args.dry_run:
            batch.dry_run(members)
        else:
            for group in groups(prs):
                print("group: " + ", ".join(f"#{n}" for n in group))
                batch.run(group)
    except (Stop, ToolError, json.JSONDecodeError) as e:
        print(f"STOP: {e}")
        return 1
    finally:
        if locked:
            store.release()
    return 0


if __name__ == "__main__":
    sys.exit(main())
