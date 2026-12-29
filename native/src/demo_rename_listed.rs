//! A rename as Rename Demos' list asks for it (`demo_rename.rs`): the demo is
//! renamed only when it is still the one that was listed. The game's `record`
//! writes over a demo of the same name, and the new one then got the listed
//! one's player, kills and map.

use std::path::Path;

use serde::Deserialize;

use super::{RenameFailure, RenameOutcome, RenamePair, apply_reporting};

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

/// [`apply_reporting`] for the demos that are still the ones listed; the
/// others are reported, and keep their names.
pub fn apply_listed(
    renames: &[ListedRename],
    log_dir: &Path,
    convert_records: &Path,
    on_done: &mut dyn FnMut(usize, usize),
) -> RenameOutcome {
    let (changed, same): (Vec<&ListedRename>, Vec<&ListedRename>) =
        renames.iter().partition(|r| r.is_another_now());
    let pairs: Vec<RenamePair> = same.iter().map(|r| r.pair.clone()).collect();
    let mut outcome = apply_reporting(&pairs, log_dir, convert_records, on_done);
    outcome.failed.extend(changed.iter().map(|r| RenameFailure {
        from: r.pair.from.clone(),
        to: r.pair.to.clone(),
        error: crate::messages::RENAME_CHANGED_SINCE_LISTED.to_string(),
    }));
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
