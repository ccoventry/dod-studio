//! Text for converting protocol-47 demos to protocol 48 (#239): the
//! conversion's errors (`patch::protocol47`), the patcher's activity-log
//! lines (`patch::engine::StreamPatcher`), and `dod-studio-cli`'s lines for
//! `convert-47` and `patch-streak`.

use std::fmt::Display;

pub const NOT_A_DEMO: &str = "not a demo: the file has no HLDEMO header";

pub fn not_protocol_47(network_protocol: i32) -> String {
    if network_protocol == dem::protocol::NETWORK_PROTOCOL_48 {
        "already a protocol 48 demo: nothing to convert".to_string()
    } else {
        format!("a protocol {network_protocol} demo: only protocol 47 demos are converted")
    }
}

pub const NO_SERVER_INFO: &str = "no server info saying protocol 47 was found in the demo's \
     frames, so a copy would say 48 in its header and 47 where it loads the map: nothing was written";

pub fn output_is_input(path: impl Display) -> String {
    format!("{path} is the demo being converted: name another file for the copy")
}

pub fn cannot_read(path: impl Display, err: impl Display) -> String {
    format!("could not read {path}: {err}")
}

pub fn cannot_write(path: impl Display, err: impl Display) -> String {
    format!("could not write {path}: {err}")
}

/// Every part-file name beside the copy was taken.
pub const NO_FREE_PART_NAME: &str = "every temporary name beside the copy is taken by another file";

// ── patch/protocol48_copies.rs (#1549) ───────────────────────────────────

/// A protocol-48 copy was made for the game's `viewdemo`.
pub fn copy_made(name: impl Display, server_infos: usize, copy: impl Display, secs: f64) -> String {
    format!(
        "**Protocol-48 copy** — `{name}` is an older protocol-47 demo, which the game's viewdemo \
         can't play. The game plays a converted copy ({}), saved as `{copy}` in {secs:.2} s; \
         the original is unchanged.",
        map_loads(server_infos)
    )
}

/// An earlier play's protocol-48 copy plays again.
pub fn copy_in_use(name: impl Display, copy: impl Display) -> String {
    format!("`{name}` is an older protocol-47 demo: the game plays its converted copy `{copy}`.")
}

// ── sys/game_convert_requests.rs (#1549) ─────────────────────────────────

/// The game asked for a protocol-48 copy (its Load Demo window, Demos tab or
/// console `viewdemo`).
pub fn game_convert_request(demo: impl Display) -> String {
    format!(
        "**Game asked for a protocol-48 copy** of `{demo}` (an older demo its viewdemo can't play)."
    )
}

/// The game's request for a copy failed.
pub fn game_convert_failed(why: impl Display) -> String {
    format!("**No protocol-48 copy for the game**: {why}")
}

/// The game asked for a copy of a demo that is not protocol 47.
pub const GAME_CONVERT_NOT_PROTOCOL_47: &str =
    "it is not a protocol-47 demo, so there is nothing to convert";

/// The copy's drive is too full.
pub fn copy_no_room(folder: impl Display, free_bytes: u64, needed_bytes: u64) -> String {
    let mb = |b: u64| b as f64 / (1024.0 * 1024.0);
    format!(
        "the converted copy needs {:.0} MB in {folder}, and its drive has {:.0} MB free \
         with 1 GB to keep spare: free some space there",
        mb(needed_bytes),
        mb(free_bytes)
    )
}

/// How many map loads a conversion rewrote: one server info each, and a
/// restart loads the same map again.
pub fn map_loads(server_infos: usize) -> String {
    if server_infos == 1 {
        "1 map load".to_string()
    } else {
        format!("{server_infos} map loads")
    }
}

/// The frames stop fitting before the directory (a damaged or cut copy):
/// the conversion searched the bytes for server infos all the same.
pub fn walk_stopped(input: impl Display, at: usize) -> String {
    format!(
        "{input}: the frames stop fitting at byte {at} (a damaged or cut copy); \
         every server info was still found and converted, but the game may not \
         play past that point"
    )
}

// ── patch/engine.rs (StreamPatcher) ────────────────────────────────────────

/// A patched copy of a protocol-47 demo was written as protocol 48.
pub fn patched_copy_converted(input: impl Display, server_infos: usize) -> String {
    format!(
        "[convert-47] {input} is a protocol 47 demo: its patched copy says protocol 48 ({})",
        map_loads(server_infos)
    )
}

/// A patched copy of a protocol-47 demo with no server info found stays 47.
pub fn patched_copy_left_at_47(input: impl Display) -> String {
    format!(
        "[convert-47] {input} is a protocol 47 demo with no server info found: its patched copy \
         stays protocol 47, which the game plays with an outdated-protocol warning"
    )
}

