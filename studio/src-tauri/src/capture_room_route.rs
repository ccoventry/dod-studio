//! Render While Capturing's drive change (#1489): a clip that can't record to
//! the capture drive the plan gave it records to the one with the most room
//! instead, before it starts. "Can't" is one of three things: it can never
//! fit there (the check when the clip before starts says `CannotFit`, or a
//! hold's looks do for long enough to stop the batch), the batch holds for
//! its room there, or that drive can't be read. `CannotFit` leaves out what
//! the take recording now will free: a clip that take makes room for still
//! records elsewhere when a drive has room, but is only called short. A clip
//! short only until takes already recorded render stays at the check: they
//! often free the room before the clip before ends, and sending it elsewhere
//! then takes room a later clip was planned on (`live_route_sweep_tests.rs`).
//! With "Only when space is needed", a clip that doesn't fit at the check
//! holds first: the finished takes clean-up would delete are found with the
//! hold up, and only a clip they can't make room for either goes elsewhere
//! (`capture_room_kept.rs`).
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

use super::drive::drive_name;
use super::room_check::{Boundary, KeptRoom, RecordingClip, RoomDrive, measure_room};
use super::watch::{Check, Look, OtherDrive};
use super::{RoomBlock, State, clip_estimate};
use crate::capture_manager::CaptureManifest;
use lock_recover::{lock_or_recover, read_or_recover, write_or_recover};
use native::hlcr::capture_drive::{DriveRoom, pick_drive};
use native::hlcr::capture_room::RoomDecision;
use native::hlcr::take_cleanup::{AfterFinish, format_gb, volume_of};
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
    /// What a line about it being gone calls it (`drive::drive_name`).
    pub drive_name: String,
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
        let drive_name = drive_name(&dir);
        let root = if session_id.is_empty() {
            dir
        } else {
            dir.join(session_id)
        };
        drives.push(CaptureDrive {
            root,
            volume,
            drive_name,
            drive_index,
        });
    }
    drives
}

/// Where in the batch a clip's room is looked at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum When {
    /// The check when the clip before starts (`room_start::run_checks`).
    AtCheck {
        /// What the take recording on the clip's own drive frees once it is
        /// rendered and deleted ([`Router::recording_frees`]): `decide`
        /// doesn't count on it.
        recording_frees: u64,
    },
    /// A look of the hold's watcher.
    Watching {
        /// The game holds before the clip.
        held: bool,
        /// The clip is known never to fit its own drive
        /// ([`RouteNote::NeverFits`]). A single look's `CannotFit` can be
        /// momentary: a take between losing its rows and its files.
        never_fits: bool,
    },
}

/// Why a clip looks for another drive: its log lines say which, and an
/// ordinary hold (its own renders will free the room) logs none.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Reason {
    /// It can never fit its own drive (`CannotFit`).
    NeverFits,
    /// It is short of room on its own drive until renders free it: the
    /// batch holds for that, or is about to.
    Short,
    /// Its own drive can't be read.
    Unreadable,
}

impl Reason {
    /// Why `own`, the clip's own drive's check (`None`: that drive can't be
    /// read), sends the clip to another drive at `when`; `None`: it doesn't.
    /// An unreadable drive always does, also while the clip before records:
    /// waiting doesn't help, and a look with no check lets the batch go on
    /// toward it. Short of room, a clip looks elsewhere while the clip
    /// before records only when it can never fit; else once the game holds
    /// for it, since renders may free the room before.
    pub(super) fn to_look_elsewhere(when: When, own: Option<&Check>) -> Option<Self> {
        let Some(own) = own else {
            return Some(Reason::Unreadable);
        };
        let cannot_fit = matches!(own.decision, RoomDecision::CannotFit { .. });
        match when {
            When::AtCheck { recording_frees } => match own.decision {
                RoomDecision::CannotFit { short_bytes }
                    if short_bytes <= own.reclaimable_bytes.saturating_add(recording_frees) =>
                {
                    Some(Reason::Short)
                }
                RoomDecision::CannotFit { .. } => Some(Reason::NeverFits),
                _ => None,
            },
            When::Watching { .. } if own.resume() => None,
            When::Watching {
                never_fits: true, ..
            } if cannot_fit => Some(Reason::NeverFits),
            When::Watching { held, .. } => held.then_some(Reason::Short),
        }
    }
}

