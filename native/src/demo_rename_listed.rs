//! A rename as Rename Demos' list asks for it (`demo_rename.rs`): the demo is
//! renamed only when it is still the one that was listed. The game's `record`
//! writes over a demo of the same name, and the new one then got the listed
//! one's player, kills and map.

use std::path::Path;

use serde::Deserialize;

use super::{BatchLog, LoggedRename, RenameFailure, RenameOutcome, RenamePair, rename_one};

/// One rename, with the demo's size and date when it was listed.
#[derive(Debug, Clone, Deserialize)]
pub struct ListedRename {
    #[serde(flatten)]
    pub pair: RenamePair,
    pub size_bytes: Option<u64>,
    pub modified_unix_secs: Option<u64>,
}

impl ListedRename {
    /// Whether another recording has the demo's name since. One that is gone,
    /// or that the list knew nothing of, is left to the rename to judge.
    fn is_another_now(&self) -> bool {
        let (size, modified) = size_and_date(Path::new(&self.pair.from));
        let differs =
            |then: Option<u64>, now: Option<u64>| then.zip(now).is_some_and(|(a, b)| a != b);
        differs(self.size_bytes, size) || differs(self.modified_unix_secs, modified)
    }
}

impl From<RenamePair> for ListedRename {
    /// A rename whatever demo has the name now.
    fn from(pair: RenamePair) -> Self {
        Self {
            pair,
            size_bytes: None,
            modified_unix_secs: None,
        }
    }
}

/// [`apply_reporting`](super::apply_reporting) for the demos that are still
/// the ones listed; the others are reported, and keep their names. Each is
/// checked right before its own rename: a batch on a slow drive takes a while,
/// and the game can record over a demo further down it.
pub fn apply_listed(
    renames: &[ListedRename],
    log_dir: &Path,
    convert_records: &Path,
    on_done: &mut dyn FnMut(usize, usize),
) -> RenameOutcome {
    let mut outcome = RenameOutcome::default();
    let todo: Vec<&ListedRename> = (renames.iter())
        .filter(|r| r.pair.from != r.pair.to)
        .collect();
    let mut log = BatchLog::new(log_dir);
    for (i, listed) in todo.iter().enumerate() {
        let pair = &listed.pair;
        let renamed = if listed.is_another_now() {
            Err(crate::messages::rename_undo::CHANGED_SINCE_LISTED.to_string())
        } else {
            rename_one(pair, convert_records).map_err(|not_done| not_done.why)
        };
        match renamed {
            Ok(()) => {
                outcome.renamed.push(pair.clone());
                log.renamed(LoggedRename::of(pair.clone()));
            }
            Err(error) => outcome.failed.push(RenameFailure {
                from: pair.from.clone(),
                to: pair.to.clone(),
                error,
            }),
        }
        on_done(i + 1, todo.len());
    }
    let (path, without_undo) = log.finish();
    outcome.log = path.map(|p| p.to_string_lossy().to_string());
    outcome.without_undo = without_undo;
    outcome
}

/// The size and the modified time, in Unix seconds, of the file at `path`.
pub(super) fn size_and_date(path: &Path) -> (Option<u64>, Option<u64>) {
    let Ok(details) = std::fs::metadata(path) else {
        return (None, None);
    };
    let modified = details.modified().ok();
    let since = modified.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    (Some(details.len()), since.map(|d| d.as_secs()))
}
