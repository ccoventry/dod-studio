"""Builds the GitHub wiki's pages from reviewed files in this repo (#355).

Usage: python .github/scripts/build_wiki.py <out-dir>

<out-dir> can be an empty folder or a clone of the wiki: a page an earlier build
wrote that this one doesn't is removed, and a page made by hand is left alone.

- Every page in docs/wiki/ is copied as it is, except README.md, which explains
  the folder to people reading the repo.
- Every page in docs/wiki/commands/ is one `ds_` name's page. The build adds
  the way back to its section, the titles of the pages it lists under Related,
  and the names it used to have (goldsrc-hooks/src/old_names.rs).
- The pages that list the commands are written here: Commands (the sections),
  one page per section, Commands-A-to-Z, and the sidebar and footer every page
  shows. A name's section is the word after `ds_`, and the order is the
  in-game list's (goldsrc-hooks/ui/Commands.txt), so a new command needs its
  own page and nothing else.

source-checks/tests/wiki_pages.rs holds the pages to the in-game list and the
defaults. The sync workflow (.github/workflows/sync_wiki.yml) runs this and
commits the result to the wiki repo.
"""

import re
import sys
from pathlib import Path
from typing import NamedTuple

REPO_ROOT = Path(__file__).resolve().parents[2]
WIKI_SOURCE = REPO_ROOT / "docs" / "wiki"
COMMANDS_TXT = REPO_ROOT / "goldsrc-hooks" / "ui" / "Commands.txt"
OLD_NAMES_RS = REPO_ROOT / "goldsrc-hooks" / "src" / "old_names.rs"
BLOB_BASE = "https://github.com/ccoventry/dod-studio/blob/main/"


class Section(NamedTuple):
    area: str
    """The word after `ds_` in its names."""
    title: str
    about: str
    groups: tuple[tuple[str, str], ...] = ()
    """(heading, name prefix) for a section too long for one list; the names
    no prefix takes come first, under REST."""


REST = "Kill feed, objectives and more"
SECTIONS = [
    Section("spec", "Spectating", "Watching other players: the camera, names, X-ray and the spectator bars."),
    Section(
        "hud",
        "HUD",
        "What's drawn on the screen: the crosshair, the kill feed, objectives, the map and messages.",
        (
            ("Crosshair", "ds_hud_crosshair_"),
            ("Overview map", "ds_hud_overview_"),
            ("Hide parts of the screen", "ds_hud_hide_"),
        ),
    ),
    Section("view", "View", "The player's own first-person view: the gun, screen shake and blood."),
    Section("player", "Players", "The players themselves: names, sprays and how they move."),
    Section("map", "Map", "The map: decals, weather, light, and fixes for older demos."),
    Section("sound", "Sound", "Voice commands, music, gunshots and headshots."),
    Section("demo", "Demo playback", "Jump to a time, load demos faster, and review highlights."),
    Section("capture", "Capture", "Recording clips. Studio sets most of these itself."),
    Section("ui", "DoD Studio window", "DoD Studio's window in the game, and the game's own windows."),
    Section("hd", "HD textures", "The HD textures you've built or downloaded."),
    Section("debug", "Debug", "See what DoD Studio is doing, and log it when something's wrong."),
]

# Links from outside the wiki, Studio's Help among them, use this name.
INDEX = "Commands"
A_TO_Z = "Commands-A-to-Z"
# The pages in docs/wiki/ the sidebar lists first; any others follow by name.
FIRST_PAGES = ["Home", "Guide"]

# The last line of every page this script writes. GitHub doesn't show it.
MARKER = "<!-- Written by .github/scripts/build_wiki.py -->"

RELATED = re.compile(r"^- \[`(ds_[a-z0-9_]+)`\]\(\1\.md\)$", re.MULTILINE)
# A link to another page of the wiki: no address, no in-page anchor.
WIKI_LINK = re.compile(r"\]\(([A-Za-z][A-Za-z0-9_-]*)\)")
PAGE_LINK = re.compile(r"\]\((ds_[a-z0-9_]+)\.md\)")

