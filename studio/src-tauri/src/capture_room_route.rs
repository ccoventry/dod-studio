//! Render While Capturing's drive change (#1489): a clip that can't record to
//! the capture drive the plan gave it records to the one with the most room
//! instead, before it starts. "Can't" is one of three things: it can never
//! fit there (the check when the clip before starts says `CannotFit`), the
//! batch holds for its room there, or that drive can't be read. A clip short
//! only until renders catch up stays at the check: they often free the room
//! before the clip before ends, and sending it elsewhere then takes room a
//! later clip was planned on (`live_route_sweep_tests.rs`).
//!
//! Each clip of such a batch is written through a folder link of its own
//! beside the game (`native::patch::take_link_name`), so changing its drive
//! is pointing that link at another drive's session folder: the game and the
//! hook never see a path. A clip's new folder goes everywhere the batch looks
//! for its take: the room checks and the take handed to the Render tab
//! (`CaptureRoom::blocks`), and the manifest and its file, which take
//! verification, the take record and a catch-up after a restart read.
//!
//! The drive is read, and the new session folder made, with no lock held
//! (#1614): a drive that is asleep can take seconds, and the record markers
//! wait on the state lock. Only the re-check that the clip hasn't started and
//! the rewrite of the link itself run under it.

use super::room_check::{RoomDrive, measure_room};
use super::watch::Check;
use super::{RoomBlock, State, clip_estimate};
use crate::capture_manager::CaptureManifest;
use lock_recover::{lock_or_recover, read_or_recover, write_or_recover};
use native::hlcr::capture_drive::{DriveRoom, pick_drive};
use native::hlcr::capture_room::RoomDecision;
use native::hlcr::take_cleanup::{format_gb, volume_of};
use native::sys::junction::LinkTarget;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};

/// A capture drive a clip can record to instead of its own.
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

/// The batch's capture folders as the drives a clip can record to: one per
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

/// Where in the batch a clip's room is looked at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum When {
    /// The check when the clip before starts (`room_start::run_checks`).
    AtCheck,
    /// A look of the hold's watcher; `held`: the game holds before the clip.
    Watching { held: bool },
}

impl When {
    /// Whether `own`, the clip's own drive's check (`None`: that drive
    /// can't be read), sends the clip to another drive. At the check only
    /// when it can never fit there; while watching only once the game holds
    /// for it, never while the clip before records (renders may still free
    /// the room).
    pub(super) fn wants_another_drive(self, own: Option<&Check>) -> bool {
        match self {
            When::AtCheck => {
                own.is_none_or(|c| matches!(c.decision, RoomDecision::CannotFit { .. }))
            }
            When::Watching { held } => held && own.is_none_or(|c| !c.resume()),
        }
    }
}

/// What looking for another drive came to.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Elsewhere {
    /// The clip records there now: the check on that drive (`None` when it
    /// can't be read a moment later).
    Moved(Option<Check>),
    /// No drive has room now, but one will once renders free it there.
    Later,
    /// It stays: no drive has room now or later, or it may not move.
    Stays,
}

/// The check a boundary acts on: the clip's own drive's, or, when `when`
/// sends it elsewhere ([`When::wants_another_drive`]), what `elsewhere`
/// found. A clip that moved while held goes on once it fits where it went:
/// the extra clip's room a hold otherwise waits for is so it doesn't hold
/// again right after on the same drive, and the next boundary checks again
/// anyway. A clip that can never fit its own drive while another will have
/// room holds for it rather than stopping the batch.
pub(super) fn boundary_check(
    own: Option<Check>,
    when: When,
    elsewhere: impl FnOnce(bool) -> Elsewhere,
) -> Option<Check> {
    if !when.wants_another_drive(own.as_ref()) {
        return own;
    }
    match elsewhere(own.is_some()) {
        Elsewhere::Moved(Some(mut check)) => {
            if let When::Watching { .. } = when {
                check.resume_bytes = check.resume_bytes.min(check.needed_bytes);
            }
            Some(check)
        }
        Elsewhere::Moved(None) => None,
        Elsewhere::Later => own.map(hold_for_another_drive),
        Elsewhere::Stays => own,
    }
}

/// `own` can never fit its drive, but another drive will have room: the
/// batch holds (and the watcher sends the clip there) rather than stopping.
fn hold_for_another_drive(mut own: Check) -> Check {
    if let RoomDecision::CannotFit { short_bytes } = own.decision {
        own.decision = RoomDecision::Hold {
            short_bytes,
            reclaimable_bytes: short_bytes,
        };
    }
    own
}

/// Why a clip records to another drive, for its log line.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Reason {
    NeverFits,
    Held,
    Unreadable,
}