/// What looking for another drive came to.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Elsewhere {
    /// The clip records there now: the check on that drive (`None` when it
    /// can't be read a moment later).
    Moved(Option<Check>),
    /// Not now, but later: no drive has room yet and one will once renders
    /// free it there, or the clip can only move once the game holds. The
    /// check on that drive ([`Check::waiting_on`] names it).
    Later(Check),
    /// It stays: no drive has room now or later, or it can't move any more.
    Stays,
}

/// The check a boundary acts on: the clip's own drive's, or, when `when`
/// sends it elsewhere ([`Reason::to_look_elsewhere`]), what `elsewhere`
/// found. A clip that moved while held goes on once it fits where it went:
/// the extra clip's room a hold otherwise waits for is so it doesn't hold
/// again right after on the same drive, and the next boundary checks again
/// anyway. A clip that can never fit its own drive, or whose drive can't
/// be read, while another drive will have room holds for that drive rather
/// than stopping the batch or recording to a drive that isn't there: the
/// check is that drive's, so the renders and take clean-up work there.
/// `elsewhere` is told why the clip looks.
pub(super) fn boundary_check(
    own: Option<Check>,
    when: When,
    elsewhere: impl FnOnce(Reason) -> Elsewhere,
) -> Option<Check> {
    let Some(reason) = Reason::to_look_elsewhere(when, own.as_ref()) else {
        return own;
    };
    match elsewhere(reason) {
        Elsewhere::Moved(Some(mut check)) => {
            if let When::Watching { .. } = when {
                check.resume_bytes = check.resume_bytes.min(check.needed_bytes);
            }
            Some(check)
        }
        Elsewhere::Moved(None) => None,
        Elsewhere::Later(there) if reason != Reason::Short => Some(hold_for(there)),
        Elsewhere::Later(_) | Elsewhere::Stays => own,
    }
}

/// `there`, the check on the drive a clip waits for, as a hold that ends
/// only when the clip is sent there ([`Check::resume`]): never `Continue`,
/// also when that drive has the free space (exports claimed part of it, or the
/// clip can't be sent yet; `lines::hold_reason` words that case).
fn hold_for(mut there: Check) -> Check {
    if there.decision == RoomDecision::Continue {
        there.decision = RoomDecision::Hold {
            short_bytes: 0,
            reclaimable_bytes: there.reclaimable_bytes,
        };
    }
    there
}

/// One drive's room for the clip, as its own room check would measure it
/// there: `room` with what exports running there claim added to its needs,
/// and `check`, that measure (its `waiting_on` that drive).
#[derive(Debug, Clone, PartialEq)]
struct Candidate {
    room: DriveRoom,
    /// `Hold` also when the clip recording there now, which `decide` doesn't
    /// count on, frees the rest once its take is rendered and deleted.
    check: Check,
}

impl Candidate {
    /// The clip fits there now, or once takes there are gone.
    fn fits_later(&self) -> bool {
        !matches!(self.check.decision, RoomDecision::CannotFit { .. })
    }
}

/// The drive a clip no drive has room for now waits for: the first that will
/// have it. Else, while the takes clean-up keeps aren't counted yet
/// ([`Check::kept_uncounted`]), the one least short: they may make the room,
/// and the hold's first look tells.
fn waited_for(candidates: &[Option<Candidate>]) -> Option<(usize, &Candidate)> {
    let there = || {
        candidates
            .iter()
            .enumerate()
            .filter_map(|(i, c)| Some((i, c.as_ref()?)))
    };
    there().find(|(_, c)| c.fits_later()).or_else(|| {
        there()
            .filter(|(_, c)| c.check.kept_uncounted)
            .min_by_key(|(_, c)| c.check.needed_bytes.saturating_sub(c.check.free_bytes))
    })
}

