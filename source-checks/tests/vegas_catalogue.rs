//! The VEGAS script catalogue (`native/src/vegas/catalogue.rs`, #2067) agrees
//! with what ships: every script's file is in `vegas/`, bundled by its own
//! line in `tauri.conf.json` (its icon too, when it has one), and has its
//! title and description in the frontend's strings; no script in `vegas/`
//! is left out of the catalogue; no old name could ever send a current
//! script to the Recycle Bin (#1928); every name stays inside VEGAS's menu
//! folder; the kill marker script knows Studio's weapon names; and the app's
//! text names no script by an earlier name. Reads sources only.

#[path = "../../native/src/vegas/catalogue.rs"]
mod catalogue;
use catalogue::{CATALOGUE, icon_name, is_bare_script_name};

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn read(relative: &str) -> String {
    std::fs::read_to_string(repo().join(relative))
        .unwrap_or_else(|e| panic!("couldn't read {relative}: {e}"))
}

/// The resource line that bundles `vegas/<name>` into `vegas-scripts/`.
fn resource_line(name: &str) -> String {
    format!("\"../../vegas/{name}\": \"vegas-scripts/{name}\"")
}

#[test]
fn every_script_is_in_the_vegas_folder_and_bundled() {
    let config = read("studio/src-tauri/tauri.conf.json");
    for script in CATALOGUE.scripts {
        let name = CATALOGUE.file_name(script);
        assert!(
            repo().join("vegas").join(&name).is_file(),
            "vegas/{name} is missing"
        );
        assert!(
            config.contains(&resource_line(&name)),
            "tauri.conf.json doesn't bundle {name}: add {}",
            resource_line(&name)
        );
        let icon = icon_name(&name);
        if repo().join("vegas").join(&icon).is_file() {
            assert!(
                config.contains(&resource_line(&icon)),
                "tauri.conf.json doesn't bundle {icon}: add {}",
                resource_line(&icon)
            );
        }
    }
}

/// Tauri reads a resource key with a `*` as a glob, where `[DoD Studio]`
/// would be a set of characters matching one letter, so the scripts are
/// listed one line each.
#[test]
fn no_vegas_resource_line_is_a_glob() {
    let config = read("studio/src-tauri/tauri.conf.json");
    for line in config.lines().filter(|l| l.contains("../../vegas/")) {
        assert!(!line.contains('*'), "a glob in {}", line.trim());
    }
}

#[test]
fn every_script_in_the_vegas_folder_is_in_the_catalogue() {
    let listed: Vec<String> = CATALOGUE
        .scripts
        .iter()
        .map(|s| CATALOGUE.file_name(s))
        .collect();
    for entry in std::fs::read_dir(repo().join("vegas")).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        if name.ends_with(".cs") {
            assert!(
                listed.contains(&name),
                "vegas/{name} isn't in native/src/vegas/catalogue.rs"
            );
        }
    }
}

#[test]
fn every_script_has_its_title_and_description_in_the_strings() {
    let strings = read("studio/src/strings/vegas_scripts.js");
    for script in CATALOGUE.scripts {
        assert_eq!(CATALOGUE.find(script.id), Some(script));
        let start = strings
            .find(&format!("  {}: {{", script.id))
            .unwrap_or_else(|| panic!("strings/vegas_scripts.js has no {} entry", script.id));
        let entry = &strings[start..];
        let entry = &entry[..entry.find('}').unwrap_or(entry.len())];
        assert!(entry.contains("title:"), "{} has no title", script.id);
        assert!(
            entry.contains("description:"),
            "{} has no description",
            script.id
        );
    }
}

/// The quoted texts of `block`, in order.
fn quoted(block: &str) -> Vec<&str> {
    block.split('"').skip(1).step_by(2).collect()
}

#[test]
fn the_kill_marker_script_knows_every_weapon_name() {
    let script = read("vegas/[DoD Studio] Kill Markers.cs");
    let list = script
        .split_once("string[] WEAPONS =")
        .and_then(|(_, rest)| rest.split_once("};"))
        .expect("the script's WEAPONS list")
        .0;
    let known: BTreeSet<&str> = quoted(list).into_iter().collect();
    let english = read("localizations/dod_studio_english.txt");
    let shown: BTreeSet<&str> = english
        .lines()
        .map(quoted)
        .filter(|texts| texts.first().is_some_and(|key| key.starts_with("weapon.")))
        .filter_map(|texts| texts.get(1).copied())
        .collect();
    assert!(!shown.is_empty(), "no weapon names in the English file");
    // A name it lacks makes a rerun take its own marker for the user's.
    assert_eq!(known, shown);
}

#[test]
fn no_old_name_is_another_scripts_current_name() {
    let current: Vec<String> = CATALOGUE
        .scripts
        .iter()
        .map(|s| CATALOGUE.file_name(s))
        .collect();
    for script in CATALOGUE.scripts {
        for old in CATALOGUE.old_file_names(script) {
            assert!(
                !current.contains(&old),
                "{old}, an old name of {}, is a current script",
                script.id
            );
            assert_eq!(CATALOGUE.owner_of_old_name(&old), Some(script));
        }
    }
}

/// Install copies to, and Send to Recycle Bin removes, exactly these names
/// inside `Documents\Vegas Script Menu`, so a name with a separator, a
/// drive, `..` or a trailing dot or space (which Windows drops) could reach
/// another file. The owner asked that nothing else there be touched (#2067).
#[test]
fn every_file_name_is_a_bare_cs_name() {
    for script in CATALOGUE.scripts {
        let current = CATALOGUE.file_name(script);
        for name in std::iter::once(current).chain(CATALOGUE.old_file_names(script)) {
            assert!(
                is_bare_script_name(&name),
                "{name:?} ({}) isn't a bare .cs file name: no / \\ or :, \
                 not . or .., no leading dot, no trailing space or dot",
                script.id
            );
        }
    }
}

/// A rename of the prefix or a script leaves no app text naming the old
/// file or menu name (`strings/render.js`'s relink texts name the script).
#[test]
fn no_app_text_names_a_script_by_an_earlier_name() {
    let strings = repo().join("studio/src/strings");
    let current: Vec<String> = CATALOGUE
        .scripts
        .iter()
        .map(|s| CATALOGUE.file_name(s))
        .collect();
    for entry in std::fs::read_dir(&strings).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "js") {
            continue;
        }
        // A current name may hold an earlier one (a prefix added in
        // front): only what is left once the current ones are out counts.
        let mut text = std::fs::read_to_string(&path).unwrap();
        for name in &current {
            text = text.replace(name.trim_end_matches(".cs"), "");
        }
        for script in CATALOGUE.scripts {
            for old in CATALOGUE.old_file_names(script) {
                let menu_name = old.trim_end_matches(".cs");
                assert!(
                    !text.contains(menu_name),
                    "{} names {menu_name:?}, an earlier name of {}: write {:?}",
                    path.display(),
                    script.id,
                    CATALOGUE.file_name(script).trim_end_matches(".cs")
                );
            }
        }
    }
}
