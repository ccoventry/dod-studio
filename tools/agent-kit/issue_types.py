r"""Sets GitHub's issue type and Priority on every open issue from its title and labels (#2087).

    issue_types.py              # dry run (the default): prints what it would change, changes nothing
    issue_types.py --apply      # makes the changes
    issue_types.py --set-priority N Urgent|High|Medium|Low    # one issue's Priority field

The type rule, in order, for each open issue that has no type yet:
  - a `[R&D]` title: no type. A user-owned repo cannot add a custom "R&D" type (custom
    types belong to organizations), so research issues keep their `[R&D]` prefix;
  - a `[Chore]` title: type Task, prefix dropped;
  - the standing lists and question issues in STANDING (#1936, #1909, #1695, #1678, #2273): Task;
  - the `bug` label: type Bug;
  - anything else: type Feature.
An issue that already has a type is left alone, except one that is typed but still has its
`[Chore]` prefix (a run cut off between the two calls, or typed by hand): that one only
gets its title fixed.

Priority (the owner's answer on #1936): an open issue with a `priority-low`, `priority-medium`
or `priority-high` label gets that value in GitHub's Priority field (the highest, when it
has several; an issue whose field is already set keeps its value), then the priority labels
come off it. The labels are removed only after the field is set, so a run cut off in between
is finished by running it again. R&D issues are included. The labels themselves stay defined
in the repo.

So a second run changes nothing. Run it once, right after #2088 merges. Afterwards a new
untyped issue has no `[Chore]` marker, so a later run would call internal work a Feature:
read the dry run and type those by hand instead of applying it blind.

Needs `gh`, signed in, with write access for --apply. Reads through GraphQL.
"""
import argparse
import re
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import gh_util  # noqa: E402

CHORE_PREFIX = re.compile(r"^\s*\[Chore\]\s*", re.IGNORECASE)
RND_PREFIX = re.compile(r"^\s*\[R&D\]", re.IGNORECASE)
# The standing question lists and the question-only issues are not features.
STANDING = {1936, 1909, 1695, 1678, 2273}
# GitHub throttles changing requests at about 80 a minute.
PAUSE_SECS = 1.0
LEVELS = ("Low", "Medium", "High", "Urgent")
LABEL_LEVEL = {"priority-low": "Low", "priority-medium": "Medium", "priority-high": "High"}

LIST_QUERY = """
query($owner: String!, $name: String!, $after: String) {
  repository(owner: $owner, name: $name) {
    issueTypes(first: 20) { nodes { id name isEnabled } }
    issueFields(first: 20) { nodes { ... on IssueFieldSingleSelect { id name options { id name } } } }
    issues(states: OPEN, first: 100, after: $after) {
      pageInfo { hasNextPage endCursor }
      nodes {
        number id title issueType { name } labels(first: 50) { nodes { name } }
        issueFieldValues(first: 10) { nodes { ... on IssueFieldSingleSelectValue { name field { ... on IssueFieldSingleSelect { name } } } } }
      }
    }
  }
}
"""
SET_PRIORITY = """
mutation($issueId: ID!, $fieldId: ID!, $optionId: ID!) {
  setIssueFieldValue(input: {issueId: $issueId, issueFields: [{fieldId: $fieldId, singleSelectOptionId: $optionId}]}) {
    issue { number }
  }
}
"""
ONE_ISSUE_QUERY = """
query($owner: String!, $name: String!, $number: Int!) {
  repository(owner: $owner, name: $name) {
    issueFields(first: 20) { nodes { ... on IssueFieldSingleSelect { id name options { id name } } } }
    issue(number: $number) { id }
  }
}
"""
SET_TYPE = """
mutation($issueId: ID!, $typeId: ID!) {
  updateIssueIssueType(input: {issueId: $issueId, issueTypeId: $typeId}) { issue { number } }
}
"""