/// What changing a clip's drive does outside the batch's own state.
pub(super) trait RouteEffects {
    /// Makes `root`, the batch's session folder on the drive the clip goes
    /// to, and resolves the link's new target. Reads that drive, so it can
    /// wait on one that is asleep: never called with a lock held. (An AGR
    /// batch, whose take folders would have to be made ahead, #403, never
    /// renders while capturing, so never gets here.)
    fn prepare(&self, root: &Path) -> std::io::Result<LinkTarget>;
    /// Points the clip's link at `target`: the link alone changes.
    fn repoint(&self, link: &Path, target: &LinkTarget) -> std::io::Result<()>;
    /// Writes the batch's manifest file, outcome still "planned".
    fn write_manifest(&self, manifest: &CaptureManifest);
    /// Adds a line to the activity log.
    fn log(&self, line: &str);
}

/// The disk, the manifest file and the activity log.
pub(super) struct AppEffects;

impl RouteEffects for AppEffects {
    fn prepare(&self, root: &Path) -> std::io::Result<LinkTarget> {
        std::fs::create_dir_all(root)?;
        native::sys::junction::link_target(root)
    }

    fn repoint(&self, link: &Path, target: &LinkTarget) -> std::io::Result<()> {
        native::sys::junction::repoint(link, target)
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
        if !self.still_to_start(next, cancel) {
            return false;
        }
        let before_still_recording = self.next_stop < next;
        let held_before_it = self.held && self.watching == Some(next);
        before_still_recording || held_before_it
    }

    /// Block `next` may record to another drive now. A clip whose own drive
    /// isn't there (`own_drive_gone`, unplugged) may move until it starts,
    /// also after the clip before stopped (#2014): the game may start it
    /// during the move, but on that drive it records into nothing whole, so
    /// at worst the move keeps the part after it. Any other clip waits as
    /// [`State::may_move`] says, since the move could split a take that
    /// would have recorded whole.
    pub(super) fn may_move_now(
        &self,
        next: usize,
        cancel: &AtomicBool,
        own_drive_gone: bool,
    ) -> bool {
        if own_drive_gone {
            self.still_to_start(next, cancel)
        } else {
            self.may_move(next, cancel)
        }
    }

    /// Block `next`'s clip hasn't started and the batch still runs. Between
    /// the clip before stopping and the game saying it holds, this is true
    /// while [`State::may_move`] isn't: the clip can move once it holds.
    fn still_to_start(&self, next: usize, cancel: &AtomicBool) -> bool {
        !self.finished
            && !self.routes_closed
            && !cancel.load(Ordering::Relaxed)
            && self.next_start <= next
    }

    /// Notes `note` for block `next`: true the first time, so its line is
    /// logged once per clip, not on every look of a hold.
    pub(super) fn first_note(&mut self, next: usize, note: RouteNote) -> bool {
        self.route_notes.insert((next, note))
    }
}

/// What is noted about a clip's drives, once each ([`State::first_note`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum RouteNote {
    /// It can never fit its own drive: the check said so, or a hold's looks
    /// did for long enough to stop the batch (`WatchEnv::try_other_drives`).
    NeverFits,
    /// The check found it can't fit its own drive with the takes clean-up
    /// keeps until needed left out: the hold's first look counts them, and
    /// says whether it never fits.
    KeptNotCounted,
    /// Said: no capture drive has room for it now or later.
    NoDrive,
    /// Said: it holds for another drive's room.
    Later,
    /// Pointing it at capture drive `n` (an index into the drives) failed:
    /// never tried again for this clip.
    Failed(usize),
    /// It moved after the clip before stopped with the game not held, its
    /// own drive gone (#2014): the game may have started it first, so a
    /// take of it that never settles is named as lost to the move.
    MovedLate,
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
    moved[index].drive_name = drive.drive_name.clone();
    Some(moved)
}

/// What a line calls the drive `block`'s clip can't record to: one that
/// can't be read is named as the drive its files land on
/// (`drive::drive_name`), the one to plug back in; one short of room by its
/// folder, as the room lines name it.
fn left_drive(block: &RoomBlock, reason: Reason) -> String {
    match reason {
        Reason::Unreadable => block.drive_name.clone(),
        Reason::NeverFits | Reason::Short => super::lines::drive_label(&block.folder),
    }
}

/// Each candidate's room, as [`pick_drive`] compares them.
fn rooms(candidates: &[Option<Candidate>]) -> Vec<Option<DriveRoom>> {
    candidates
        .iter()
        .map(|c| c.as_ref().map(|c| c.room))
        .collect()
}

