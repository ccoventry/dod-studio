//! Which VEGAS Pro scripts DoD Studio ships (#2067), and the names their
//! files have had (#1928). The Render tab's script picker lists these; adding
//! a script is one entry here, its `.cs` file (and `.cs.png` icon, if it has
//! one) in the repo's `vegas` folder, its lines in `tauri.conf.json`'s
//! resources and its title and description in `studio/src/strings/vegas_scripts.js`
//! (`source-checks/tests/vegas_catalogue.rs` checks the last three).
//!
//! No dependencies and no `crate::` paths: `source-checks` includes this file
//! with `#[path]`, so those checks run before any compile of `native`.

/// One script Studio can put in VEGAS's script menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VegasScript {
    /// The script's key over IPC and in the frontend's strings catalogue;
    /// never changes, whatever the file is called.
    pub id: &'static str,
    /// The file name after [`Catalogue::prefix`], without `.cs`.
    pub stem: &'static str,
    /// Whole file names this script had before, other than a change of
    /// prefix ([`Catalogue::past_prefixes`] covers that): a file of one of
    /// these names in VEGAS's menu folder is an old copy of it.
    pub old_names: &'static [&'static str],
}

/// The scripts, and how their files are named.
#[derive(Debug, Clone, Copy)]
pub struct Catalogue {
    /// What every script's file name starts with. The one place to change it:
    /// the files in `vegas/` and their resource lines are renamed with it,
    /// and the old prefix goes in [`Self::past_prefixes`].
    pub prefix: &'static str,
    /// Prefixes the file names had before, so copies under them are found as
    /// old copies.
    pub past_prefixes: &'static [&'static str],
    /// The scripts, in the order the picker lists them.
    pub scripts: &'static [VegasScript],
}

/// The scripts DoD Studio ships. Every name starts `[DoD Studio] ` (#2067);
/// Studio's own two were `DoD Studio Nameplates.cs` and `DoD Studio Relink
/// Clips.cs` before, so a copy under those names shows as an old copy.
pub const CATALOGUE: Catalogue = Catalogue {
    prefix: "[DoD Studio] ",
    past_prefixes: &["DoD Studio "],
    scripts: &[
        // #429: nameplates over each clip, from the EDL's clip list.
        VegasScript {
            id: "nameplates",
            stem: "Nameplates",
            old_names: &[],
        },
        // #2067: what looks wrong in a project, before it is rendered.
        VegasScript {
            id: "check_my_movie",
            stem: "Check My Movie",
            old_names: &[],
        },
        // #1514: points a project's clips at their moved or renamed files.
        VegasScript {
            id: "relink_clips",
            stem: "Relink Clips",
            old_names: &[],
        },
    ],
};

/// The extension of a script file.
const SCRIPT_EXTENSION: &str = ".cs";
/// What VEGAS adds to a script's file name for its 16x16 menu icon
/// (`Name.cs.png`).
const ICON_SUFFIX: &str = ".png";

impl Catalogue {
    /// The script's file name now: prefix, stem and `.cs`.
    pub fn file_name(&self, script: &VegasScript) -> String {
        format!("{}{}{SCRIPT_EXTENSION}", self.prefix, script.stem)
    }

    /// Every earlier file name of the script: its stem under each past
    /// prefix, then its own old names. Never its current name.
    pub fn old_file_names(&self, script: &VegasScript) -> Vec<String> {
        let current = self.file_name(script);
        let candidates = self
            .past_prefixes
            .iter()
            .map(|prefix| format!("{prefix}{}{SCRIPT_EXTENSION}", script.stem))
            .chain(script.old_names.iter().map(|name| (*name).to_string()));
        let mut names: Vec<String> = Vec::new();
        for name in candidates {
            if name != current && !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }

    /// The script with this id.
    pub fn find(&self, id: &str) -> Option<&'static VegasScript> {
        self.scripts.iter().find(|script| script.id == id)
    }

    /// The script whose earlier file name this is.
    pub fn owner_of_old_name(&self, file_name: &str) -> Option<&'static VegasScript> {
        self.scripts.iter().find(|script| {
            self.old_file_names(script)
                .iter()
                .any(|name| name == file_name)
        })
    }
}

/// The icon file VEGAS shows beside the script `file_name` (`X.cs` → `X.cs.png`).
pub fn icon_name(file_name: &str) -> String {
    format!("{file_name}{ICON_SUFFIX}")
}

/// Characters Windows refuses in a file name, beyond the separators.
const NOT_IN_A_FILE_NAME: &[char] = &['<', '>', '"', '|', '?', '*'];