def priority_labels(issue):
    return sorted(l["name"] for l in issue["labels"]["nodes"] if l["name"] in LABEL_LEVEL)


def plan_for(issue):
    """What to do for one issue: {number, type, new_title, priority, drop_labels, rnd}
    (type None: keeps its type; new_title None: the title stays; priority None: the field
    stays), or {number, skip: <reason>, rnd} when there is nothing to do. `issue` is the
    GraphQL node."""
    number, title = issue["number"], issue["title"]
    rnd = bool(RND_PREFIX.match(title))
    new_title = CHORE_PREFIX.sub("", title, count=1) if CHORE_PREFIX.match(title) else None
    kind = None
    if not issue.get("issueType") and not rnd:
        labels = {label["name"] for label in issue["labels"]["nodes"]}
        if new_title is not None or number in STANDING:
            kind = "Task"
        else:
            kind = "Bug" if "bug" in labels else "Feature"
    drop = priority_labels(issue)
    level = None
    values = issue.get("issueFieldValues", {}).get("nodes") or []
    # Only the Priority field counts: a value of another field leaves Priority unset.
    if drop and not any((v.get("field") or {}).get("name") == "Priority" for v in values):
        level = max((LABEL_LEVEL[name] for name in drop), key=LEVELS.index)
    if kind is None and new_title is None and not drop:
        return {"number": number, "skip": "rnd" if rnd else "typed", "rnd": rnd}
    return {"number": number, "type": kind, "new_title": new_title, "priority": level,
            "drop_labels": drop, "rnd": rnd}


def summarize(plans):
    """Counts of what a run changes and what it leaves."""
    counts = {"Task": 0, "Bug": 0, "Feature": 0, "retitled": 0, "rnd": 0, "typed": 0,
              "priority": 0, "labels": 0}
    for p in plans:
        counts["rnd"] += p["rnd"]
        if "skip" in p:
            counts["typed"] += p["skip"] == "typed"
            continue
        if p["type"]:
            counts[p["type"]] += 1
        counts["retitled"] += p["new_title"] is not None
        counts["priority"] += p["priority"] is not None
        counts["labels"] += len(p["drop_labels"])
    return counts


def priority_field(repo):
    """{"id": field id, "options": {level: option id}} of the Priority field, or None."""
    for f in repo["issueFields"]["nodes"]:
        if f.get("name") == "Priority":
            return {"id": f["id"], "options": {o["name"]: o["id"] for o in f["options"]}}
    return None


def fetch(owner, name):
    """(open issue nodes, {type name: id}, Priority field) for the repo."""
    nodes, types, after, field = [], {}, None, None
    while True:
        args = ["api", "graphql", "-f", f"query={LIST_QUERY}", "-f", f"owner={owner}", "-f", f"name={name}"]
        if after:
            args += ["-f", f"after={after}"]
        repo = gh_util.gh_json(args)["data"]["repository"]
        types = {t["name"]: t["id"] for t in repo["issueTypes"]["nodes"] if t["isEnabled"]}
        field = priority_field(repo)
        nodes += repo["issues"]["nodes"]
        if not repo["issues"]["pageInfo"]["hasNextPage"]:
            return nodes, types, field
        after = repo["issues"]["pageInfo"]["endCursor"]


def set_priority(issue_id, field, level):
    gh_util.run(["gh", "api", "graphql", "-f", f"query={SET_PRIORITY}", "-f", f"issueId={issue_id}",
                 "-f", f"fieldId={field['id']}", "-f", f"optionId={field['options'][level]}"])


