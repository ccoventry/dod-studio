//! The Overviews page's edits for each map, kept on this PC as they are made.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::Serialize;

use super::files::{safe, sidecar_path};

/// The page's saved edits for `map`: `%APPDATA%/dod-studio/overviews/<map>.json`.
pub fn edits_path(map: &str) -> PathBuf {
    crate::shared::paths::get_appdata_dir()
        .join("overviews")
        .join(format!("{}.json", safe(map)))
}

/// A file of edits that couldn't be read, written or removed.
#[derive(Debug)]
pub struct EditsError {
    path: PathBuf,
    source: std::io::Error,
}

impl EditsError {
    fn at(path: &Path) -> impl FnOnce(std::io::Error) -> Self {
        move |source| Self {
            path: path.to_path_buf(),
            source,
        }
    }
}

impl std::fmt::Display for EditsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&crate::messages::path_failed(
            self.path.display(),
            &self.source,
        ))
    }
}

impl std::error::Error for EditsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

/// A map's edits, and what stood in the way of them.
#[derive(Debug, Default, Serialize, PartialEq)]
pub struct LoadedEdits {
    pub edits: Option<serde_json::Value>,
    /// This PC's own file held no edits that can be read (a power cut can
    /// leave it empty), and was renamed to this, so the next edit doesn't
    /// write over it. `edits` are then the ones saved with the overview.
    pub set_aside: Option<String>,
}

/// The page's edits for `map`: this PC's own, else the ones saved beside
/// the install's overview ([`sidecar_path`]). An error when this PC's file is
/// there and can't be opened now: the page must not start from nothing then,
/// or its next edit would replace them all.
pub fn load(install: Option<&Path>, map: &str) -> Result<LoadedEdits, EditsError> {
    load_from(
        &edits_path(map),
        install.map(|i| sidecar_path(i, map)).as_deref(),
    )
}

fn load_from(own: &Path, sidecar: Option<&Path>) -> Result<LoadedEdits, EditsError> {
    let mut set_aside = None;
    match std::fs::read(own) {
        Ok(file) => match serde_json::from_slice(&file) {
            Ok(edits) => {
                return Ok(LoadedEdits {
                    edits: Some(edits),
                    set_aside,
                });
            }
            Err(_) => set_aside = Some(put_aside(own).map_err(EditsError::at(own))?),
        },
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(EditsError::at(own)(e)),
    }
    let edits = sidecar
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|file| serde_json::from_slice(&file).ok());
    Ok(LoadedEdits { edits, set_aside })
}

/// Renames the file at `path` to the first free `<name>.unreadable`,
/// `<name>.unreadable-2` and so on. Returns where it is now.
fn put_aside(path: &Path) -> std::io::Result<String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let aside = (1u32..)
        .map(|n| match n {
            1 => path.with_file_name(format!("{name}.unreadable")),
            n => path.with_file_name(format!("{name}.unreadable-{n}")),
        })
        .find(|aside| !aside.exists())
        .unwrap_or_else(|| path.to_path_buf());
    std::fs::rename(path, &aside)?;
    Ok(aside.display().to_string())
}

/// Forgets the page's edits for `map`. Nothing saved is not an error.
pub fn remove(map: &str) -> Result<(), EditsError> {
    let path = edits_path(map);
    match std::fs::remove_file(&path) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(EditsError::at(&path)(e)),
        _ => Ok(()),
    }
}

/// Keeps `edits` as this PC's own for `map`.
pub fn save(map: &str, edits: &serde_json::Value) -> Result<(), EditsError> {
    save_to(&edits_path(map), edits)
}

fn save_to(path: &Path, edits: &serde_json::Value) -> Result<(), EditsError> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(EditsError::at(dir))?;
    }
    let text = serde_json::to_string_pretty(edits)
        .map_err(|e| EditsError::at(path)(std::io::Error::other(e)))?;
    crate::utils::file_replace::replace(path, &text).map_err(EditsError::at(path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;
    use serde_json::json;

    #[test]
    fn edits_come_back_as_they_were_saved() {
        let dir = Scratch::new("overview_edits_saved");
        let own = dir.path().join("overviews").join("dod_x.json");
        assert_eq!(load_from(&own, None).unwrap(), LoadedEdits::default());
        save_to(&own, &json!({"theme": "a", "labels": [1, 2, 3]})).unwrap();
        save_to(&own, &json!({"theme": "b"})).unwrap();
        let loaded = load_from(&own, None).unwrap();
        assert_eq!(loaded.edits, Some(json!({"theme": "b"})));
        assert_eq!(loaded.set_aside, None);
    }

    /// What a power cut in the middle of a write left: a cut-off file, and
    /// one of the right size with nothing in it.
    #[test]
    fn a_file_that_cannot_be_read_is_kept_and_the_saved_overviews_edits_stand_in() {
        let dir = Scratch::new("overview_edits_damaged");
        let own = dir.path().join("dod_x.json");
        let sidecar = dir.path().join("dod_x.dodstudio.json");
        std::fs::write(&sidecar, r#"{"theme":"saved"}"#).unwrap();
        for (n, damaged) in [&b"{\"theme\": \"mi"[..], &[0u8; 64][..]]
            .iter()
            .enumerate()
        {
            std::fs::write(&own, damaged).unwrap();
            let loaded = load_from(&own, Some(&sidecar)).unwrap();
            assert_eq!(loaded.edits, Some(json!({"theme": "saved"})), "{n}");
            let aside = loaded.set_aside.unwrap();
            assert_eq!(std::fs::read(&aside).unwrap(), *damaged);
            assert!(!own.exists());
        }
        assert!(dir.path().join("dod_x.json.unreadable-2").is_file());
        // The next start has nothing to say about it.
        assert_eq!(load_from(&own, None).unwrap(), LoadedEdits::default());
    }

    #[test]
    fn a_file_that_cannot_be_opened_is_an_error_not_an_empty_start() {
        let dir = Scratch::new("overview_edits_held");
        // A folder at its name: there, and not readable as a file.
        let own = dir.path().join("dod_x.json");
        std::fs::create_dir(&own).unwrap();
        let refused = load_from(&own, None).unwrap_err().to_string();
        assert!(refused.contains("dod_x.json"), "{refused}");
        assert!(own.is_dir());
    }
}