/// One drive's room for the clip, as its own room check would measure it
/// there: `room` with what exports running there claim added to its needs,
/// and whether the clip fits there once renders free it (`decide` holds
/// rather than `CannotFit`).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Candidate {
    room: DriveRoom,
    fits_later: bool,
}

/// What changing a clip's drive does outside the batch's own state.
pub(super) trait RouteEffects {
    /// Makes `root`, the batch's session folder on the drive the clip goes
    /// to (and `take`, an AGR take's folder there, which `mirv_agr start`
    /// doesn't make, #403), and resolves the link's new target. Reads that
    /// drive, so it can wait on one that is asleep: never called with a
    /// lock held.
    fn prepare(&self, root: &Path, take: Option<&Path>) -> std::io::Result<LinkTarget>;
    /// Points the clip's link at `target`: the link alone changes.
    fn repoint(&self, link: &Path, target: &LinkTarget) -> std::io::Result<()>;
    /// Removes `folder` if it is empty (an AGR take's, made ahead).
    fn remove_empty(&self, folder: &Path);
    /// Writes the batch's manifest file, outcome still "planned".
    fn write_manifest(&self, manifest: &CaptureManifest);
    /// Adds a line to the activity log.
    fn log(&self, line: &str);
}

/// The disk, the manifest file and the activity log.
pub(super) struct AppEffects;

impl RouteEffects for AppEffects {
    fn prepare(&self, root: &Path, take: Option<&Path>) -> std::io::Result<LinkTarget> {
        std::fs::create_dir_all(root)?;
        if let Some(take) = take {
            std::fs::create_dir_all(take)?;
        }
        native::sys::junction::link_target(root)
    }

    fn repoint(&self, link: &Path, target: &LinkTarget) -> std::io::Result<()> {
        native::sys::junction::repoint(link, target)
    }

    fn remove_empty(&self, folder: &Path) {
        let _ = std::fs::remove_dir(folder);
    }

    fn write_manifest(&self, manifest: &CaptureManifest) {
        crate::manifest_file::write(manifest, "planned", None);
    }

    fn log(&self, line: &str) {
        native::log_markdown(line);
    }
}

/// Changes a running batch's clips' drives: what `CaptureRoom` holds, lent
/// out with the drive reader `D` and the effects `E`, so it is tested
/// without the app.
pub(super) struct Router<'a, D, E> {
    pub state: &'a Mutex<State>,
    pub blocks: &'a RwLock<Arc<Vec<RoomBlock>>>,
    pub manifest: &'a Mutex<Option<CaptureManifest>>,
    /// Held from a move's check under the state lock until its manifest
    /// file is written, and by [`Router::close_routes`]: the batch's end
    /// never writes its outcome before a move under way has written its own.
    pub moving: &'a Mutex<()>,
    pub session_id: &'a str,
    pub drives: &'a [CaptureDrive],
    pub cancel: &'a AtomicBool,
    /// An AGR batch: each take's folder is made ahead (#403).
    pub agr: bool,
    pub drive: D,
    pub effects: E,
}

impl State {
    /// Block `next` may still record to another drive: its clip can't have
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

    /// Notes `note` for block `next`: true the first time, so its line is
    /// logged once per clip, not on every look of a hold.
    fn first_note(&mut self, next: usize, note: RouteNote) -> bool {
        self.route_notes.insert((next, note))
    }
}

/// A route line a clip gets once ([`State::first_note`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum RouteNote {
    /// No capture drive has room for it now or later.
    NoDrive,
    /// It holds for another drive's room.
    Later,
    /// Pointing it at capture drive `n` (an index into the drives) failed:
    /// never tried again for this clip.
    Failed(usize),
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

/// Why pointing a clip at a drive didn't happen.
#[derive(Debug)]
enum NotMoved {
    /// It may not move any more (it started, the batch ended).
    Refused,
    /// The drive's folder or the link failed: another drive may do.
    Failed(std::io::Error),
}