FOOTER = (
    f"Something wrong or missing here? This wiki is built from the repository, so changes go through "
    f"[a pull request]({BLOB_BASE}docs/wiki/README.md). The engineering detail behind each command is in "
    f"[dodstudio_commands.md]({BLOB_BASE}docs/dodstudio_commands.md).\n"
)


def section_page(section: Section) -> str:
    return f"{INDEX}-{section.title.replace(' ', '-')}"


def section_of(name: str) -> Section:
    area = name.split("_")[1]
    for section in SECTIONS:
        if section.area == area:
            return section
    sys.exit(f"{name}: no section for ds_{area}_ in SECTIONS (build_wiki.py)")


def listed_names() -> list[str]:
    """Every name in the in-game list, in its order, each once."""
    text = COMMANDS_TXT.read_text(encoding="utf-8")
    return list(dict.fromkeys(re.findall(r"^  (ds_[a-z0-9_]+)", text, re.MULTILINE)))


def titles(names: list[str]) -> dict[str, str]:
    """Each name's title, from the first line of its page."""
    found = {}
    for name in names:
        page = WIKI_SOURCE / "commands" / f"{name}.md"
        if not page.exists():
            sys.exit(f"{name} has no page: add docs/wiki/commands/{name}.md")
        found[name] = page.read_text(encoding="utf-8").splitlines()[0].removeprefix("# ").strip()
    return found


def old_names() -> dict[str, list[str]]:
    """What each name used to be called, as the line its page shows."""
    text = OLD_NAMES_RS.read_text(encoding="utf-8")
    changed_list = re.search(r"const MEANING_CHANGED: [^=]*= &\[(.*?)\];", text, re.DOTALL)
    changed = set(re.findall(r'"(ds_[a-z0-9_]+)"', changed_list.group(1))) if changed_list else set()
    lines: dict[str, list[str]] = {}
    for old, new in re.findall(r'\(\s*"([a-z0-9_]+)",\s*"(ds_[a-z0-9_]+)",?\s*\)', text):
        if old in changed:
            now = "It sets nothing now, and the console says which name to use."
        elif old.startswith("ds_"):
            now = "It still works, and the console says to use the new name."
        else:
            now = "The old name no longer works."
        lines.setdefault(new, []).append(f"Its old name was `{old}`. {now}")
    return lines


def entry(name: str, title: str) -> str:
    return f"- [`{name}`]({name}): {title}"


def command_page(name: str, titled: dict[str, str], old: dict[str, list[str]]) -> str:
    text = (WIKI_SOURCE / "commands" / f"{name}.md").read_text(encoding="utf-8")
    section = section_of(name)
    back = f"[{INDEX}]({INDEX}) › [{section.title}]({section_page(section)})"
    heading, _, rest = text.partition("\n")

    def with_title(match: re.Match) -> str:
        if match.group(1) not in titled:
            sys.exit(f"docs/wiki/commands/{name}.md lists {match.group(1)}, which has no page")
        return entry(match.group(1), titled[match.group(1)])

    body = PAGE_LINK.sub(r"](\1)", RELATED.sub(with_title, rest)).strip("\n")
    was = "".join(f"\n{line}\n" for line in old.get(name, []))
    return f"{heading}\n\n{back}\n\n{body}\n{was}"


def groups_of(section: Section, names: list[str]) -> list[tuple[str, list[str]]]:
    """The section's names under their headings; no heading when it has none."""
    left = list(names)
    out = []
    for heading, prefix in section.groups:
        out.append((heading, [n for n in names if n.startswith(prefix)]))
        left = [n for n in left if not n.startswith(prefix)]
    return [(REST if section.groups else "", left), *out]


def section_text(section: Section, names: list[str], titled: dict[str, str]) -> str:
    out = [f"[{INDEX}]({INDEX}) › {section.title}", "", section.about, ""]
    for heading, group in groups_of(section, names):
        if heading:
            out += [f"## {heading}", ""]
        out += [entry(n, titled[n]) for n in group] + [""]
    return "\n".join(out)