def apply_plan(plan, node, types, field):
    """Type, title, Priority, then the priority labels last: a run cut off anywhere leaves
    something the next run's plan_for picks up again."""
    if plan["type"]:
        gh_util.run(["gh", "api", "graphql", "-f", f"query={SET_TYPE}", "-f", f"issueId={node['id']}",
                     "-f", f"typeId={types[plan['type']]}"])
    if plan["new_title"] is not None:
        gh_util.run(["gh", "issue", "edit", str(plan["number"]), "--title", plan["new_title"]])
    if plan["priority"]:
        set_priority(node["id"], field, plan["priority"])
    if plan["drop_labels"]:
        cmd = ["gh", "issue", "edit", str(plan["number"])]
        for name in plan["drop_labels"]:
            cmd += ["--remove-label", name]
        gh_util.run(cmd)


def repo_slug():
    return gh_util.gh_json(["repo", "view", "--json", "owner,name"])


def set_one_priority(number, level):
    """--set-priority: one issue's Priority field, by number."""
    repo = repo_slug()
    data = gh_util.gh_json(["api", "graphql", "-f", f"query={ONE_ISSUE_QUERY}", "-f",
                            f"owner={repo['owner']['login']}", "-f", f"name={repo['name']}",
                            "-F", f"number={number}"])["data"]["repository"]
    field = priority_field(data)
    if not field or level not in field["options"] or not data["issue"]:
        print(f"Cannot set Priority {level} on #{number}: no such issue, field or option", file=sys.stderr)
        return 2
    set_priority(data["issue"]["id"], field, level)
    print(f"#{number}: Priority {level}")
    return 0


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--apply", action="store_true", help="make the changes (default: dry run)")
    p.add_argument("--dry-run", action="store_true", help="the default; accepted for clarity")
    p.add_argument("--set-priority", nargs=2, metavar=("N", "LEVEL"), help="set one issue's Priority and stop")
    args = p.parse_args(argv)
    if args.apply and args.dry_run:
        p.error("--apply and --dry-run are opposites")
    try:
        if args.set_priority:
            number, level = args.set_priority
            if not number.isdigit() or level not in LEVELS:
                p.error(f"--set-priority takes an issue number and one of {', '.join(LEVELS)}")
            return set_one_priority(int(number), level)
        repo = repo_slug()
        nodes, types, field = fetch(repo["owner"]["login"], repo["name"])
        missing = {"Task", "Bug", "Feature"} - set(types)
        if missing:
            print(f"The repo has no enabled issue type: {', '.join(sorted(missing))}", file=sys.stderr)
            return 2
        by_number = {n["number"]: n for n in nodes}
        plans = [plan_for(n) for n in sorted(nodes, key=lambda n: n["number"])]
        if any(pl.get("priority") for pl in plans) and not field:
            print("The repo has no Priority field", file=sys.stderr)
            return 2
    except gh_util.ToolError as e:
        print(e, file=sys.stderr)
        return 2
    done = 0
    for plan in plans:
        if "skip" in plan:
            continue
        title = f" -> title \"{plan['new_title']}\"" if plan["new_title"] is not None else ""
        prio = f", Priority {plan['priority']}" if plan["priority"] else ""
        labels = f", drop {', '.join(plan['drop_labels'])}" if plan["drop_labels"] else ""
        print(f"#{plan['number']}: {plan['type'] or 'keeps its type'}{title}{prio}{labels}")
        if args.apply:
            try:
                apply_plan(plan, by_number[plan["number"]], types, field)
            except gh_util.ToolError as e:
                print(f"Stopped at #{plan['number']} after {done} issue(s) changed (#{plan['number']} may be "
                      f"half done); run it again to finish: {e}", file=sys.stderr)
                return 2
            done += 1
            time.sleep(PAUSE_SECS)
    counts = summarize(plans)
    print(f"{'Applied' if args.apply else 'Dry run (nothing changed)'}: {len(plans)} open issues: "
          f"{counts['Task']} Task, {counts['Bug']} Bug, {counts['Feature']} Feature, "
          f"{counts['retitled']} retitled, {counts['priority']} Priority set, {counts['labels']} priority "
          f"labels removed, {counts['rnd']} [R&D] left untyped, {counts['typed']} already typed")
    return 0


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    sys.exit(main())