/// Why a clip moves to another drive.
#[derive(Debug, Clone, Copy)]
struct MoveWhy {
    /// For its log line.
    reason: Reason,
    /// Its own drive isn't there: it may move until it starts
    /// ([`State::may_move_now`], #2014).
    own_drive_gone: bool,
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

    /// The room check for the boundary before block `next` as block
    /// `next - 1` starts, counted whole: the clip's own drive's, or another
    /// drive's when it can't record to its own ([`boundary_check`]). The
    /// clip recording only takes room from the drive it records to.
    ///
    /// With "Only when space is needed", a clip that doesn't fit holds on its
    /// own drive (for another, when its own can't be read) and the hold's
    /// first look goes on from here: finding what clean-up would delete can
    /// take seconds, and until the hold is up the next clip can start without
    /// room.
    pub(super) fn check(&self, next: usize) -> Option<Check> {
        let check = self.check_before_the_hold(next);
        if check.as_ref().is_some_and(|c| c.kept_uncounted) {
            lock_or_recover(self.state).first_note(next, RouteNote::KeptNotCounted);
        }
        check
    }

    /// [`Router::check`]'s answer, without looking for the takes clean-up
    /// keeps.
    fn check_before_the_hold(&self, next: usize) -> Option<Check> {
        let recording = next.checked_sub(1).and_then(|r| self.recording_clip(r));
        let boundary = Boundary {
            next,
            recording: recording.as_ref(),
            kept: KeptRoom::LeaveOut,
        };
        let own = self.own_check(boundary);
        if own.as_ref().is_some_and(|c| c.kept_uncounted) {
            return own;
        }
        let when = When::AtCheck {
            recording_frees: self
                .snapshot()
                .get(next)
                .map_or(0, |b| self.recording_frees(recording.as_ref(), &b.volume)),
        };
        if Reason::to_look_elsewhere(when, own.as_ref()) == Some(Reason::NeverFits) {
            lock_or_recover(self.state).first_note(next, RouteNote::NeverFits);
        }
        boundary_check(own, when, |reason| self.elsewhere(boundary, reason))
    }

    /// One look of the hold's watcher at the boundary before block `next`:
    /// as [`Router::check`], with what the clip recording has written so far
    /// taken off what it still writes.
    pub(super) fn look(&self, next: usize) -> Look {
        // `settling` is read before the check copies `recorded`: a take that
        // settles in between is either still settling here or already among
        // the takes the check counts, so no look gives up without it.
        let (held, settling, recording, mut never_fits, finishes_check) = {
            let mut state = lock_or_recover(self.state);
            (
                state.held,
                state.settling.clone(),
                state.recording,
                state.route_notes.contains(&(next, RouteNote::NeverFits)),
                state.route_notes.remove(&(next, RouteNote::KeptNotCounted)),
            )
        };
        let blocks = self.snapshot();
        let planned = blocks.get(next).map(|b| b.folder.clone());
        // A take settling on a drive that isn't there waits for the drive,
        // not to be measured: it holds up no stop (#2014), or a drive gone
        // for good would keep the hold from ever stopping.
        let settling = settling
            .iter()
            .any(|&i| blocks.get(i).is_none_or(|b| self.drive.drive_is_there(b)));
        let recording = recording.and_then(|r| self.recording_clip(r));
        // A walk of the take's folder, with the state unlocked (#1614);
        // while held nothing is written any more.
        let still_writes = |mut clip: RecordingClip| {
            clip.still_writes = if held {
                0
            } else {
                let written = self.drive.take_bytes(&clip.folder);
                clip.still_writes.saturating_sub(written)
            };
            clip
        };
        // Recording to another drive than the next clip's: nothing to write
        // there, so no folder to walk.
        let here = recording
            .clone()
            .filter(|clip| blocks.get(next).is_some_and(|b| b.volume == clip.volume))
            .map(still_writes);
        let own = self.own_check(Boundary {
            next,
            recording: here.as_ref(),
            kept: KeptRoom::Count,
        });
        if finishes_check && let Some(own) = &own {
            let when = When::AtCheck {
                recording_frees: here
                    .as_ref()
                    .map_or(0, |r| self.recording_frees(Some(r), &r.volume)),
            };
            if Reason::to_look_elsewhere(when, Some(own)) == Some(Reason::NeverFits) {
                lock_or_recover(self.state).first_note(next, RouteNote::NeverFits);
                never_fits = true;
            }
        }
        let when = When::Watching { held, never_fits };
        let check = boundary_check(own, when, |reason| {
            let recording = here.or_else(|| recording.map(still_writes));
            let boundary = Boundary {
                next,
                recording: recording.as_ref(),
                kept: KeptRoom::Count,
            };
            self.elsewhere(boundary, reason)
        });
        // No check with a clip left: its drive can't be read and no other
        // drive took it (`measure_room`). Gone only when the drive isn't
        // there, not when only its free space is unknown (#2014).
        let now = self.snapshot();
        let drive_gone =
            check.is_none() && now.get(next).is_some_and(|b| !self.drive.drive_is_there(b));
        Look {
            held,
            settling,
            drive_gone,
            moved: now.get(next).map(|b| &b.folder) != planned.as_ref(),
            check,
        }
    }

