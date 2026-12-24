#!/usr/bin/env python3
"""Fail when `.cargo/audit.toml` ignores an advisory the lockfile no longer has (#2171).

cargo-audit doesn't report an ignore entry that matches nothing. Such an entry
(tokio once it is updated, chrono once it is replaced) would silently hide the
same advisory if a later lockfile brought the crate back. This reads a
`cargo audit --json` report made *without* the ignore list and fails, naming
each entry, when an ignored advisory isn't in it.

Usage (CI, from outside the repo, so cargo audit doesn't read the repo's
`.cargo/audit.toml`):

    cargo audit --json --no-fetch --no-yanked --file "$REPO/Cargo.lock" > report.json || true
    python "$REPO/.github/scripts/audit_ignores_in_use.py" \\
        --config "$REPO/.cargo/audit.toml" --report report.json
"""

from __future__ import annotations

import argparse
import json
import sys
import tomllib


def ignored(config: dict) -> list[str]:
    """The advisory IDs `[advisories] ignore` lists, in order."""
    return list(config.get("advisories", {}).get("ignore", []))


def reported(report: dict) -> set[str]:
    """Every advisory ID in a `cargo audit --json` report: vulnerabilities and
    warnings of every kind (a yanked warning carries no advisory)."""
    ids = {v["advisory"]["id"] for v in report["vulnerabilities"]["list"]}
    for warnings in report.get("warnings", {}).values():
        ids.update(w["advisory"]["id"] for w in warnings if w.get("advisory"))
    return ids


def unused(config: dict, report: dict) -> list[str]:
    """The ignore entries that match no advisory in the report."""
    found = reported(report)
    return [id_ for id_ in ignored(config) if id_ not in found]


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--config", required=True, help="path to .cargo/audit.toml")
    parser.add_argument("--report", required=True, help="cargo audit --json output, run with no ignores")
    args = parser.parse_args(argv)
    with open(args.config, "rb") as f:
        config = tomllib.load(f)
    with open(args.report, encoding="utf-8") as f:
        try:
            report = json.load(f)
        except json.JSONDecodeError as err:
            print(f"::error::{args.report} is not a cargo audit JSON report: {err}")
            return 1
    stale = unused(config, report)
    for id_ in stale:
        print(f"::error::.cargo/audit.toml ignores {id_}, which cargo audit no longer reports: remove its entry")
    if not stale:
        print(f"All {len(ignored(config))} ignore entries match an advisory in Cargo.lock.")
    return 1 if stale else 0


if __name__ == "__main__":
    sys.exit(main())