impl<D: RoomDrive, E: RouteEffects> Router<'_, D, E> {
    fn snapshot(&self) -> Arc<Vec<RoomBlock>> {
        Arc::clone(&read_or_recover(self.blocks))
    }

    /// The end of the batch is being handled: no clip changes drive after
    /// this, and a change already under way has finished, manifest file and
    /// all.
    pub(super) fn close_routes(&self) {
        let _moving = lock_or_recover(self.moving);
        lock_or_recover(self.state).routes_closed = true;
    }

    /// Block `next` can't record to its own drive: sends it to the capture
    /// drive with the most room for it now ([`pick_drive`]), trying the
    /// next when one fails. `recording`: the volume the clip recording now
    /// writes to and what it still writes there. `own_readable`: its own
    /// drive's room could be read, for which reason the log line gives.
    pub(super) fn elsewhere(
        &self,
        next: usize,
        recording: Option<(String, u64)>,
        when: When,
        own_readable: bool,
    ) -> Elsewhere {
        let blocks = self.snapshot();
        let Some(block) = blocks.get(next) else {
            return Elsewhere::Stays;
        };
        if block.link.is_none() || !lock_or_recover(self.state).may_move(next, self.cancel) {
            return Elsewhere::Stays;
        }
        let writing_to = |volume: &str| {
            recording
                .as_ref()
                .filter(|(on, _)| on == volume)
                .map_or(0, |&(_, bytes)| bytes)
        };
        let current = self.drives.iter().position(|d| d.volume == block.volume);
        let mut candidates = self.candidates(&blocks, next, current, &writing_to);
        let reason = match when {
            _ if !own_readable => Reason::Unreadable,
            When::AtCheck => Reason::NeverFits,
            When::Watching { .. } => Reason::Held,
        };
        loop {
            let rooms: Vec<Option<DriveRoom>> =
                candidates.iter().map(|c| c.map(|c| c.room)).collect();
            let Some(to) = pick_drive(None, &rooms) else {
                return self.nowhere(next, block, &candidates);
            };
            let Some(room) = rooms[to] else {
                return Elsewhere::Stays;
            };
            match self.move_to(next, to, room, reason) {
                Ok(()) => {
                    let moved = self.snapshot();
                    let writing = writing_to(&self.drives[to].volume);
                    return Elsewhere::Moved(measure_room(
                        self.state,
                        &moved,
                        next,
                        writing,
                        &self.drive,
                    ));
                }
                Err(NotMoved::Refused) => return Elsewhere::Stays,
                Err(NotMoved::Failed(e)) => {
                    if lock_or_recover(self.state).first_note(next, RouteNote::Failed(to)) {
                        self.effects
                            .log(&crate::messages::capture::room_clip_move_failed(
                                next + 1,
                                &super::lines::drive_label(&block.folder),
                                &super::lines::drive_label(&self.drives[to].root),
                                e,
                            ));
                    }
                    candidates[to] = None;
                }
            }
        }
    }

    /// Each capture drive's room for block `next`, measured as its own
    /// check would there (`measure_room` on the blocks as they would be),
    /// with the state unlocked; `None` for its own drive (`current`), one
    /// that can't be read, and one that failed for it before.
    fn candidates(
        &self,
        blocks: &[RoomBlock],
        next: usize,
        current: Option<usize>,
        writing_to: &impl Fn(&str) -> u64,
    ) -> Vec<Option<Candidate>> {
        let failed: Vec<bool> = {
            let state = lock_or_recover(self.state);
            (0..self.drives.len())
                .map(|i| state.route_notes.contains(&(next, RouteNote::Failed(i))))
                .collect()
        };
        self.drives
            .iter()
            .enumerate()
            .map(|(i, drive)| {
                if Some(i) == current || failed[i] {
                    return None;
                }
                let there = moved_blocks(blocks, next, drive)?;
                let check = measure_room(
                    self.state,
                    &there,
                    next,
                    writing_to(&drive.volume),
                    &self.drive,
                )?;
                Some(Candidate {
                    room: DriveRoom {
                        free_bytes: check.free_bytes,
                        needed_bytes: check
                            .needed_bytes
                            .saturating_add(self.drive.exports_reserved_on(&drive.volume)),
                    },
                    fits_later: !matches!(check.decision, RoomDecision::CannotFit { .. }),
                })
            })
            .collect()
    }

    /// No drive has room for block `next` now: [`Elsewhere::Later`] when
    /// one will once renders free it, with a line once per clip saying
    /// which; else a line once per clip saying none has, with the roomiest.
    fn nowhere(
        &self,
        next: usize,
        block: &RoomBlock,
        candidates: &[Option<Candidate>],
    ) -> Elsewhere {
        let from = super::lines::drive_label(&block.folder);
        let later = candidates
            .iter()
            .position(|c| c.is_some_and(|c| c.fits_later));
        if let Some(i) = later {
            if lock_or_recover(self.state).first_note(next, RouteNote::Later) {
                self.effects
                    .log(&crate::messages::capture::room_clip_waits_for_drive(
                        next + 1,
                        &from,
                        &super::lines::drive_label(&self.drives[i].root),
                    ));
            }
            return Elsewhere::Later;
        }
        if lock_or_recover(self.state).first_note(next, RouteNote::NoDrive) {
            let roomiest = candidates
                .iter()
                .enumerate()
                .filter_map(|(i, c)| c.map(|c| (i, c.room)))
                .max_by_key(|&(_, room)| room.free_bytes)
                .map(|(i, room)| {
                    (
                        super::lines::drive_label(&self.drives[i].root),
                        format_gb(room.free_bytes),
                        format_gb(room.needed_bytes),
                    )
                });
            self.effects
                .log(&crate::messages::capture::room_clip_no_drive(
                    next + 1,
                    &from,
                    roomiest,
                ));
        }
        Elsewhere::Stays
    }

    /// Points block `next`'s link at drive `to` and has everything that
    /// looks for its take follow. The drive is prepared with no lock held;
    /// under the state lock only the re-check that the clip hasn't started
    /// ([`State::may_move`]) and the link's rewrite run, so the clip can't
    /// start in between; the manifest file is written after, still before
    /// the batch's end can write its own ([`Router::close_routes`]).
    fn move_to(
        &self,
        next: usize,
        to: usize,
        room: DriveRoom,
        reason: Reason,
    ) -> Result<(), NotMoved> {
        let drive = &self.drives[to];
        let from = self.snapshot()[next].clone();
        let link = from.link.clone().ok_or(NotMoved::Refused)?;
        let name = from.folder.file_name().ok_or(NotMoved::Refused)?;
        let folder = drive.root.join(name);
        let take = self.agr.then_some(folder.as_path());
        let target = self
            .effects
            .prepare(&drive.root, take)
            .map_err(NotMoved::Failed)?;
        let moving = lock_or_recover(self.moving);
        let manifest = {
            let state = lock_or_recover(self.state);
            let pointed = if state.may_move(next, self.cancel) {
                self.effects
                    .repoint(&link, &target)
                    .map_err(NotMoved::Failed)
            } else {
                Err(NotMoved::Refused)
            };
            if let Err(e) = pointed {
                drop(state);
                drop(moving);
                if let Some(take) = take {
                    self.effects.remove_empty(take);
                }
                return Err(e);
            }
            let mut blocks = write_or_recover(self.blocks);
            if let Some(moved) = moved_blocks(&blocks, next, drive) {
                *blocks = Arc::new(moved);
            }
            follow_move(
                self.manifest,
                self.session_id,
                next,
                &folder,
                drive.drive_index,
            )
        };
        if let Some(manifest) = manifest {
            self.effects.write_manifest(&manifest);
        }
        drop(moving);
        if self.agr {
            // The empty folder it had on the drive it left; never a take.
            self.effects.remove_empty(&from.folder);
        }
        let (from_label, to_label) = (
            super::lines::drive_label(&from.folder),
            super::lines::drive_label(&folder),
        );
        let (needed, free) = (format_gb(room.needed_bytes), format_gb(room.free_bytes));
        let clip = next + 1;
        self.effects.log(&match reason {
            Reason::NeverFits => crate::messages::capture::room_clip_never_fits_elsewhere(
                clip,
                &from_label,
                &to_label,
                needed,
                free,
            ),
            Reason::Held => crate::messages::capture::room_clip_held_elsewhere(
                clip,
                &from_label,
                &to_label,
                needed,
                free,
            ),
            Reason::Unreadable => crate::messages::capture::room_clip_unreadable_elsewhere(
                clip,
                &from_label,
                &to_label,
                needed,
                free,
            ),
        });
        Ok(())
    }
}

