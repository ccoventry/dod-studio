//! The folder links a capture batch makes beside `hl.exe` (`_route_N`,
//! `dod_pool_N`): when a real folder or file has a link's name (#2350), a
//! link's folder can't be made, or a link can't be removed at the batch's
//! end. `patch/builder/workspace.rs`.

use std::fmt::Display;

/// A capture drive's `_route_N` link can't be made: a real folder, a file or
/// a link of another kind (a directory symlink) has its name beside the
/// game, so the batch stops before the game starts.
/// The game makes such a folder itself when it records through a link that is
/// gone (a kept patched demo played by hand), and a batch that wrote into it
/// reported every take as failed.
pub fn route_folder_in_the_way(path: impl Display) -> String {
    format!(
        "{path} is not a folder link Studio made (it is a real folder, a file or another kind of link), and has the name of the link a capture drive's takes go through, so the game would record into it and the batch would find none of its takes. Move it out of the game's folder (takes the game wrote there may be in it) and start the batch again"
    )
}

/// An old `_route_N` folder link beside the game could not be read or
/// unlinked before the batch made it again.
pub fn route_link_not_cleared(path: impl Display, e: impl Display) -> String {
    format!("Could not read or remove the old folder link {path} beside the game: {e}")
}

/// A capture drive's session folder, which its `_route_N` link points at,
/// could not be made, so the batch stops before the game starts: a link to
/// a folder that isn't there loses every take of that drive with nothing in
/// the log.
pub fn session_folder_not_made(path: impl Display, e: impl Display) -> String {
    format!("Could not make the capture folder {path} that this batch's takes go into: {e}")
}

/// One of a batch's `dod_pool_N` or `_route_N` folder links beside the game
/// could not be read or unlinked when the batch ended.
pub fn cleanup_link_failed(path: impl Display, e: impl Display) -> String {
    format!("[cleanup] Failed to remove the folder link {path} beside the game: {e}")
}

/// A batch's `dod_pool_N` or `_route_N` name beside the game is not Studio's
/// folder link when the batch ends (a real folder, a file or another kind of
/// link), so the clean-up left it: the game writes into such a folder when
/// the link was missing, so takes may be in it.
pub fn cleanup_left_real_folder(path: impl Display) -> String {
    format!(
        "[cleanup] Left {path} in place: it is not a folder link Studio made (a real folder, a file or another kind of link), and takes the game wrote there may be in it"
    )
}