    /// The next clip's room on its own drive as it stands; `None` when it
    /// can't be read, or after the last block. A drive that isn't there for
    /// the clip counts as unreadable even when its letter's free space reads
    /// (#2014): another stick on the letter, or the disk under a folder
    /// mount gone, would take the clip's files into a folder that isn't its.
    fn own_check(&self, boundary: Boundary) -> Option<Check> {
        let blocks = self.snapshot();
        if blocks
            .get(boundary.next)
            .is_some_and(|b| !self.drive.drive_is_there(b))
        {
            return None;
        }
        measure_room(self.state, &blocks, boundary, &self.drive)
    }

    /// What `recording`'s take frees on `volume` once it is rendered and
    /// deleted. Asked after the drive's free space is read, so what it writes
    /// meanwhile never makes the drive look too small.
    fn recording_frees(&self, recording: Option<&RecordingClip>, volume: &str) -> u64 {
        let deletes = self.drive.policy().after_finish == AfterFinish::Delete;
        recording
            .filter(|r| deletes && r.volume == volume)
            .map_or(0, |r| {
                let written = self.drive.take_bytes(&r.folder);
                r.still_writes.saturating_add(written)
            })
    }

    /// Block `recording`'s clip as it starts: all of its estimate to write.
    fn recording_clip(&self, recording: usize) -> Option<RecordingClip> {
        let blocks = self.snapshot();
        let block = blocks.get(recording)?;
        let estimate = clip_estimate(&lock_or_recover(self.state).sizes, block);
        Some(RecordingClip {
            index: recording,
            volume: block.volume.clone(),
            folder: block.folder.clone(),
            still_writes: estimate,
        })
    }