impl super::CaptureRoom {
    /// What block `recording`'s clip writes, and to which volume: the check
    /// at its start counts it whole.
    pub(super) fn recording_writes(&self, recording: usize) -> Option<(String, u64)> {
        let blocks = self.blocks();
        let block = blocks.get(recording)?;
        let estimate = clip_estimate(&self.lock().sizes, block);
        Some((block.volume.clone(), estimate))
    }

    /// This batch's [`Router`], on the app's drives and effects.
    pub(super) fn router(&self) -> Router<'_, super::AppDrive<'_>, AppEffects> {
        Router {
            state: &self.state,
            blocks: &self.blocks,
            manifest: &self.manifest,
            moving: &self.moving,
            session_id: &self.session_id,
            drives: &self.drives,
            cancel: &self.cancel,
            agr: self.capture_mode == native::patch::CaptureMode::Agr.to_str_id(),
            drive: super::AppDrive(&self.app),
            effects: AppEffects,
        }
    }
}

/// Proof that a batch's clips no longer change drive ([`close_routes`]): the
/// end-of-batch take check takes one, so it can't run before.
pub(crate) struct RoutesClosed(());

/// Ends drive changes for the batch `room` follows, if any: a change under
/// way finishes first, manifest file and all.
pub(crate) fn close_routes(room: Option<&super::CaptureRoom>) -> RoutesClosed {
    if let Some(room) = room {
        room.router().close_routes();
    }
    RoutesClosed(())
}

#[cfg(test)]
#[path = "capture_room_route_tests.rs"]
mod tests;
