//! Rename Demos and the convert record (#1561): the record follows a rename
//! whole or not at all, and a rename a closed Studio cut off is judged by
//! the files at the next start.
//!
//! The order is the point. [`prepare_follow`] works out the records as they
//! will be and writes each to a temporary file (`<record>.<pid>.follow.tmp`)
//! BEFORE the first file moves; [`Prepared::commit`] renames them in after
//! the last one moved. A Studio that is cut off anywhere in between leaves
//! the temporary files, and [`recover_follow_tmps`] looks at where the files
//! are: all at the new names finishes the follow, all at the old names drops
//! it, some of each (the demo moved, its kept original did not) takes the
//! names the files are at, and a drive or file that can't be told about now
//! waits for the next recovery.

use super::record::{
    BatchFile, ConvertEntry, Holds, batches, holds_files, live_entries, other_volume, read,
    same_path, same_volume, save, tmp_pid,
};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Why the record could not follow a rename.
#[derive(Debug)]
pub enum FollowError {
    /// A live entry not being moved already names this path: two live
    /// entries for one file would hide one of them.
    Taken(PathBuf),
    /// A file of an entry on another known volume can't be read now, so
    /// whose it is can't be told: nothing is decided, the rename is tried
    /// again later.
    Unreadable(PathBuf),
    /// A record could not be written; none was changed.
    Io(std::io::Error),
}

impl std::fmt::Display for FollowError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use crate::messages::protocol47 as m;
        match self {
            Self::Taken(path) => f.write_str(&m::follow_taken(path.display())),
            Self::Unreadable(path) => f.write_str(&m::follow_unreadable(path.display())),
            Self::Io(e) => write!(f, "{e}"),
        }
    }
}

/// The temporary file a [`Prepared`] writes beside `record`, apart from
/// [`super::record::tmp_path`] so a `save` of the same record never meets it.
pub(super) fn follow_tmp_path(record: &Path) -> PathBuf {
    record.with_extension(format!("json.{}.follow.tmp", std::process::id()))
}

/// The records as a rename will leave them, each written to its temporary
/// file, waiting for the files to move.
#[derive(Debug)]
pub struct Prepared {
    files: Vec<BatchFile>,
    changed: usize,
}

impl Prepared {
    /// How many entries will follow.
    pub fn changed(&self) -> usize {
        self.changed
    }

    /// Renames every temporary record in, after the files moved. A rename
    /// that fails puts back the records already renamed in, from what they
    /// were, and leaves the rest: the caller puts the files back and then
    /// [`Self::cancel`]s, or leaves them for recovery when a file is stuck.
    /// Returns how many entries followed.
    ///
    /// # Errors
    /// [`FollowError::Io`]; no record was changed.
    pub fn commit(&self) -> Result<usize, FollowError> {
        let before: Vec<Option<BatchFile>> = self.files.iter().map(|f| read(&f.path)).collect();
        for (i, f) in self.files.iter().enumerate() {
            // Our own record files: replacing them is the point.
            if let Err(e) = std::fs::rename(follow_tmp_path(&f.path), &f.path) {
                for old in before[..i].iter().flatten() {
                    if let Err(back) = save(old) {
                        crate::log_markdown(&crate::messages::protocol47::record_not_updated(
                            old.path.display(),
                            back,
                        ));
                    }
                }
                return Err(FollowError::Io(e));
            }
        }
        Ok(self.changed)
    }

    /// Removes the temporary records: the files did not move.
    pub fn cancel(&self) {
        for f in &self.files {
            // A temporary record that stays is judged by the next recovery,
            // by where the files are, so a failed removal loses nothing.
            let _ = std::fs::remove_file(follow_tmp_path(&f.path));
        }
    }
}