/// Whether `name` is a plain script file name that stays inside the folder
/// it is joined to: no `/`, `\` or `:`, not `.` or `..`, no leading dot, no
/// trailing space or dot before `.cs`, nothing Windows refuses in a name, and
/// ending `.cs`. Install copies to and **Send to Recycle Bin** removes
/// exactly these names in VEGAS's menu folder, so a catalogue name of any
/// other shape could reach outside it (`source-checks/tests/vegas_catalogue.rs`).
pub fn is_bare_script_name(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(SCRIPT_EXTENSION) else {
        return false;
    };
    !stem.is_empty()
        && !name.starts_with('.')
        && !stem.ends_with([' ', '.'])
        && !name.contains(['/', '\\', ':'])
        && !name.contains(NOT_IN_A_FILE_NAME)
        && !name.chars().any(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A catalogue named the way the owner's scripts may be (#2067), after
    /// a change from the current prefix.
    const BRACKETED: Catalogue = Catalogue {
        prefix: "[DoD Studio] ",
        past_prefixes: &["DoD Studio "],
        scripts: &[VegasScript {
            id: "fill_nameplates",
            stem: "Fill Nameplates",
            old_names: &["Fill Nameplates.cs"],
        }],
    };

    #[test]
    fn a_file_name_is_prefix_stem_and_extension() {
        let script = &CATALOGUE.scripts[0];
        assert_eq!(CATALOGUE.file_name(script), "[DoD Studio] Nameplates.cs");
        assert_eq!(
            BRACKETED.file_name(&BRACKETED.scripts[0]),
            "[DoD Studio] Fill Nameplates.cs"
        );
    }

    #[test]
    fn old_names_are_the_past_prefixes_then_the_scripts_own() {
        assert_eq!(
            BRACKETED.old_file_names(&BRACKETED.scripts[0]),
            ["DoD Studio Fill Nameplates.cs", "Fill Nameplates.cs"]
        );
    }

    #[test]
    fn studios_own_scripts_were_named_without_the_brackets() {
        let names: Vec<Vec<String>> = CATALOGUE
            .scripts
            .iter()
            .filter(|script| ["nameplates", "relink_clips"].contains(&script.id))
            .map(|script| CATALOGUE.old_file_names(script))
            .collect();
        assert_eq!(
            names,
            [["DoD Studio Nameplates.cs"], ["DoD Studio Relink Clips.cs"]]
        );
    }

    #[test]
    fn a_bare_script_name_stays_in_its_folder() {
        for good in [
            "[DoD Studio] Nameplates.cs",
            "DoD Studio Relink Clips.cs",
            "x.cs",
        ] {
            assert!(is_bare_script_name(good), "{good}");
        }
        for bad in [
            "..\\Fill Nameplates.cs",
            "../Fill Nameplates.cs",
            "sub/x.cs",
            "C:x.cs",
            "x.cs:stream",
            "..",
            ".",
            ".cs",
            ".hidden.cs",
            "x .cs",
            "x..cs",
            "x.cs ",
            "x.txt",
            "x.cs.png",
            "a*.cs",
            "a?.cs",
            "a\tb.cs",
            "",
        ] {
            assert!(!is_bare_script_name(bad), "{bad:?}");
        }
    }

    #[test]
    fn an_old_name_equal_to_the_current_one_is_left_out_and_a_repeat_listed_once() {
        const SAME: Catalogue = Catalogue {
            prefix: "A ",
            past_prefixes: &["A ", "B "],
            scripts: &[VegasScript {
                id: "x",
                stem: "X",
                old_names: &["A X.cs", "B X.cs"],
            }],
        };
        assert_eq!(SAME.old_file_names(&SAME.scripts[0]), ["B X.cs"]);
    }

    #[test]
    fn an_old_name_finds_its_script_and_a_current_or_other_name_does_not() {
        assert_eq!(
            BRACKETED
                .owner_of_old_name("Fill Nameplates.cs")
                .map(|s| s.id),
            Some("fill_nameplates")
        );
        assert!(
            BRACKETED
                .owner_of_old_name("[DoD Studio] Fill Nameplates.cs")
                .is_none()
        );
        assert!(BRACKETED.owner_of_old_name("Other.cs").is_none());
    }

    #[test]
    fn ids_and_file_names_are_unique() {
        let ids: std::collections::HashSet<_> = CATALOGUE.scripts.iter().map(|s| s.id).collect();
        let files: std::collections::HashSet<_> = CATALOGUE
            .scripts
            .iter()
            .map(|s| CATALOGUE.file_name(s))
            .collect();
        assert_eq!(ids.len(), CATALOGUE.scripts.len());
        assert_eq!(files.len(), CATALOGUE.scripts.len());
    }

    #[test]
    fn an_icon_is_the_script_file_name_plus_png() {
        assert_eq!(
            icon_name("[DoD Studio] Fill Nameplates.cs"),
            "[DoD Studio] Fill Nameplates.cs.png"
        );
    }

    #[test]
    fn find_looks_up_by_id() {
        assert_eq!(
            CATALOGUE.find("relink_clips").map(|s| s.stem),
            Some("Relink Clips")
        );
        assert!(CATALOGUE.find("Relink Clips").is_none());
    }
}