    /// The clip after `boundary` can't record to its own drive: sends it to
    /// the capture drive with the most room for it now ([`pick_drive`]),
    /// trying the next when one fails. `reason`: why it looks, for the log
    /// lines.
    pub(super) fn elsewhere(&self, boundary: Boundary, reason: Reason) -> Elsewhere {
        let next = boundary.next;
        let blocks = self.snapshot();
        let Some(block) = blocks.get(next) else {
            return Elsewhere::Stays;
        };
        if block.link.is_none() || !lock_or_recover(self.state).still_to_start(next, self.cancel) {
            return Elsewhere::Stays;
        }
        let current = self.drives.iter().position(|d| d.volume == block.volume);
        let mut candidates = self.candidates(&blocks, boundary, current);
        let own_drive_gone = reason == Reason::Unreadable && !self.drive.drive_is_there(block);
        if !lock_or_recover(self.state).may_move_now(next, self.cancel, own_drive_gone) {
            return self.once_held(next, &candidates);
        }
        loop {
            let rooms = rooms(&candidates);
            let Some(to) = pick_drive(None, &rooms) else {
                return self.nowhere(next, block, &candidates, reason);
            };
            let Some(room) = rooms[to] else {
                return Elsewhere::Stays;
            };
            let why = MoveWhy {
                reason,
                own_drive_gone,
            };
            match self.move_to(next, to, room, why) {
                Ok(()) => {
                    return Elsewhere::Moved(self.own_check(boundary));
                }
                Err(NotMoved::Refused) => return self.once_held(next, &candidates),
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

    /// Each capture drive's room for the next clip, measured as its own
    /// check would there (`measure_room` on the blocks as they would be),
    /// with the state unlocked; `None` for its own drive (`current`), one
    /// that can't be read, and one that failed for it before.
    fn candidates(
        &self,
        blocks: &[RoomBlock],
        boundary: Boundary,
        current: Option<usize>,
    ) -> Vec<Option<Candidate>> {
        let next = boundary.next;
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
                let mut check = measure_room(self.state, &there, boundary, &self.drive)?;
                check.waiting_on = Some(OtherDrive {
                    folder: there[next].folder.clone(),
                    volume: drive.volume.clone(),
                });
                if let RoomDecision::CannotFit { short_bytes } = check.decision {
                    let reclaimable_bytes = check
                        .reclaimable_bytes
                        .saturating_add(self.recording_frees(boundary.recording, &drive.volume));
                    if short_bytes <= reclaimable_bytes {
                        check.kept_uncounted = false;
                        check.reclaimable_bytes = reclaimable_bytes;
                        check.decision = RoomDecision::Hold {
                            short_bytes,
                            reclaimable_bytes,
                        };
                    }
                }
                // Enough to send the clip there, with none to spare, is all a
                // hold for this drive waits for and asks clean-up for.
                check.resume_bytes = check
                    .needed_bytes
                    .saturating_add(self.drive.exports_reserved_on(&drive.volume));
                Some(Candidate {
                    room: DriveRoom {
                        free_bytes: check.free_bytes,
                        needed_bytes: check.resume_bytes,
                    },
                    check,
                })
            })
            .collect()
    }

    /// Block `next` may not move at this moment: while it is still to start
    /// (the clip before just stopped, and the game hasn't said it holds), it
    /// waits for a drive that has room now, or will; the look after the game
    /// holds sends it there.
    fn once_held(&self, next: usize, candidates: &[Option<Candidate>]) -> Elsewhere {
        if !lock_or_recover(self.state).still_to_start(next, self.cancel) {
            return Elsewhere::Stays;
        }
        pick_drive(None, &rooms(candidates))
            .and_then(|to| candidates[to].as_ref())
            .or_else(|| waited_for(candidates).map(|(_, c)| c))
            .map_or(Elsewhere::Stays, |c| Elsewhere::Later(c.check.clone()))
    }

    /// No drive has room for block `next` now: [`Elsewhere::Later`] when
    /// one will, or may ([`waited_for`]), else [`Elsewhere::Stays`]. A line
    /// once per clip says which, once it is sure, and only when the clip can't record to its own drive
    /// (`reason` not [`Reason::Short`]: an ordinary hold's own lines say what
    /// it waits for) and the batch has another capture drive.
    fn nowhere(
        &self,
        next: usize,
        block: &RoomBlock,
        candidates: &[Option<Candidate>],
        reason: Reason,
    ) -> Elsewhere {
        let from = left_drive(block, reason);
        let says = reason != Reason::Short && self.drives.len() > 1;
        if let Some((i, there)) = waited_for(candidates) {
            let says = says && there.fits_later();
            if says && lock_or_recover(self.state).first_note(next, RouteNote::Later) {
                let to = super::lines::drive_label(&self.drives[i].root);
                self.effects.log(&if reason == Reason::Unreadable {
                    crate::messages::capture::room_clip_unreadable_waits_for_drive(
                        next + 1,
                        &from,
                        &to,
                    )
                } else {
                    crate::messages::capture::room_clip_waits_for_drive(next + 1, &from, &to)
                });
            }
            return Elsewhere::Later(there.check.clone());
        }
        if says && lock_or_recover(self.state).first_note(next, RouteNote::NoDrive) {
            let roomiest = candidates
                .iter()
                .enumerate()
                .filter_map(|(i, c)| c.as_ref().map(|c| (i, c.room)))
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
    /// looks for its take follow. The drive is prepared with the state
    /// unlocked; under it only the re-check that the clip hasn't started
    /// ([`State::may_move_now`]) and the link's rewrite run, so a clip
    /// Studio has heard start stays. The whole change holds `moving`, so the batch's end
    /// ([`Router::close_routes`]) waits for it, manifest file and all, and
    /// no drive's folder is made after the end removed the empty ones.
    fn move_to(
        &self,
        next: usize,
        to: usize,
        room: DriveRoom,
        why: MoveWhy,
    ) -> Result<(), NotMoved> {
        let MoveWhy {
            reason,
            own_drive_gone,
        } = why;
        let drive = &self.drives[to];
        let from = self.snapshot()[next].clone();
        let link = from.link.clone().ok_or(NotMoved::Refused)?;
        let name = from.folder.file_name().ok_or(NotMoved::Refused)?;
        let folder = drive.root.join(name);
        let moving = lock_or_recover(self.moving);
        if !lock_or_recover(self.state).may_move_now(next, self.cancel, own_drive_gone) {
            return Err(NotMoved::Refused);
        }
        let target = self
            .effects
            .prepare(&drive.root)
            .map_err(NotMoved::Failed)?;
        let (manifest, late) = {
            let mut state = lock_or_recover(self.state);
            if !state.may_move_now(next, self.cancel, own_drive_gone) {
                return Err(NotMoved::Refused);
            }
            // Allowed only because its drive is gone: the game may be
            // starting it as the link changes.
            let late = !state.may_move(next, self.cancel);
            self.effects
                .repoint(&link, &target)
                .map_err(NotMoved::Failed)?;
            if late {
                state.first_note(next, RouteNote::MovedLate);
            }
            // That was about the drive it leaves.
            state.route_notes.remove(&(next, RouteNote::NeverFits));
            let mut blocks = write_or_recover(self.blocks);
            if let Some(moved) = moved_blocks(&blocks, next, drive) {
                *blocks = Arc::new(moved);
            }
            let manifest = follow_move(
                self.manifest,
                self.session_id,
                next,
                &folder,
                drive.drive_index,
            );
            (manifest, late)
        };
        if let Some(manifest) = manifest {
            self.effects.write_manifest(&manifest);
        }
        drop(moving);
        let (from_label, to_label) = (
            left_drive(&from, reason),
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
            Reason::Short => crate::messages::capture::room_clip_short_elsewhere(
                clip,
                &from_label,
                &to_label,
                needed,
                free,
            ),
            Reason::Unreadable if late => {
                crate::messages::capture::room_clip_unreadable_elsewhere_late(
                    clip,
                    &from_label,
                    &to_label,
                    needed,
                    free,
                )
            }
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

/// The batch's session folder in each of its capture folders, two on one
/// volume included: what [`remove_unused_session_folders`] tries. None
/// without a session id, so a capture folder itself is never tried.
pub(crate) fn session_folders(dirs: &[PathBuf], session_id: &str) -> Vec<PathBuf> {
    if session_id.is_empty() {
        return Vec::new();
    }
    let mut folders: Vec<PathBuf> = Vec::new();
    for dir in dirs {
        let Ok(dir) = std::path::absolute(dir) else {
            continue;
        };
        let folder = dir.join(session_id);
        if !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    folders
}

/// Removes the batch's session folders ([`session_folders`]) that hold
/// nothing as the batch ends: one made for clips that all recorded to other
/// drives (#1489), or emptied by take clean-up. A folder with anything in
/// it stays. Runs after [`close_routes`], so no change of drive makes one
/// again after.
pub(crate) fn remove_unused_session_folders(room: Option<&super::CaptureRoom>) {
    let Some(room) = room else {
        return;
    };
    let removed = remove_empty_folders(room.session_folders.iter().map(PathBuf::as_path));
    if removed > 0 {
        native::log_markdown(&crate::messages::capture::room_unused_session_folders(
            removed,
        ));
    }
}

/// Removes each of `folders` that is empty; how many went.
fn remove_empty_folders<'a>(folders: impl Iterator<Item = &'a Path>) -> usize {
    folders.filter(|f| std::fs::remove_dir(f).is_ok()).count()
}

#[cfg(test)]
#[path = "capture_room_route_tests.rs"]
mod tests;