// ── bin/cli.rs (dod-studio-cli patch-streak) ───────────────────────────────

/// patch-streak's copy of a protocol-47 demo was written as protocol 48.
pub fn cli_patch_converted(input: impl Display, server_infos: usize) -> String {
    format!(
        "{input} is a protocol 47 demo: the patched copy says protocol 48 ({})",
        map_loads(server_infos)
    )
}

/// patch-streak's copy of a protocol-47 demo stays 47: `reason` says why.
pub fn cli_patch_left_at_47(input: impl Display, reason: impl Display) -> String {
    format!("{input} is a protocol 47 demo, left at protocol 47 in the patched copy: {reason}")
}

// ── bin/cli.rs (dod-studio-cli convert-47) ─────────────────────────────────

pub fn cli_converted(
    input: impl Display,
    output: impl Display,
    server_infos: usize,
    took: impl Display,
) -> String {
    format!(
        "{input}: converted to protocol 48 ({}) in {took}: {output}",
        map_loads(server_infos)
    )
}

pub fn cli_not_converted(input: impl Display, err: impl Display) -> String {
    format!("{input}: not converted: {err}")
}

pub fn cli_summary(converted: usize, failed: usize) -> String {
    format!("{converted} converted, {failed} not converted")
}

/// `--output` names one file, so it takes one demo.
pub const CLI_OUTPUT_NEEDS_ONE_DEMO: &str = "--output names one file: give one demo with it, or leave it out to write each copy beside its demo";

// ── patch/protocol47_files (#1553): converting in place, and Undo ─────────

pub fn swap_cannot_read(err: impl Display) -> String {
    format!("could not read it: {err}")
}

pub const SWAP_READ_ONLY: &str =
    "it is marked read-only: clear that in its Properties to convert it";

pub const SWAP_IN_USE: &str =
    "another program has it open (the game playing it?): close that and try again";

pub fn swap_cannot_write(err: impl Display) -> String {
    format!("the converted copy could not be written beside it: {err}")
}

pub const SWAP_COPY_NOT_AS_WRITTEN: &str =
    "the converted copy read back differently from what was written, so nothing was renamed";

pub const SWAP_NO_FREE_NAME: &str = "every _p47 name to keep the original under is taken";

pub fn swap_cannot_keep(err: impl Display) -> String {
    format!("the original could not be renamed to keep it (nothing changed): {err}")
}

pub fn swap_cannot_place(err: impl Display, restored: bool, kept: impl Display) -> String {
    if restored {
        format!(
            "the converted demo could not take the original's name, so the original was put back (nothing changed): {err}"
        )
    } else {
        format!(
            "the converted demo could not take the original's name, and the original could not be put back: it is safe at {kept}. {err}"
        )
    }
}

pub const UNDO_KEPT_GONE: &str =
    "the original is no longer at its _p47 name, so there is nothing to put back";

pub const UNDO_KEPT_CHANGED: &str = "the file at the original's _p47 name is no longer the original of this demo, so it was left alone";

pub const UNDO_CONVERTED_CHANGED: &str = "the converted demo changed after Studio wrote it, so it was left alone; the original stays at its _p47 name";

pub const UNDO_TWIN_NAME_TAKEN: &str =
    "another file now has the name the converted demo came from, so it was left alone";

pub fn undo_io(err: impl Display) -> String {
    format!("could not move the files back (nothing changed): {err}")
}

/// Undo could not put the converted demo back after the original failed to
/// move: it is safe beside it under a temporary name.
pub fn undo_put_back_failed(aside: impl Display, path: impl Display, err: impl Display) -> String {
    format!(
        "**Protocol-47 undo**: the converted demo for `{path}` could not be put back and is at `{aside}`: {err}"
    )
}

/// The Undo record could not be saved, so the batch stopped: converting
/// more with no record would leave demos no Undo knows.
pub fn batch_stopped(record: impl Display, err: impl Display) -> String {
    format!(
        "the convert stopped: its Undo record `{record}` could not be saved ({err}), and a demo converted with no record could not be undone. Demos not reached are as they were."
    )
}

/// What was about to move could not be recorded, so nothing moved.
pub fn swap_not_recorded(err: impl Display) -> String {
    format!("the Undo record could not be saved, so nothing was renamed: {err}")
}

/// Undo of a demo whose files are away (`record::Away`, said first).
pub fn undo_away(why: impl Display) -> String {
    format!("{why}, so nothing was moved: Undo offers it again once they are back")
}

/// Undo was asked for a demo no record still offers.
pub const UNDO_NOT_ON_RECORD: &str = "no convert record offers this demo any more (undone, forgotten or changed since), so nothing was moved";

