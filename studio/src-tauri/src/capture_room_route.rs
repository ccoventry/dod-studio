//! Render While Capturing's live drive pick (#1489): a clip that has no room
//! on its drive when the clip before it starts, or while a hold waits for it,
//! moves to the capture drive with the most room instead, before it starts.
//!
//! Each clip of such a batch is written through a folder link of its own
//! beside the game (`native::patch::take_link_name`), so moving it is
//! pointing that link at another drive's session folder: the game and the
//! hook never see a path. The plan (#1480) still picks each clip's drive
//! while it fits there (`capture_drive::pick_drive`). A moved clip's new
//! folder goes everywhere the batch looks for its take: the room checks and
//! the take handed to the Render tab (`CaptureRoom::blocks`), and the
//! manifest and its file, which take verification, the take record and a
//! catch-up after a restart read.

use super::room_check::RoomDrive;
use super::watch::Check;
use super::{AppDrive, CaptureRoom, RoomBlock, State, clip_estimate};
use crate::capture_manager::CaptureManifest;
use lock_recover::{lock_or_recover, write_or_recover};
use native::hlcr::capture_drive::{DriveRoom, pick_drive};
use native::hlcr::capture_room::RoomDecision;
use native::hlcr::take_cleanup::{format_gb, volume_of};
use native::log_markdown;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// A capture drive a clip can move to.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CaptureDrive {
    /// The batch's session folder there, where its take folders go and its
    /// clips' links point.
    pub root: PathBuf,
    /// Its volume (`volume_of`), as the room checks compare drives.
    pub volume: String,
    /// The capture folder's index in Settings, for the manifest's block.
    pub drive_index: usize,
}

/// The batch's capture folders as the drives a clip can move to: one per
/// volume, the first folder on it (folders on one volume share its room, as
/// the plan counts them, #774), at the batch's session folder.
pub(crate) fn capture_drives(dirs: &[PathBuf], session_id: &str) -> Vec<CaptureDrive> {
    let mut drives: Vec<CaptureDrive> = Vec::new();
    for (drive_index, dir) in dirs.iter().enumerate() {
        let Ok(dir) = std::path::absolute(dir) else {
            continue;
        };
        let volume = volume_of(&dir);
        if drives.iter().any(|d| d.volume == volume) {
            continue;
        }
        let root = if session_id.is_empty() {
            dir
        } else {
            dir.join(session_id)
        };
        drives.push(CaptureDrive {
            root,
            volume,
            drive_index,
        });
    }
    drives
}

/// Whether the check at the clip before's start moves block `next` to
/// another drive: only when it can never fit its own. A clip short only
/// until renders catch up stays, since they often free the room before
/// the clip before ends, and a move then takes room a later clip was
/// planned on (the sweep in `live_route_sweep_tests.rs`); the hold's
/// watcher moves it if the batch does hold ([`moves_while_watching`]).
pub(super) fn moves_at_check(decision: &RoomDecision) -> bool {
    matches!(decision, RoomDecision::CannotFit { .. })
}

/// Whether a look of the watcher moves the clip it watches: once the game
/// holds before it and the drive is still short of what the hold waits
/// for. Not while the clip before records: renders may still free the
/// room.
pub(super) fn moves_while_watching(held: bool, check: &Check) -> bool {
    held && !check.resume()
}

/// Each of `drives`' room for a clip of `clip_bytes`, with `writing_to`
/// still to come on a volume from the clip recording now: the figures
/// `capture_room::RoomInputs::needed_bytes` checks the clip's own drive by.
/// `None` where the free space can't be read.
pub(super) fn rooms(
    drives: &[CaptureDrive],
    clip_bytes: u64,
    writing_to: impl Fn(&str) -> u64,
    read: &impl RoomDrive,
) -> Vec<Option<DriveRoom>> {
    drives
        .iter()
        .map(|drive| {
            let free_bytes = read.free_bytes(&drive.root)?;
            Some(DriveRoom {
                free_bytes,
                needed_bytes: clip_bytes
                    .saturating_add(writing_to(&drive.volume))
                    .saturating_add(read.headroom_bytes(&drive.root)),
            })
        })
        .collect()
}

impl State {
    /// Block `next` may still move to another drive: its clip can't have
    /// started. Either the clip before it hasn't stopped (and the game
    /// passes the seek and pre-roll before the next clip starts), or the
    /// game says it holds at the boundary before it. Never once it started,
    /// the batch ended, was cancelled, or its end is being handled.
    pub(super) fn may_move(&self, next: usize, cancel: &AtomicBool) -> bool {
        if self.finished
            || self.routes_closed
            || cancel.load(Ordering::Relaxed)
            || self.next_start > next
        {
            return false;
        }
        let before_still_recording = self.next_stop < next;
        let held_before_it = self.held && self.watching == Some(next);
        before_still_recording || held_before_it
    }
}

/// Points block `index`'s folder in `slot`'s manifest at `folder` on capture
/// folder `drive_index`, when the slot still holds the batch `session_id`;
/// the updated manifest, to write to its file.
pub(super) fn follow_move(
    slot: &Mutex<Option<CaptureManifest>>,
    session_id: &str,
    index: usize,
    folder: &Path,
    drive_index: usize,
) -> Option<CaptureManifest> {
    let mut guard = lock_or_recover(slot);
    let manifest = guard.as_mut().filter(|m| m.session_id == session_id)?;
    let block = manifest.blocks.get_mut(index)?;
    block.take_folder = folder.to_path_buf();
    block.drive_index = drive_index;
    Some(manifest.clone())
}

