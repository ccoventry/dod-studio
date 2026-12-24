//! This PC's id (#1085), kept in a small file of its own beside settings.json
//! as well: every project files its folders under it, and a Studio from
//! before it existed (v0.2.1) saves settings.json without the field. A new id
//! then would send every saved project back to Configuration's folders
//! (#1530). Not in the settings snapshot's file, which a new PC doesn't have
//! until an older project opens (`project_settings_snapshot.rs`).

use std::io::ErrorKind;
use std::path::Path;

/// The file's name, in the app's settings folder. Plain text: the id alone.
const FILE_NAME: &str = "pc_id.txt";
/// Longer than any id the frontend makes (a UUID, or `pc-<time>-<random>`).
const MAX_LEN: usize = 64;

/// `text` as an id, or `None` for something that can't be one.
fn id_in(text: &str) -> Option<&str> {
    let id = text.trim();
    let usable = !id.is_empty()
        && id.len() <= MAX_LEN
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    usable.then_some(id)
}

/// The id this PC goes by: the one kept in `dir`, else `from_settings`, which
/// is then kept there. Empty when neither has one: the frontend makes one and
/// saves it. The kept one wins over a different one in settings.json, which
/// may be another PC's copied here. Blocks on the disk; a failure is logged
/// and leaves `from_settings` standing.
pub(crate) fn keep_in(dir: &Path, from_settings: &str) -> String {
    let path = dir.join(FILE_NAME);
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            if let Some(id) = id_in(&text) {
                return id.to_string();
            }
        }
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => {
            native::log_markdown(&crate::messages::settings::pc_id_not_kept(&path, e));
            return from_settings.to_string();
        }
    }
    let Some(id) = id_in(from_settings) else {
        return from_settings.to_string();
    };
    let written = std::fs::create_dir_all(dir)
        .map_err(|e| e.to_string())
        .and_then(|()| crate::file_replace::replace_file(&path, id));
    if let Err(e) = written {
        native::log_markdown(&crate::messages::settings::pc_id_not_kept(&path, e));
    }
    id.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    /// #1530: v0.2.1 saves settings.json without the id. The next start of
    /// this build still goes by the same one.
    #[test]
    fn an_id_an_older_build_dropped_from_settings_comes_back() {
        let dir = Scratch::new("pc_id_dropped");
        assert_eq!(keep_in(dir.path(), "3f2a-01"), "3f2a-01");
        assert_eq!(keep_in(dir.path(), ""), "3f2a-01");
    }

    /// settings.json copied from another PC brings that PC's id along.
    #[test]
    fn the_kept_id_wins_over_another_in_settings() {
        let dir = Scratch::new("pc_id_copied");
        keep_in(dir.path(), "this-pc");
        assert_eq!(keep_in(dir.path(), "other-pc"), "this-pc");
    }

    #[test]
    fn a_new_pc_has_none_until_the_frontend_makes_one() {
        let dir = Scratch::new("pc_id_new");
        assert_eq!(keep_in(dir.path(), ""), "");
        assert!(!dir.path().join(FILE_NAME).exists());
    }

    #[test]
    fn a_damaged_file_gives_way_to_the_settings_id() {
        let dir = Scratch::new("pc_id_damaged");
        std::fs::write(dir.path().join(FILE_NAME), "\0\0 not an id").expect("write");
        assert_eq!(keep_in(dir.path(), "3f2a"), "3f2a");
        assert_eq!(keep_in(dir.path(), ""), "3f2a");
    }
}