/// Before Rename Demos moves files (`moves`: each `(from, to)`, the demo
/// and its kept originals) in a folder on `volume`: the records as they
/// will be once every entry naming a `from` as its demo or its kept original
/// follows it, each written to a temporary file; but not an entry recorded
/// on another volume, unless its files are what is being moved: that is
/// another stick used at the same letter (#1561). With no readable serial
/// (`volume` None) an entry with a volume recorded is another's the same
/// way. Refused when a live entry not being moved already names a `to` on
/// the same volume (one on another volume whose files are not there does
/// not). The caller holds the lock and moves the files, then commits.
///
/// # Errors
/// [`FollowError`]; nothing is written.
pub fn prepare_follow(
    dir: &Path,
    moves: &[(PathBuf, PathBuf)],
    volume: Option<u32>,
) -> Result<Prepared, FollowError> {
    let is_from = |p: &Path| moves.iter().any(|(from, _)| same_path(p, from));
    let mut changed = 0;
    let mut moved_volumes = Vec::new();
    let mut touched: Vec<BatchFile> = Vec::new();
    for mut file in batches(dir) {
        let mut this_file = false;
        for e in &mut file.batch.entries {
            let mut renamed = e.clone();
            let mut this = false;
            for (from, to) in moves {
                if same_path(&renamed.path, from) {
                    renamed.path.clone_from(to);
                    this = true;
                }
                if same_path(&renamed.kept, from) {
                    renamed.kept.clone_from(to);
                    this = true;
                }
            }
            if !this {
                continue;
            }
            // Before the files move, the entry's files are where it says.
            if other_volume(e.volume, volume) {
                match holds_files(e) {
                    Holds::Yes => {}
                    Holds::No => continue,
                    Holds::Unreadable => return Err(FollowError::Unreadable(e.path.clone())),
                }
            }
            *e = renamed;
            if e.state.is_live() {
                moved_volumes.push(e.volume);
            }
            changed += 1;
            this_file = true;
        }
        if this_file {
            touched.push(file);
        }
    }
    if touched.is_empty() {
        return Ok(Prepared {
            files: touched,
            changed: 0,
        });
    }
    for l in live_entries(dir) {
        if is_from(&l.entry.path) || is_from(&l.entry.kept) {
            continue;
        }
        for (_, to) in moves {
            if (same_path(&l.entry.path, to) || same_path(&l.entry.kept, to))
                && moved_volumes
                    .iter()
                    .any(|v| same_volume(*v, l.entry.volume))
                && !another_sticks_and_away(&l.entry, volume)
            {
                return Err(FollowError::Taken(to.clone()));
            }
        }
    }
    write_tmps(&touched).map_err(FollowError::Io)?;
    Ok(Prepared {
        files: touched,
        changed,
    })
}

/// Whether `entry` is another stick's (a volume recorded that is not the one
/// the files are on, or can't be told) and its files are not there: it does
/// not hold the name it carries.
fn another_sticks_and_away(entry: &ConvertEntry, volume: Option<u32>) -> bool {
    entry.volume.is_some() && other_volume(entry.volume, volume) && holds_files(entry) == Holds::No
}

/// Prepares and commits at once, for a caller that has nothing to do
/// between (the files already moved).
///
/// # Errors
/// [`FollowError`]; no record was changed.
pub fn follow_rename(
    dir: &Path,
    moves: &[(PathBuf, PathBuf)],
    volume: Option<u32>,
) -> Result<usize, FollowError> {
    prepare_follow(dir, moves, volume)?.commit()
}

/// Writes every batch in `files` to its temporary file, flushed to disk;
/// all or none.
fn write_tmps(files: &[BatchFile]) -> std::io::Result<()> {
    for f in files {
        let written = serde_json::to_vec_pretty(&f.batch)
            .map_err(std::io::Error::other)
            .and_then(|json| {
                let mut out = std::fs::File::create(follow_tmp_path(&f.path))?;
                out.write_all(&json)?;
                out.sync_all()
            });
        if let Err(e) = written {
            for f in files {
                // As in `cancel`: one that stays is judged by the next
                // recovery, and nothing has moved yet.
                let _ = std::fs::remove_file(follow_tmp_path(&f.path));
            }
            return Err(e);
        }
    }
    Ok(())
}

