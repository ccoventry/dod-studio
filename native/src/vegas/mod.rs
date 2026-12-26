//! Putting DoD Studio's VEGAS Pro scripts into VEGAS's script menu (#429,
//! #1514, #2067). VEGAS lists the scripts in `Documents\Vegas Script Menu`;
//! the app ships the scripts in the repo's `vegas` folder and copies the ones
//! the user picks there on request. [`catalogue`] lists them; [`menu`] reads
//! and changes the menu folder.

use std::path::{Path, PathBuf};

pub mod catalogue;
pub mod menu;

pub use catalogue::{CATALOGUE, Catalogue, VegasScript};

use crate::messages::vegas as msg;

/// The folder VEGAS reads its script menu from, inside `documents`.
const MENU_FOLDER: &str = "Vegas Script Menu";

/// Why reading or changing VEGAS's script menu failed.
#[derive(Debug)]
pub enum VegasError {
    /// Neither the bundle nor the repo holds every script of the catalogue.
    NoScripts,
    /// Windows gave no Documents folder.
    NoDocuments,
    /// The menu folder couldn't be made.
    CreateMenuFolder {
        folder: PathBuf,
        source: std::io::Error,
    },
    /// A script or its icon couldn't be copied into the menu folder.
    Copy {
        from: PathBuf,
        to: PathBuf,
        source: std::io::Error,
    },
    /// A shipped script couldn't be read to compare with the installed copy.
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    /// An id the catalogue doesn't have.
    UnknownScript(String),
    /// A file name that isn't an earlier name of a catalogue script: only
    /// those are ever removed.
    NotAnOldCopy(String),
    /// An old copy couldn't go to the Recycle Bin.
    Recycle { path: PathBuf, reason: String },
}

impl std::fmt::Display for VegasError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::NoScripts => msg::NO_SCRIPTS.to_string(),
            Self::NoDocuments => msg::NO_DOCUMENTS.to_string(),
            Self::CreateMenuFolder { folder, source } => {
                msg::create_menu_folder(folder.display(), source)
            }
            Self::Copy { from, to, source } => {
                msg::copy_failed(from.display(), to.display(), source)
            }
            Self::Read { path, source } => msg::read_failed(path.display(), source),
            Self::UnknownScript(id) => msg::unknown_script(id),
            Self::NotAnOldCopy(name) => msg::not_an_old_copy(name),
            Self::Recycle { path, reason } => msg::recycle_failed(path.display(), reason),
        };
        f.write_str(&text)
    }
}

impl std::error::Error for VegasError {}

/// The scripts as the repo has them, for a dev build, which has no bundled copy.
pub fn dev_script_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("vegas")
}

/// The folder to install from: the app's bundled copy (`vegas-scripts` in its
/// resources), else the repo's; a debug build tries the repo's first, as
/// [`crate::blender::scripts_dir`] does. Only a folder holding every script of
/// [`CATALOGUE`] counts, so an older bundle never installs half of them.
/// `None` when neither has them all.
pub fn script_source(bundled_dir: Option<&Path>) -> Option<PathBuf> {
    let bundled = bundled_dir.map(Path::to_path_buf);
    let order = if cfg!(debug_assertions) {
        [Some(dev_script_dir()), bundled]
    } else {
        [bundled, Some(dev_script_dir())]
    };
    order
        .into_iter()
        .flatten()
        .find(|dir| holds_every_script(&CATALOGUE, dir))
}

/// Whether `dir` holds the `.cs` file of every script of `catalogue`.
fn holds_every_script(catalogue: &Catalogue, dir: &Path) -> bool {
    catalogue
        .scripts
        .iter()
        .all(|script| dir.join(catalogue.file_name(script)).is_file())
}

/// The user's real Documents folder (it may be redirected, for example to
/// OneDrive), from Windows' known-folder lookup.
pub fn documents_dir() -> Result<PathBuf, VegasError> {
    dirs::document_dir().ok_or(VegasError::NoDocuments)
}

/// VEGAS's script menu folder inside `documents`.
pub fn menu_folder(documents: &Path) -> PathBuf {
    documents.join(MENU_FOLDER)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    #[test]
    fn the_repo_holds_every_script() {
        let found = script_source(None).expect("vegas/ holds the scripts");
        for script in CATALOGUE.scripts {
            assert!(
                found.join(CATALOGUE.file_name(script)).is_file(),
                "{}",
                script.id
            );
        }
    }

    #[test]
    fn a_folder_missing_one_script_is_not_a_source() {
        let scratch = Scratch::new("vegas_bundled_partial");
        let first = CATALOGUE.file_name(&CATALOGUE.scripts[0]);
        std::fs::write(scratch.path().join(first), "only one").unwrap();
        assert!(!holds_every_script(&CATALOGUE, scratch.path()));
        let found = script_source(Some(scratch.path()));
        // Only the repo's copy can answer.
        assert!(found.is_none_or(|f| f != scratch.path()));
    }

    #[test]
    fn square_brackets_in_file_names_are_plain_characters() {
        // The owner's scripts may start with "[DoD Studio] " (#2067); a
        // glob would read the brackets as a set of characters.
        const BRACKETED: Catalogue = Catalogue {
            prefix: "[DoD Studio] ",
            past_prefixes: &[],
            scripts: &[VegasScript {
                id: "x",
                stem: "X",
                old_names: &[],
            }],
        };
        let scratch = Scratch::new("vegas_bracket_source");
        assert!(!holds_every_script(&BRACKETED, scratch.path()));
        std::fs::write(scratch.path().join("D.cs"), "a one-letter match").unwrap();
        assert!(!holds_every_script(&BRACKETED, scratch.path()));
        std::fs::write(scratch.path().join("[DoD Studio] X.cs"), "x").unwrap();
        assert!(holds_every_script(&BRACKETED, scratch.path()));
    }

    #[test]
    fn the_menu_folder_is_vegas_script_menu_in_documents() {
        assert_eq!(
            menu_folder(Path::new("D:/Docs")),
            Path::new("D:/Docs").join("Vegas Script Menu")
        );
    }

    #[test]
    fn errors_name_what_failed() {
        let err = VegasError::Copy {
            from: PathBuf::from("a.cs"),
            to: PathBuf::from("b.cs"),
            source: std::io::Error::other("denied"),
        };
        assert_eq!(err.to_string(), "a.cs to b.cs: denied");
        assert!(
            VegasError::NotAnOldCopy("Mine.cs".into())
                .to_string()
                .starts_with("Mine.cs isn't")
        );
    }
}