def index_text(by_section: list[tuple[Section, list[str]]]) -> str:
    about = (WIKI_SOURCE / "commands" / "_index.md").read_text(encoding="utf-8")
    sections = "\n".join(
        f"- **[{s.title}]({section_page(s)})** ({len(names)}): {s.about}" for s, names in by_section
    )
    return about.replace("{sections}", sections)


def a_to_z_text(titled: dict[str, str]) -> str:
    lines = "\n".join(entry(n, titled[n]) for n in sorted(titled))
    return f"[{INDEX}]({INDEX}) › A to Z\n\nEvery command and setting on one page.\n\n{lines}\n"


def sidebar_text(by_section: list[tuple[Section, list[str]]], pages: list[str]) -> str:
    first = [p for p in FIRST_PAGES if p in pages]
    rest = sorted(p for p in pages if p not in FIRST_PAGES)
    out = [f"- [{p.replace('-', ' ')}]({p})" for p in first + rest]
    out += [f"- [{INDEX}]({INDEX})", f"- [Commands A to Z]({A_TO_Z})", ""]
    for section, names in by_section:
        out += [f"<details><summary>{section.title}</summary>", ""]
        out += [f"- [All of {section.title}]({section_page(section)})"]
        out += [f"- [{n}]({n})" for n in names]
        out += ["", "</details>", ""]
    return "\n".join(out)


def pages() -> dict[str, str]:
    """Every page of the wiki: file name to text."""
    names = listed_names()
    titled = titles(names)
    old = old_names()
    by_section = [(s, [n for n in names if section_of(n) is s]) for s in SECTIONS]
    by_section = [(s, group) for s, group in by_section if group]
    own = {p.stem: p.read_text(encoding="utf-8") for p in WIKI_SOURCE.glob("*.md") if p.name != "README.md"}
    if taken := [stem for stem in own if stem == INDEX or stem.startswith((f"{INDEX}-", "ds_", "_"))]:
        sys.exit(f"docs/wiki/{taken[0]}.md has the name of a page this script writes")
    out = {f"{stem}.md": text for stem, text in own.items()}
    out[f"{INDEX}.md"] = index_text(by_section)
    out[f"{A_TO_Z}.md"] = a_to_z_text(titled)
    for section, group in by_section:
        out[f"{section_page(section)}.md"] = section_text(section, group, titled)
    for name in names:
        out[f"{name}.md"] = command_page(name, titled, old)
    out["_Sidebar.md"] = sidebar_text(by_section, sorted(own))
    out["_Footer.md"] = FOOTER
    return out


def dead_links(written: dict[str, str]) -> list[str]:
    """Links to a wiki page that isn't one of these."""
    return [
        f"{name} links to {target}, which isn't a page"
        for name, text in sorted(written.items())
        for target in WIKI_LINK.findall(text)
        if f"{target}.md" not in written
    ]


def remove_stale(wiki_dir: Path, written: dict[str, str]) -> list[str]:
    """Deletes the pages an earlier build wrote that this one doesn't, for a
    command or page that's gone or renamed. They carry MARKER; a page made by
    hand on the wiki doesn't, and is left."""
    stale = [
        page
        for page in sorted(wiki_dir.glob("*.md"))
        if page.name not in written and MARKER in page.read_text(encoding="utf-8", errors="replace")
    ]
    for page in stale:
        page.unlink()
    return [page.name for page in stale]


def build(out_dir: Path) -> list[str]:
    out_dir.mkdir(parents=True, exist_ok=True)
    written = pages()
    if dead := dead_links(written):
        sys.exit("\n".join(dead))
    for name, text in written.items():
        (out_dir / name).write_text(f"{text.rstrip()}\n\n{MARKER}\n", encoding="utf-8", newline="\n")
    for name in remove_stale(out_dir, written):
        print(f"removed {name}")
    return sorted(written)


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    print(f"{len(build(Path(sys.argv[1])))} pages")
