//! What the Demo Auditor's Consolidate (`demo_consolidate.rs`, #872) and the
//! byte for byte check it shares with the Duplicates delete
//! (`demo_compare.rs`, #871) say.

use std::fmt::Display;
use std::path::Path;

/// A path as Explorer shows it: the audit's canonical paths carry a `\\?\`
/// (or `\\?\UNC\`) prefix, which the Duplicates table hides too.
pub use hl_demo_auditor::shown_path as shown;

pub const NO_DESTINATION: &str = "choose the folder to move the demos into first";
pub const SOURCE_GONE: &str = "the demo is no longer there";
pub const TARGET_EXISTS: &str = "a file with that name is already there";

pub fn destination_bad(dest: &Path) -> String {
    format!(
        "{} can't hold the demos: it isn't a folder, or a folder can't be made there",
        dest.display()
    )
}

pub fn not_enough_space(needed: u64, free: u64, dest: &Path) -> String {
    let gb = |b: u64| b as f64 / (1024.0 * 1024.0 * 1024.0);
    format!(
        "not enough free space on the drive of {}: the demos copied from other drives need {:.1} GB and {:.1} GB is free",
        dest.display(),
        gb(needed),
        gb(free)
    )
}

pub fn copy_mismatch(to: &Path) -> String {
    format!(
        "the copy at {} doesn't match the original's size, so the original was kept",
        to.display()
    )
}

/// A failure names the demo, since the toast shows only the first one.
pub fn not_moved(from: &Path, err: &str) -> String {
    format!("Not moved: {}: {}", shown(from), err)
}

pub fn not_recycled(path: &Path, err: &str) -> String {
    format!("Not recycled: {}: {}", shown(path), err)
}

pub fn not_put_back(at: &Path, err: &str) -> String {
    format!("Not put back: {}: {}", shown(at), err)
}

/// A copy is not recycled because it was converted from protocol 47 in place
/// and its original is beside it: the convert's Undo needs both.
pub fn copy_is_a_converted_demo(copy: &Path) -> String {
    format!(
        "Not recycled: {} was converted from protocol 47, and its original is kept beside it",
        shown(copy)
    )
}

/// A converted demo's record could not be pointed at its new place, so it
/// did not move.
pub fn record_not_followed(err: impl Display) -> String {
    format!("its protocol-47 convert record could not follow it ({err})")
}

/// One file a move that failed could not take back.
pub fn stuck(at: &Path, err: &str) -> String {
    format!("{} could not go back ({err})", shown(at))
}

pub fn not_put_back_after(why: &str, stuck: &[String]) -> String {
    format!("{why}, and putting it back failed: {}", stuck.join("; "))
}

/// The Undo log can't be started, so no demo moves.
pub fn no_undo_log(err: impl Display) -> String {
    format!("no demo was moved: the log that Undo needs could not be written ({err})")
}

/// The Undo log can't take one demo's move, so that demo stays.
pub fn move_not_logged(err: impl Display) -> String {
    format!("its move could not be written to the log that Undo needs ({err})")
}

/// The Undo's own progress can't be written, so nothing is put back.
pub fn undo_not_logged(err: impl Display) -> String {
    format!("nothing was put back: the log could not be written ({err})")
}

/// Activity log: a log file that could not be written or removed.
pub fn log_not_saved(log: impl Display, err: impl Display) -> String {
    format!("[consolidate] the undo log `{log}` could not be updated ({err})")
}

/// Activity log: the convert records could not take the drive their demos
/// are on now.
pub fn volumes_not_adopted(err: impl Display) -> String {
    format!(
        "[consolidate] the protocol-47 convert records could not take the demos' new drive ({err}); the next start tries again"
    )
}

/// A copy kept because it isn't byte for byte the copy its group keeps:
/// the audit's key reads only the first 64 KiB.
pub fn copy_differs_from_kept(copy: &Path, keep: &Path, offset: u64) -> String {
    format!(
        "Not deleted: {} is not an exact copy of {} (they differ from byte {}), so it may be a different demo",
        shown(copy),
        shown(keep),
        offset
    )
}

pub fn kept_copy_missing(copy: &Path, keep: &Path) -> String {
    format!(
        "Not deleted: {} could not be checked against the copy being kept, {}, which is no longer there",
        shown(copy),
        shown(keep)
    )
}

pub fn copy_is_the_kept_copy(copy: &Path) -> String {
    format!("Not deleted: {} is the copy being kept", shown(copy))
}

pub fn copy_compare_failed(copy: &Path, keep: &Path, err: impl Display) -> String {
    format!(
        "Not deleted: {} could not be compared with {}: {}",
        shown(copy),
        shown(keep),
        err
    )
}
