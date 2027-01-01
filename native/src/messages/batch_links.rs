//! The folder links a capture batch makes beside `hl.exe`
//! (`_dodstudio_capture_link_N`, `dod_pool_N`, `dodstudio_session`): a name
//! left as it is and the next one used (#2350), a drive that gets no link, a
//! link's folder that can't be made, a link name that isn't Studio's (#2273),
//! and a link that can't be removed at the batch's end; and the signal
//! folders the batch clears (`DOD_STUDIO_EXIT_TRIGGER`, `DOD_BATCH_DONE`).
//! `patch/builder/route_links.rs`, `patch/builder/workspace.rs`,
//! `capture_engine/workspace.rs`, `capture_engine/launch.rs`.

use std::fmt::Display;

/// A capture drive's link name beside the game is a real folder, a file or
/// another kind of link, so it is left as it is and the drive's link takes
/// the next name. The game makes such a folder itself when it records
/// through a link that is gone (a kept patched demo played by hand).
pub fn capture_link_name_not_a_link(path: impl Display) -> String {
    format!(
        "Left {path} beside the game as it is and used the next name for the capture link: it is not a folder link Studio made (a real folder, a file or another kind of link), and takes the game wrote there may be in it"
    )
}

/// A capture link of Studio's beside the game points at another folder
/// while a game is running, so it may be another Studio's batch's: it is
/// left as it is and the drive's link takes the next name.
pub fn capture_link_left_while_a_game_runs(path: impl Display) -> String {
    format!(
        "Left the folder link {path} beside the game as it is and used the next name for the capture link: a game is running, and another Studio's batch may be recording through it"
    )
}

/// A capture link's name beside the game could not be read, so the next
/// name is used.
pub fn capture_link_name_unreadable(path: impl Display, kind: impl Display) -> String {
    format!(
        "Could not read {path} beside the game, so used the next name for the capture link: {kind}"
    )
}

/// Every name a capture drive's link tries beside the game is taken, so the
/// batch stops before the game starts.
pub fn capture_link_names_taken(
    capture_dir: impl Display,
    first: impl Display,
    count: usize,
) -> String {
    format!(
        "Could not link the capture folder {capture_dir} beside the game: the {count} names starting with {first} are all taken by folders, files or links Studio leaves as they are (the activity log names each). Move the ones you don't need out of the game's folder (takes the game wrote there may be in them) and start the batch again"
    )
}

/// An earlier batch's capture link could not be unlinked before this batch
/// made it again, so the batch stops before the game starts.
pub fn earlier_capture_link_not_unlinked(path: impl Display, e: impl Display) -> String {
    format!("Could not remove the earlier batch's folder link {path} beside the game: {e}")
}

/// A real folder or file beside the game has the name older Studios gave
/// a capture link (`_route_N`), so it is left as it is.
pub fn old_route_folder_left(path: impl Display) -> String {
    format!(
        "Left {path} beside the game as it is: Studio no longer makes a link of that name, and it is not a folder link (takes the game wrote there may be in it)"
    )
}

/// A capture drive's session folder, which its link points at, could not be
/// made, so the batch stops before the game starts: a link to a folder that
/// isn't there loses every take of that drive with nothing in the log.
pub fn session_folder_not_made(path: impl Display, e: impl Display) -> String {
    format!("Could not make the capture folder {path} that this batch's takes go into: {e}")
}

/// A batch was refused while it was planned, so the empty session folders it
/// had made went again: `gone` of them, and `left` that couldn't be removed.
pub fn refused_session_folders(gone: usize, left: usize) -> String {
    let folders = |count: usize| match count {
        1 => "1 empty session folder".to_owned(),
        _ => format!("{count} empty session folders"),
    };
    let mut line = format!(
        "[capture] The batch was refused, so {} it had made {} removed again",
        folders(gone),
        if gone == 1 { "was" } else { "were" },
    );
    if left > 0 {
        line.push_str(&format!("; {} could not be removed", folders(left)));
    }
    line
}

/// One of a batch's folder links beside the game could not be read or
/// unlinked.
pub fn cleanup_link_failed(path: impl Display, e: impl Display) -> String {
    format!("[cleanup] Failed to remove the folder link {path} beside the game: {e}")
}

/// One of a batch's folder link names beside the game is not Studio's link
/// when the batch ends (a real folder, a file or another kind of link), so
/// the clean-up left it: the game writes into such a folder when the link
/// was missing, so takes may be in it.
pub fn cleanup_left_real_folder(path: impl Display) -> String {
    format!(
        "[cleanup] Left {path} in place: it is not a folder link Studio made (a real folder, a file or another kind of link), and takes the game wrote there may be in it"
    )
}

/// One of the fixed link names a batch needs beside the game
/// (`dodstudio_session`, `dod_pool_N`) is not a folder link Studio made, so
/// it is left as it is and the batch stops before the game starts (#2273).
pub fn batch_link_name_taken(path: impl Display) -> String {
    format!(
        "Could not link {path} beside the game: it is not a folder link Studio made (a real folder, a file or another kind of link), and takes the game wrote there may be in it, so Studio leaves it as it is. Move it out of the game's folder and start the batch again"
    )
}

/// A folder, file or link has the name of a signal folder Studio watches to
/// tell that a batch is done, and holds more than the game writes there, so
/// it is left as it is and the batch stops before the game starts: Studio
/// would read it as the batch already done (#2273).
pub fn signal_folder_in_the_way(path: impl Display) -> String {
    format!(
        "Could not start the batch: {path} has the name of the folder Studio watches to tell that a batch is done, and it holds more than the game writes there, so Studio leaves it as it is. Move it out of the way and start the batch again"
    )
}

/// A signal folder Studio watches to tell that a batch is done could not be
/// read or deleted before the batch (access denied, a file in it still
/// open), so the batch stops before the game starts: Studio would read it
/// as the batch already done (#2273).
pub fn signal_folder_not_cleared(path: impl Display, e: impl Display) -> String {
    format!(
        "Could not start the batch: could not clear {path}, the folder Studio watches to tell that a batch is done: {e}. Close whatever has a file in it open and start the batch again"
    )
}

/// A signal folder's name holds more than the game writes there when Studio
/// clears it, so it is left as it is (#2273).
pub fn signal_folder_left(path: impl Display) -> String {
    format!(
        "[cleanup] Left {path} in place: it has the name of a folder Studio uses to tell that a batch is done, but it holds more than the game writes there (or is a file or a link)"
    )
}