/// What recovery did with one temporary record of a Studio no longer
/// running.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FollowKind {
    /// The record follows the files: each `(old, new)` name now in it.
    Finished(Vec<(PathBuf, PathBuf)>),
    /// Nothing to finish (the files never moved, or changed since): the
    /// temporary record was removed, with why.
    Dropped(&'static str),
    /// Can't be told now (a drive away, a file in use, a record that could
    /// not be saved): the temporary record stays for the next recovery.
    Waiting(String),
}

/// One temporary record and what became of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FollowOutcome {
    pub tmp: PathBuf,
    pub kind: FollowKind,
}

/// Judges every half-done rename's temporary record in `dir` left by a
/// Studio that is no longer running (`alive` says which process ids run),
/// as the module doc says. Only the paths of the entries it renamed are
/// written onto the record as it is now, and only for an entry whose other
/// fields are still what the temporary record saw. The caller holds the
/// record lock.
pub fn recover_follow_tmps(dir: &Path, alive: &dyn Fn(u32) -> bool) -> Vec<FollowOutcome> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let lower = name.to_ascii_lowercase();
        let Some(pid) = tmp_pid(&lower).filter(|_| lower.ends_with(".follow.tmp")) else {
            continue;
        };
        let Some(end) = lower.find(".json.").map(|at| at + ".json".len()) else {
            continue;
        };
        if pid == std::process::id() || alive(pid) {
            continue;
        }
        let tmp = entry.path();
        let kind = judge(&dir.join(&name[..end]), &tmp);
        let kind = if matches!(kind, FollowKind::Waiting(_)) {
            kind
        } else if let Err(e) = std::fs::remove_file(&tmp) {
            // Still there, so the next recovery judges it again.
            FollowKind::Waiting(crate::messages::protocol47::follow_tmp_not_removed(e))
        } else {
            kind
        };
        out.push(FollowOutcome { tmp, kind });
    }
    out
}

/// How one entry's files stand against the names a half-done rename meant.
enum Field {
    /// Same name: nothing was renamed.
    Same,
    /// The file is at the new name, not the old.
    Moved,
    /// The file is still at the old name, not the new.
    Stayed,
    /// At both names (a copy).
    Both,
    /// At neither name.
    Neither,
    /// Can't be told (the drive answers with an error).
    Unsure(String),
}

fn stand(old: &Path, new: &Path) -> Field {
    if same_path(old, new) {
        return Field::Same;
    }
    match (old.try_exists(), new.try_exists()) {
        (Ok(false), Ok(true)) => Field::Moved,
        (Ok(true), Ok(false)) => Field::Stayed,
        (Ok(true), Ok(true)) => Field::Both,
        (Ok(false), Ok(false)) => Field::Neither,
        (Err(e), _) | (_, Err(e)) => Field::Unsure(e.to_string()),
    }
}

/// Whether the drive an entry's folder is on can't be told to be the one
/// its files were converted on: the folder is not there, no volume was
/// recorded for the entry (converted before volumes were, or on a drive
/// whose serial could not be read), or the serial at the letter is
/// another's or unreadable. `serial_of` reads a folder's volume serial.
fn drive_unsure(entry: &ConvertEntry, serial_of: &dyn Fn(&Path) -> Option<u32>) -> bool {
    let Some(folder) = entry.path.parent().filter(|f| f.is_dir()) else {
        return true;
    };
    entry.volume.is_none() || serial_of(folder) != entry.volume
}

/// What [`decide`] makes of a temporary record and its record.
enum Decision {
    /// Nothing to write: the outcome as it is.
    Settled(FollowKind),
    /// The record with the renamed entries' paths written onto it, to save,
    /// and the names that moved.
    Follow(BatchFile, Vec<(PathBuf, PathBuf)>),
}