// Why an entry's files are away (`record::Away`), for its row, its Undo and
// a step cut short that waits.
pub const AWAY_FOLDER_MISSING: &str =
    "its folder is not there now (a drive unplugged or a network folder away)";
pub const AWAY_OTHER_VOLUME: &str =
    "another drive is at its letter now, and the files there are not the ones Studio converted";
pub const AWAY_NO_FILES: &str = "none of its files are there now (another drive at its letter, or deleted: Forget stops offering it)";

/// Another convert, Undo or recovery, or a Rename Demos batch (every rename
/// takes the lock, #1945), holds the record lock: another Studio's, or one
/// in this Studio.
pub const LOCK_HELD: &str = "another protocol-47 convert or Undo, a Rename Demos batch or a Consolidate is running (in this Studio or another one open on this PC): try again when it ends";

pub fn lock_failed(err: impl Display) -> String {
    format!("the protocol-47 convert lock could not be taken: {err}")
}

/// Undo moved the converted demo aside and could not bring either file
/// back: both are safe, and Studio finishes it next time.
pub fn undo_half_done(err: impl Display) -> String {
    format!(
        "the original could not be moved back, nor the converted demo returned to its name: both are safe, and Studio finishes this the next time it starts or Find runs: {err}"
    )
}

// ── protocol47_files/recover.rs: a step cut short, put right ─────────────

pub fn recovered_converted(path: impl Display) -> String {
    format!(
        "[protocol 47] a convert cut short was finished: `{path}` is converted, its original kept beside it"
    )
}

pub fn recovered_put_back(path: impl Display) -> String {
    format!(
        "[protocol 47] a convert or Undo cut short was put right: `{path}` is the original again"
    )
}

pub fn recovered_changed(path: impl Display) -> String {
    format!(
        "[protocol 47] a convert or Undo of `{path}` was cut short and its files changed since: left as they are"
    )
}

/// A step cut short that recovery could not finish now, and why.
pub fn recover_waiting(path: impl Display, why: impl Display) -> String {
    format!(
        "[protocol 47] a convert or Undo of `{path}` cut short waits: {why}; tried again next time"
    )
}

/// Why a step cut short waits: a file could not be read.
pub fn wait_unreadable(path: impl Display, err: impl Display) -> String {
    format!("`{path}` could not be read ({err})")
}

/// Why a step cut short waits: a file could not be moved.
pub fn wait_not_moved(from: impl Display, to: impl Display, err: impl Display) -> String {
    format!("`{from}` could not be moved to `{to}` ({err})")
}

/// Recovery was not run: another job holds the lock (a Rename Demos batch
/// takes it too, #1945).
pub const RECOVER_SKIPPED_LOCKED: &str = "[protocol 47] start-up check of earlier converts skipped: another protocol-47 convert or Undo, a Rename Demos batch or a Consolidate is running (in this Studio or another one open on this PC)";

/// A part file the sweep left because a record names it: recovery's.
pub fn part_file_left_for_recovery(path: impl Display) -> String {
    format!("[protocol 47] left a part file a record names for recovery: `{path}`")
}

// ── demo_rename.rs: a converted demo renamed with its kept original ─────

/// Rename Demos renamed a converted demo's kept original with it.
pub fn kept_renamed_with(kept: impl Display, to: impl Display) -> String {
    format!("[protocol 47] renamed the original kept beside it too: `{kept}` -> `{to}`")
}

/// Why a converted demo's rename was not done: its kept original could not
/// be renamed with it.
pub fn kept_not_renamed(err: impl Display) -> String {
    format!("its original kept beside it as _p47 could not be renamed with it ({err})")
}

/// Why a rename was not done: the convert record could not follow it, and
/// a pair the record lost could not be undone.
pub fn record_not_followed(err: impl Display) -> String {
    format!("its protocol-47 convert record could not follow the rename ({err})")
}

/// The record would move an entry onto a name another converted demo's
/// entry holds.
pub fn follow_taken(path: impl Display) -> String {
    format!("another converted demo's record already names `{path}`")
}

/// A rename that could not be finished was put back whole.
pub fn rename_put_back(why: impl Display) -> String {
    format!("{why}, so the rename was put back and nothing changed")
}

/// One file a put-back could not return to its name.
pub fn rename_stuck(at: impl Display, name: impl Display, err: impl Display) -> String {
    format!("`{at}` could not go back to `{name}` ({err})")
}

/// A rename that could not be finished, and putting it back failed too:
/// where each file is now.
pub fn rename_not_put_back(why: impl Display, stuck: &[String]) -> String {
    format!(
        "{why}, and putting the rename back failed: {}",
        stuck.join("; ")
    )
}

