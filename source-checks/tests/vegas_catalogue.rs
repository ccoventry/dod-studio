//! The VEGAS script catalogue (`native/src/vegas/catalogue.rs`, #2067) agrees
//! with what ships: every script's file is in `vegas/`, bundled by its own
//! line in `tauri.conf.json` (its icon too, when it has one), and has its
//! title and description in the frontend's strings; no script in `vegas/`
//! is left out of the catalogue; and no old name could ever send a current
//! script to the Recycle Bin (#1928). Reads sources only.

#[path = "../../native/src/vegas/catalogue.rs"]
mod catalogue;
use catalogue::{CATALOGUE, icon_name};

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