/// `blocks` with block `index` on `drive`, in the folder of the same name.
pub(super) fn moved_blocks(
    blocks: &[RoomBlock],
    index: usize,
    drive: &CaptureDrive,
) -> Option<Vec<RoomBlock>> {
    let name = blocks.get(index)?.folder.file_name()?.to_owned();
    let mut moved = blocks.to_vec();
    moved[index].folder = drive.root.join(name);
    moved[index].volume = drive.volume.clone();
    Some(moved)
}

impl CaptureRoom {
    /// What block `recording`'s clip writes, and to which volume: the check
    /// at its start counts it whole.
    pub(super) fn recording_writes(&self, recording: usize) -> Option<(String, u64)> {
        let blocks = self.blocks();
        let block = blocks.get(recording)?;
        let estimate = clip_estimate(&self.lock().sizes, block);
        Some((block.volume.clone(), estimate))
    }

    /// The end of the batch is being handled: no clip moves after this, and
    /// a move already under way has finished, manifest file and all.
    pub(crate) fn close_routes(&self) {
        self.lock().routes_closed = true;
    }

    /// Block `next` doesn't fit its drive: moves it to the capture drive with
    /// the most room for it now ([`pick_drive`]), if one has room and the
    /// clip hasn't started. `recording`: the volume the clip recording now
    /// writes to and what it still writes there. Returns the check on the
    /// drive it moved to; `None` when it stays.
    ///
    /// `holding`: a hold waits for it. The hold then goes on as soon as the
    /// clip fits where it moved: the extra clip's room a hold otherwise
    /// waits for is so it doesn't hold again right after on the same drive,
    /// and the next boundary picks a drive again anyway.
    pub(super) fn move_if_short(
        &self,
        next: usize,
        recording: Option<(String, u64)>,
        holding: bool,
    ) -> Option<Check> {
        let blocks = self.blocks();
        let block = blocks.get(next)?;
        block.link.as_ref()?;
        let clip = clip_estimate(&self.lock().sizes, block);
        let writing_to = |volume: &str| {
            recording
                .as_ref()
                .filter(|(on, _)| on == volume)
                .map_or(0, |&(_, bytes)| bytes)
        };
        let rooms = rooms(&self.drives, clip, writing_to, &AppDrive(&self.app));
        let current = self
            .drives
            .iter()
            .position(|d| d.volume == block.volume)
            .unwrap_or(usize::MAX);
        let to = pick_drive(current, &rooms)?;
        let room = rooms[to]?;
        if to == current || !self.move_block(next, &self.drives[to], room, block) {
            return None;
        }
        let mut check = self.measure(next, writing_to(&self.drives[to].volume))?;
        if holding {
            check.resume_bytes = check.resume_bytes.min(check.needed_bytes);
        }
        Some(check)
    }

    /// Points block `next`'s link at `drive` and has everything that looks
    /// for its take follow, under the state lock so the clip can't start in
    /// between ([`State::may_move`]) and the batch's end can't write the
    /// manifest file before this does (`close_routes`). False, and nothing
    /// changed, when it may not move or the link can't be pointed there.
    fn move_block(
        &self,
        next: usize,
        drive: &CaptureDrive,
        room: DriveRoom,
        from: &RoomBlock,
    ) -> bool {
        let _state = {
            let state = self.lock();
            if !state.may_move(next, &self.cancel) {
                return false;
            }
            state
        };
        let (Some(link), Some(moved)) = (
            from.link.as_ref(),
            moved_blocks(&self.blocks(), next, drive),
        ) else {
            return false;
        };
        let folder = moved[next].folder.clone();
        // `mirv_agr start` makes no folder (#403): the batch made each AGR
        // take's ahead, on its planned drive.
        let agr = self.capture_mode == native::patch::CaptureMode::Agr.to_str_id();
        let pointed = std::fs::create_dir_all(&drive.root)
            .and_then(|()| {
                if agr {
                    std::fs::create_dir_all(&folder)
                } else {
                    Ok(())
                }
            })
            .and_then(|()| native::sys::junction::repoint(link, &drive.root));
        let (from_label, to_label) = (
            super::lines::drive_label(&from.folder),
            super::lines::drive_label(&folder),
        );
        if let Err(e) = pointed {
            if agr {
                // Made for it a moment ago, empty: the take stays planned.
                let _ = std::fs::remove_dir(&folder);
            }
            log_markdown(&crate::messages::capture::room_clip_move_failed(
                next + 1,
                &from_label,
                &to_label,
                e,
            ));
            return false;
        }
        if agr {
            // The empty folder it had on the drive it left; never a take.
            let _ = std::fs::remove_dir(&from.folder);
        }
        *write_or_recover(&self.blocks) = Arc::new(moved);
        if let Some(manifest) = follow_move(
            &self.manifest,
            &self.session_id,
            next,
            &folder,
            drive.drive_index,
        ) {
            crate::manifest_file::write(&manifest, "planned", None);
        }
        log_markdown(&crate::messages::capture::room_clip_moved(
            next + 1,
            &from_label,
            &to_label,
            format_gb(room.needed_bytes),
            format_gb(room.free_bytes),
        ));
        true
    }
}

#[cfg(test)]
#[path = "capture_room_route_tests.rs"]
mod tests;