/// Recovery removed a temporary record file a Studio no longer running left.
pub fn stale_tmp_removed(path: impl Display) -> String {
    format!("[protocol 47] removed a temporary record file a closed Studio left: `{path}`")
}

/// Recovery finished one rename of a Rename Demos a closed Studio cut off:
/// the files had moved, the record now follows them.
pub fn rename_follow_finished(old: impl Display, new: impl Display) -> String {
    format!(
        "[protocol 47] finished a rename a closed Studio cut off: the record now names `{new}` (was `{old}`)"
    )
}

/// Recovery dropped a half-done rename's temporary record, and why.
pub fn rename_follow_dropped(tmp: impl Display, why: &str) -> String {
    format!("[protocol 47] removed a half-done rename's temporary record `{tmp}`: {why}")
}

/// Recovery leaves a half-done rename's temporary record for the next
/// time, and why.
pub fn rename_follow_waits(tmp: impl Display, why: impl Display) -> String {
    format!("[protocol 47] a half-done rename's temporary record `{tmp}` waits: {why}")
}

pub const FOLLOW_WHY_UNREADABLE: &str = "it could not be read";
pub const FOLLOW_WHY_NO_RECORD: &str = "the record it belonged to is gone";
pub const FOLLOW_WHY_CHANGED: &str = "the record or the files changed since it was written";
pub const FOLLOW_WHY_NOT_MOVED: &str =
    "the files are not at the new names (the rename never moved them)";
pub const FOLLOW_WHY_AWAY: &str = "the drive the demos are on is away";
pub const FOLLOW_WHY_IN_USE: &str = "a file at the new name can't be read now";

/// A half-done rename's temporary record was judged but could not be removed.
pub fn follow_tmp_not_removed(err: impl Display) -> String {
    format!("its temporary record could not be removed ({err})")
}

/// The record could not be saved with the finished rename.
pub fn follow_not_saved(err: impl Display) -> String {
    format!("the record could not be saved ({err})")
}

/// The record can't follow a rename now: another stick's entry can't be
/// told from this one while its files can't be read.
pub fn follow_unreadable(path: impl Display) -> String {
    format!("`{path}` can't be read now, so the convert record can't tell whose it is")
}

/// Entries whose files were found on a new volume (a library copied to a new
/// drive at the same letter) took its serial.
pub fn volumes_adopted(count: usize) -> String {
    format!(
        "[protocol 47] {count} converted demo{} found on a new drive at the same letter, with the same files: the record now names that drive",
        if count == 1 { "" } else { "s" }
    )
}

/// A new convert of a demo made older entries for it history.
pub fn superseded(path: impl Display, count: usize) -> String {
    format!(
        "[protocol 47] `{path}` was converted again: {count} older record entr{} for it no longer offered",
        if count == 1 { "y" } else { "ies" }
    )
}

/// The record could not be updated (`what` failed).
pub fn record_step_failed(what: &str, err: impl Display) -> String {
    format!("[protocol 47] the convert record could not be updated ({what}): {err}")
}

pub fn part_file_removed(path: impl Display) -> String {
    format!("[protocol 47] removed a part file a cut-short convert left: `{path}`")
}

pub fn record_not_updated(record: impl Display, err: impl Display) -> String {
    format!("**Protocol-47 undo**: the record `{record}` could not be updated: {err}")
}

pub fn swap_skipped(path: impl Display, reason: &str) -> String {
    format!("[protocol 47] not converted: {path}: {reason}")
}

pub fn undo_skipped(path: impl Display, reason: &str) -> String {
    format!("[protocol 47] not put back: {path}: {reason}")
}

pub fn audit_keys_not_saved(file: impl Display, err: impl Display) -> String {
    format!(
        "[protocol 47] the Duplicates audit's keys `{file}` could not be updated ({err}): its next scan reads the converted demos again"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cli_line_names_both_files_and_counts_map_loads() {
        assert_eq!(
            cli_converted("a.dem", "a_p48.dem", 1, "0.2s"),
            "a.dem: converted to protocol 48 (1 map load) in 0.2s: a_p48.dem"
        );
        assert!(cli_converted("a.dem", "b.dem", 2, "1s").contains("(2 map loads)"));
    }

    #[test]
    fn a_stopped_walk_says_where() {
        assert!(walk_stopped("a.dem", 1234).contains("byte 1234"));
    }

    #[test]
    fn a_48_demo_is_said_to_need_nothing() {
        assert!(not_protocol_47(48).contains("already"));
        assert!(not_protocol_47(46).contains("protocol 46"));
    }
}
