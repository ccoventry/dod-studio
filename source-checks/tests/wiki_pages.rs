//! Every console name has its own wiki page (`docs/wiki/commands/<name>.md`),
//! and no page is left for a name that's gone or renamed. The names are the
//! in-game list's (`goldsrc-hooks/ui/Commands.txt`), which the hook's own
//! tests hold to what it registers. The pages also state each setting's
//! default from `goldsrc-hooks/cvar_defaults.tsv`, link only to pages that
//! exist, and hold nothing a phone would have to scroll sideways: no tables,
//! and no code line wider than the screen. Reads files only, so it runs in the
//! fast `Source checks` CI job on every PR, whichever area it touches.
//! `.github/scripts/build_wiki.py` turns the pages into the wiki.

mod source_tree;

use source_tree::{read, workspace_root};
use std::collections::{BTreeMap, BTreeSet};

/// The widest code line a 360 px phone shows whole in GitHub's text size. A
/// longer line goes in the text as `inline code`, which wraps.
const MAX_CODE_LINE: usize = 36;

/// Each command page, by its file's name without `.md`. A leading `_` marks a
/// piece of a page `build_wiki.py` writes, not a command.
fn pages() -> BTreeMap<String, String> {
    let folder = workspace_root().join("docs/wiki/commands");
    std::fs::read_dir(&folder)
        .unwrap_or_else(|e| panic!("{}: {e}", folder.display()))
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let name = name.strip_suffix(".md")?.to_string();
            (!name.starts_with('_')).then(|| (name, read(&entry.path())))
        })
        .collect()
}

fn listed_names() -> BTreeSet<String> {
    let text = read(&workspace_root().join("goldsrc-hooks/ui/Commands.txt"));
    let names: BTreeSet<String> = text
        .lines()
        .filter_map(|line| line.strip_prefix("  ds_"))
        .filter_map(|rest| rest.split_whitespace().next())
        .map(|word| format!("ds_{word}"))
        .collect();
    assert!(names.len() > 50, "Commands.txt lists only {}", names.len());
    names
}

/// The pages of `docs/wiki/` itself, copied to the wiki as they are.
fn top_pages() -> Vec<(String, String)> {
    let folder = workspace_root().join("docs/wiki");
    std::fs::read_dir(&folder)
        .unwrap_or_else(|e| panic!("{}: {e}", folder.display()))
        .flatten()
        .map(|entry| (entry.file_name().to_string_lossy().into_owned(), entry))
        .filter(|(name, _)| name.ends_with(".md") && name != "README.md")
        .map(|(name, entry)| (name, read(&entry.path())))
        .collect()
}

/// The `ds_` pages a page links to: `(ds_name.md)` between command pages,
/// `(ds_name)`, the wiki's own form, on the pages of `docs/wiki/` itself.
fn linked(page: &str) -> Vec<&str> {
    page.split("](")
        .skip(1)
        .filter_map(|rest| rest.split(')').next())
        .filter(|target| target.starts_with("ds_"))
        .collect()
}

/// What on a page would be wider than a phone's screen.
fn too_wide(page: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_code = false;
    for line in page.lines() {
        if line.starts_with("```") {
            in_code = !in_code;
        } else if in_code && line.chars().count() > MAX_CODE_LINE {
            out.push(format!(
                "a code line over {MAX_CODE_LINE} characters: {line:?}; put it in the text as `inline code`"
            ));
        } else if !in_code && line.trim_start().starts_with('|') {
            out.push(format!("a table: {line:?}; use a list"));
        }
    }
    out
}

#[test]
fn every_console_name_has_its_own_page() {
    let names = listed_names();
    let pages: BTreeSet<String> = pages().into_keys().collect();
    let missing: Vec<_> = names.difference(&pages).collect();
    let left_over: Vec<_> = pages.difference(&names).collect();
    assert!(
        missing.is_empty(),
        "no wiki page for {missing:?}: add docs/wiki/commands/<name>.md (docs/wiki/README.md says what goes on it)"
    );
    assert!(
        left_over.is_empty(),
        "docs/wiki/commands/ has pages for {left_over:?}, which goldsrc-hooks/ui/Commands.txt doesn't list: rename or delete them"
    );
}

#[test]
fn every_page_states_the_default_the_hook_registers() {
    let pages = pages();
    let defaults = read(&workspace_root().join("goldsrc-hooks/cvar_defaults.tsv"));
    let mut wrong = Vec::new();
    for line in defaults.lines().filter(|l| !l.starts_with('#')) {
        let Some((name, default)) = line.split_once("\t=") else {
            continue;
        };
        let stated = format!("- **Default:** `{}`", default.trim_end());
        // A name with no page fails the test above.
        if let Some(page) = pages.get(name)
            && !page.lines().any(|l| l.starts_with(&stated))
        {
            wrong.push(format!(
                "docs/wiki/commands/{name}.md needs a line {stated:?}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn every_page_has_a_title_and_links_only_to_pages_that_exist() {
    let pages = pages();
    let mut wrong = Vec::new();
    for (name, page) in &pages {
        if !page.starts_with("# ") {
            wrong.push(format!("{name}.md doesn't start with its title, \"# ...\""));
        }
        for target in linked(page) {
            if !target
                .strip_suffix(".md")
                .is_some_and(|t| pages.contains_key(t))
            {
                wrong.push(format!("{name}.md links to {target}, which isn't a page"));
            }
        }
    }
    for (name, page) in top_pages() {
        for target in linked(&page) {
            if !pages.contains_key(target) {
                wrong.push(format!(
                    "docs/wiki/{name} links to {target}, which isn't a page"
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn no_page_scrolls_sideways_on_a_phone() {
    let mut wrong = Vec::new();
    for (name, page) in pages() {
        wrong.extend(
            too_wide(&page)
                .into_iter()
                .map(|w| format!("{name}.md: {w}")),
        );
    }
    for (name, page) in top_pages() {
        wrong.extend(too_wide(&page).into_iter().map(|w| format!("{name}: {w}")));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_table_and_a_long_code_line_are_found() {
    let long = "x".repeat(MAX_CODE_LINE + 1);
    let page = format!("# T\n\n| a | b |\n\n```\n{long}\nok\n```\n\n`{long}`\n");
    assert_eq!(too_wide(&page).len(), 2);
    assert!(too_wide("# T\n\n- a | b\n\n```\n| ok |\n```\n").is_empty());
}

#[test]
fn links_to_command_pages_are_found() {
    assert_eq!(
        linked("- [`ds_a`](ds_a.md)\n- [x](https://example.com) [`ds_b`](ds_b)"),
        ["ds_a.md", "ds_b"]
    );
}
