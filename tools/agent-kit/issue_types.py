r"""Sets GitHub's issue type on every open issue from its title prefix and labels (#2087).

    issue_types.py              # dry run (the default): prints what it would change, changes nothing
    issue_types.py --apply      # sets the types and drops the `[Chore]` prefix from titles

The rule, in order, for each open issue that has no type yet:
  - a `[R&D]` title: left alone. A user-owned repo cannot add a custom "R&D" type (custom
    types belong to organizations), so research issues keep their `[R&D]` prefix and no type;
  - a `[Chore]` title: type Task, prefix dropped;
  - the `bug` label: type Bug;
  - anything else: type Feature.
An issue that already has a type is skipped, so a second run changes nothing. Priority is
not set here: new issues pick it themselves (default Medium).

Needs `gh`, signed in, with write access for --apply. Reads through GraphQL.
"""
import argparse
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import gh_util  # noqa: E402

CHORE_PREFIX = re.compile(r"^\s*\[Chore\]\s*", re.IGNORECASE)
RND_PREFIX = re.compile(r"^\s*\[R&D\]", re.IGNORECASE)

LIST_QUERY = """
query($owner: String!, $name: String!, $after: String) {
  repository(owner: $owner, name: $name) {
    issueTypes(first: 20) { nodes { id name isEnabled } }
    issues(states: OPEN, first: 100, after: $after) {
      pageInfo { hasNextPage endCursor }
      nodes { number id title issueType { name } labels(first: 50) { nodes { name } } }
    }
  }
}
"""
SET_TYPE = """
mutation($issueId: ID!, $typeId: ID!) {
  updateIssueIssueType(input: {issueId: $issueId, issueTypeId: $typeId}) { issue { number } }
}
"""


def plan_for(issue):
    """What to do for one issue: {number, type, new_title} (new_title None when the title
    stays), or {number, skip: <reason>}. `issue` is the GraphQL node."""
    number, title = issue["number"], issue["title"]
    if issue.get("issueType"):
        return {"number": number, "skip": "already typed"}
    if RND_PREFIX.match(title):
        return {"number": number, "skip": "[R&D]: no custom type on a user-owned repo, keeps its prefix"}
    labels = {label["name"] for label in issue["labels"]["nodes"]}
    if CHORE_PREFIX.match(title):
        return {"number": number, "type": "Task", "new_title": CHORE_PREFIX.sub("", title, count=1)}
    return {"number": number, "type": "Bug" if "bug" in labels else "Feature", "new_title": None}


def summarize(plans):
    """Counts: {'Task': n, 'Bug': n, 'Feature': n, 'retitled': n, 'skipped': n}."""
    counts = {"Task": 0, "Bug": 0, "Feature": 0, "retitled": 0, "skipped": 0}
    for p in plans:
        if "skip" in p:
            counts["skipped"] += 1
            continue
        counts[p["type"]] += 1
        counts["retitled"] += p["new_title"] is not None
    return counts


def fetch(owner, name):
    """(open issue nodes, {type name: id}) for the repo."""
    nodes, types, after = [], {}, None
    while True:
        args = ["api", "graphql", "-f", f"query={LIST_QUERY}", "-F", f"owner={owner}", "-F", f"name={name}"]
        if after:
            args += ["-F", f"after={after}"]
        repo = gh_util.gh_json(args)["data"]["repository"]
        types = {t["name"]: t["id"] for t in repo["issueTypes"]["nodes"] if t["isEnabled"]}
        nodes += repo["issues"]["nodes"]
        if not repo["issues"]["pageInfo"]["hasNextPage"]:
            return nodes, types
        after = repo["issues"]["pageInfo"]["endCursor"]


def apply_plan(plan, node, types):
    gh_util.run(["gh", "api", "graphql", "-f", f"query={SET_TYPE}", "-F", f"issueId={node['id']}",
                 "-F", f"typeId={types[plan['type']]}"])
    if plan["new_title"] is not None:
        gh_util.run(["gh", "issue", "edit", str(plan["number"]), "--title", plan["new_title"]])


def repo_slug():
    return gh_util.gh_json(["repo", "view", "--json", "owner,name"])


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--apply", action="store_true", help="make the changes (default: dry run)")
    p.add_argument("--dry-run", action="store_true", help="the default; accepted for clarity")
    args = p.parse_args(argv)
    if args.apply and args.dry_run:
        p.error("--apply and --dry-run are opposites")
    try:
        repo = repo_slug()
        nodes, types = fetch(repo["owner"]["login"], repo["name"])
        missing = {"Task", "Bug", "Feature"} - set(types)
        if missing:
            print(f"The repo has no enabled issue type: {', '.join(sorted(missing))}", file=sys.stderr)
            return 2
        by_number = {n["number"]: n for n in nodes}
        plans = [plan_for(n) for n in sorted(nodes, key=lambda n: n["number"])]
        for plan in plans:
            if "skip" in plan:
                continue
            title = f" -> title \"{plan['new_title']}\"" if plan["new_title"] is not None else ""
            print(f"#{plan['number']}: {plan['type']}{title}")
            if args.apply:
                apply_plan(plan, by_number[plan["number"]], types)
    except gh_util.ToolError as e:
        print(e, file=sys.stderr)
        return 2
    counts = summarize(plans)
    print(f"{'Applied' if args.apply else 'Dry run (nothing changed)'}: {len(plans)} open issues: "
          f"{counts['Task']} Task, {counts['Bug']} Bug, {counts['Feature']} Feature, "
          f"{counts['retitled']} retitled, {counts['skipped']} skipped")
    return 0


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    sys.exit(main())