/// The temporary record `tmp` against `record`, as [`recover_follow_tmps`]
/// describes.
fn judge(record: &Path, tmp: &Path) -> FollowKind {
    use crate::messages::protocol47 as m;
    let Some(then) = read(tmp) else {
        return FollowKind::Dropped(m::FOLLOW_WHY_UNREADABLE);
    };
    let Some(now) = read(record) else {
        return FollowKind::Dropped(m::FOLLOW_WHY_NO_RECORD);
    };
    match decide(&then, now, &crate::sys::volume::serial_of) {
        Decision::Settled(kind) => kind,
        Decision::Follow(now, moves) => match save(&now) {
            Ok(()) => FollowKind::Finished(moves),
            Err(e) => FollowKind::Waiting(m::follow_not_saved(e)),
        },
    }
}

/// Decides, entry by entry, what the half-done rename `then` did to the
/// record `now`, from where the files are. Reads files (their names, and
/// their content to know them for Studio's) but writes nothing.
fn decide(
    then: &BatchFile,
    mut now: BatchFile,
    serial_of: &dyn Fn(&Path) -> Option<u32>,
) -> Decision {
    use crate::messages::protocol47 as m;
    if now.batch.created_unix_secs != then.batch.created_unix_secs
        || now.batch.entries.len() != then.batch.entries.len()
    {
        return Decision::Settled(FollowKind::Dropped(m::FOLLOW_WHY_CHANGED));
    }
    let mut moves = Vec::new();
    let mut why = m::FOLLOW_WHY_NOT_MOVED;
    for (cur, planned) in now.batch.entries.iter_mut().zip(&then.batch.entries) {
        if same_path(&cur.path, &planned.path) && same_path(&cur.kept, &planned.kept) {
            continue;
        }
        let mut same_but_paths = cur.clone();
        same_but_paths.path.clone_from(&planned.path);
        same_but_paths.kept.clone_from(&planned.kept);
        if same_but_paths != *planned {
            why = m::FOLLOW_WHY_CHANGED;
            continue;
        }
        let (path, kept) = (
            stand(&cur.path, &planned.path),
            stand(&cur.kept, &planned.kept),
        );
        if let Field::Unsure(e) = &path {
            return Decision::Settled(FollowKind::Waiting(e.clone()));
        }
        if let Field::Unsure(e) = &kept {
            return Decision::Settled(FollowKind::Waiting(e.clone()));
        }
        if matches!(path, Field::Neither) || matches!(kept, Field::Neither) {
            // At neither name: another stick at the letter, or the right one
            // not back yet, unless the volume at the letter is the recorded
            // one, which really lost them.
            if drive_unsure(cur, serial_of) {
                return Decision::Settled(FollowKind::Waiting(m::FOLLOW_WHY_AWAY.to_string()));
            }
            why = m::FOLLOW_WHY_NOT_MOVED;
            continue;
        }
        if matches!(path, Field::Both) || matches!(kept, Field::Both) {
            why = m::FOLLOW_WHY_NOT_MOVED;
            continue;
        }
        let mut moved = cur.clone();
        let mut these = Vec::new();
        if matches!(path, Field::Moved) {
            moved.path.clone_from(&planned.path);
            these.push((cur.path.clone(), planned.path.clone()));
        }
        if matches!(kept, Field::Moved) {
            moved.kept.clone_from(&planned.kept);
            these.push((cur.kept.clone(), planned.kept.clone()));
        }
        if these.is_empty() {
            why = m::FOLLOW_WHY_NOT_MOVED;
            continue;
        }
        match holds_files(&moved) {
            Holds::Yes => {}
            Holds::No => {
                why = m::FOLLOW_WHY_CHANGED;
                continue;
            }
            Holds::Unreadable => {
                return Decision::Settled(FollowKind::Waiting(m::FOLLOW_WHY_IN_USE.to_string()));
            }
        }
        *cur = moved;
        moves.extend(these);
    }
    if moves.is_empty() {
        return Decision::Settled(FollowKind::Dropped(why));
    }
    Decision::Follow(now, moves)
}

#[cfg(test)]
#[path = "follow_tests.rs"]
mod tests;
