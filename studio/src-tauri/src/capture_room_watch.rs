//! Render While Capturing's hold watcher (#861, #1497): while a batch holds
//! before a clip, it looks at the clip's drive once per [`WatchEnv::pause`]
//! and lets the batch go, stops it, or keeps waiting. The decisions live
//! here; what they read and do (the drive, the Render tab, the game's hold)
//! sits behind [`WatchEnv`], so tests run the loop without a game, a drive or
//! the app (#1613).

use crate::take_cleanup_manager::Shortfall;
use native::hlcr::capture_room::{FREEING_BYTES, RoomDecision, StopDebounce, hold_seconds};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// A hold with nothing queued or rendering this long can't be helped by
/// waiting: it goes on when the clip has its own room, and stops when not.
/// The stop counts only looks on which the batch may stop ([`Measured`]).
const IDLE_HOLD_LIMIT: Duration = Duration::from_secs(60);

/// How long a held batch waits for a clip's capture drive to be readable
/// again (plugged back in) before it stops (#2014). Counted only on looks on
/// which the batch may stop, as [`IDLE_HOLD_LIMIT`] is. The log lines say
/// it in words from this (`messages::capture::room_holding_drive_gone`).
pub(super) const DRIVE_GONE_LIMIT: Duration = Duration::from_secs(60);

/// How often a hold asks take clean-up again when nothing it plans by has
/// changed: no take newly finished and free space didn't move (#1684).
pub(super) const REASK_EVERY: Duration = Duration::from_secs(10);

/// Another capture drive a clip waits for (#1489).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct OtherDrive {
    /// The clip's folder there.
    pub folder: PathBuf,
    /// Its volume, worked out as the batch began: asking Windows for it
    /// reads the drive, and the hold is raised with the state locked (#1614).
    pub volume: String,
}

/// One look at the drive before a clip boundary.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Check {
    /// `capture_room::decide` for the boundary.
    pub decision: RoomDecision,
    /// What the drive must have free for a held batch to go on: the one
    /// figure both the release and take cleanup's room request use (#1684).
    /// `capture_room::resume_bytes`, except that takes kept until needed
    /// never raise it past `needed_bytes` (`room_check::measure_room`), and
    /// that on another drive (`waiting_on`) it is what sends the clip there:
    /// its own need and what exports have claimed, which clean-up is not
    /// asked for ([`Check::cleanup_pieces`]).
    pub resume_bytes: u64,
    /// What the drive must have free for the clip to start: the clip, what
    /// the one recording still writes there, and the headroom.
    pub needed_bytes: u64,
    /// What the takes counted there free once rendered and deleted.
    pub reclaimable_bytes: u64,
    /// What the drive had free.
    pub free_bytes: u64,
    /// What the clip after the boundary is expected to need.
    pub next_clip_bytes: u64,
    /// What the clip recording now still has to write to that drive.
    pub writing_bytes: u64,
    /// How many of the batch's takes on that drive have all their renders
    /// finished: the ones take clean-up can delete. One more is a reason to
    /// ask it again (#1684).
    pub finished_takes: usize,
    /// One of the batch's takes on that drive still has a render to come: it
    /// is queued or rendering, was handed to the Render tab and isn't listed
    /// yet, or its files are being deleted. Its room is not take clean-up's to
    /// refuse, so a hold may still wait for it (#1697).
    pub render_awaited: bool,
    /// The other capture drive this check is for: the batch holds for that
    /// drive's room (#1489, `route::boundary_check`), so its renders go
    /// first and take clean-up is asked there. `None`: the clip's own drive.
    pub waiting_on: Option<OtherDrive>,
    /// It can't fit with the takes clean-up keeps until needed left out
    /// (`KeptRoom::LeaveOut`): the hold's first look counts them.
    pub kept_uncounted: bool,
}

impl Check {
    /// The clip's folder on the drive these figures are for: the one it
    /// waits for, or `own`, its own. Every line, stop text and clean-up
    /// request about a check names this drive.
    pub(super) fn folder<'a>(&'a self, own: &'a Path) -> &'a Path {
        self.waiting_on.as_ref().map_or(own, |d| &d.folder)
    }

    /// The volume of [`Check::folder`]'s drive; `own`: the clip's own.
    pub(super) fn volume<'a>(&'a self, own: &'a str) -> &'a str {
        self.waiting_on.as_ref().map_or(own, |d| &d.volume)
    }

    /// The batch may go on (`capture_room::may_resume`). Never on room on
    /// another drive: the clip isn't sent there yet, and the batch would go on
    /// toward its own.
    pub(super) fn resume(&self) -> bool {
        self.waiting_on.is_none() && self.free_bytes >= self.resume_bytes
    }

    /// What resuming waits for on top of the clip's own room: up to one
    /// more clip's worth, while the takes there can still free it, or what
    /// exports have claimed on another drive.
    pub(super) fn resume_extra_bytes(&self) -> u64 {
        self.resume_bytes.saturating_sub(self.needed_bytes)
    }

    /// What a held batch asks take cleanup to make room for on its one
    /// drive (`SpaceNeed::pieces` and `fallback_pieces`, headroom on top):
    /// the clip recording, the next clip and the extra the release waits
    /// for, so cleanup deletes up to the figure the hold resumes at (#1684).
    /// When no deletion reaches that, the clips alone, so the next clip
    /// still gets its room. On another drive the extra is what exports have
    /// claimed, which they give back as they end: no take is deleted for it.
    pub(super) fn cleanup_pieces(&self) -> (Vec<u64>, Option<Vec<u64>>) {
        let clips = self.writing_bytes.saturating_add(self.next_clip_bytes);
        let extra = self.resume_extra_bytes();
        if extra == 0 || self.waiting_on.is_some() {
            return (vec![clips], None);
        }
        (vec![clips.saturating_add(extra)], Some(vec![clips]))
    }
}

/// What one look of the watcher found.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Look {
    /// The game said it is holding.
    pub held: bool,
    /// A recorded take hasn't settled: its size isn't learned yet, so no
    /// hold gives up while one is.
    pub settling: bool,
    /// `None`: the drive can't be read, or no clip is left to hold for.
    pub check: Option<Check>,
    /// The clip's drive isn't there (unplugged) and no other capture drive
    /// took it (`check` is `None`): going on would record it into nothing
    /// (#2014).
    pub drive_gone: bool,
    /// The look sent the clip to another capture drive (#1489): a drive
    /// that was gone is not its drive any more, so it is never said to be
    /// back (#2014).
    pub moved: bool,
}

/// Why a hold that can't end on its own stops the batch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Stuck {
    /// Every pending take rendered and deleted would still leave the clip
    /// this short.
    CannotFit { short_bytes: u64 },
    /// Nothing has been queued or rendering for [`IDLE_HOLD_LIMIT`], with
    /// the clip this short of its own room (more than 0: with its room it
    /// goes on instead).
    Idle { short_bytes: u64 },
}

/// What asking take clean-up for room came to, as the watch needs it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Asked {
    /// No deletion makes room: said once per boundary, and again when its
    /// figures change.
    Short(Shortfall),
    /// The clip's own room is there, and no deletion makes room for the clip
    /// to spare as well (#1697).
    NoSpare,
    /// Anything else: room made, nothing to do, or clean-up waits for no need.
    Other,
}

/// The last time a hold asked take clean-up for room, and what it saw then.
#[derive(Debug, Clone, Copy, PartialEq)]
struct RoomAsk {
    at: Instant,
    /// [`planned_free`] then.
    planned_free: u64,
    finished_takes: usize,
    /// Clean-up refused the clip to spare, and nothing else stood in the way
    /// of going on without it.
    spare_refused: bool,
}

/// Free space as clean-up plans by it: what the drive has once the clip
/// recording has written the rest of its estimate. While that clip records,
/// free space falls as fast as what it still has to write, and this stays
/// level.
fn planned_free(check: &Check) -> u64 {
    check.free_bytes.saturating_sub(check.writing_bytes)
}

/// Whether a hold asks take clean-up for room on this look (#1684). Asking
/// walks every Destinations folder, so it asks again only when the answer can
/// have changed: a take newly finished, [`planned_free`] moved by
/// [`FREEING_BYTES`] (a delete, another program, or a clip writing past its
/// estimate), or [`REASK_EVERY`] passed. A refused clip to spare is asked for
/// once more on the next look: a take reads finished a moment before clean-up
/// may delete it, so one refusal can be about a take it hasn't seen yet (#1697).
fn should_ask(last: Option<&RoomAsk>, check: &Check, now: Instant) -> bool {
    let Some(last) = last else {
        return true;
    };
    last.spare_refused
        || check.finished_takes > last.finished_takes
        || planned_free(check).abs_diff(last.planned_free) >= FREEING_BYTES
        || now.saturating_duration_since(last.at) >= REASK_EVERY
}

/// Where a hold stands, for the status line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum HoldState {
    /// Asked for; the clip before the boundary is still recording.
    Holding,
    /// The game said it is holding.
    Held,
}

impl HoldState {
    pub(super) fn of(held: bool) -> Self {
        if held { Self::Held } else { Self::Holding }
    }

    /// The name the frontend words the state by (`render_while_capturing.js`).
    pub(super) fn wire_name(self) -> &'static str {
        match self {
            Self::Holding => "holding",
            Self::Held => "held",
        }
    }
}

/// What the watcher reads and does. Block indexes are the batch's, from 0.
pub(super) trait WatchEnv {
    /// The clock the watch measures waits by.
    fn now(&self) -> Instant;
    /// Waits until the next look: the watch's cadence.
    fn pause(&self);
    /// The batch was cancelled, or its hold lifted elsewhere.
    fn is_over(&self) -> bool;
    /// The block the hold waits to have room for; `None` ends the watch.
    fn watching(&self) -> Option<usize>;
    /// The blocks that started since the last call while the watch waited
    /// for their room, oldest first (#1613).
    fn take_slipped(&self) -> Vec<usize>;
    /// Clips started meanwhile (the blocks in `slipped`) and moved the watch
    /// from block `from` on to block `next`. `last` is the last look at
    /// `from`'s boundary, if any: what block `from`'s clip had to record
    /// with (#1613). `drive_gone`: the hold waited for `from`'s gone drive
    /// (#2014), so that clip may have recorded into nothing.
    fn send_moved(
        &self,
        from: usize,
        slipped: &[usize],
        next: usize,
        last: Option<&Check>,
        drive_gone: bool,
    );
    /// The first look at block `next`'s boundary after a move: what it
    /// needs (#1613). Once per move; the first hold's is said when it starts.
    fn send_boundary(&self, next: usize, check: &Check);
    /// The first look at block `next`'s boundary after a move found its
    /// drive gone too (#2014).
    fn send_boundary_drive_gone(&self, next: usize);
    /// A look found block `next`'s drive again after looks that found it
    /// gone (#2014): says so, and puts the renders on it first.
    fn send_drive_back(&self, next: usize);
    /// The status line of a hold for block `next`'s gone drive (#2014):
    /// whether the game holds, and how long until the batch stops (`None`
    /// before that count starts).
    fn send_drive_gone_status(&self, next: usize, held: bool, stops_in: Option<Duration>);
    /// Drops every drive's cached free space, so the next look reads them as
    /// they are now: a drive plugged back in a moment ago is in the disk
    /// list only once it is read again (#2014).
    fn forget_free_space(&self);
    /// Measures the drive for block `next` (and learns from finished
    /// renders on the way). A clip that can't go on where it is may also be
    /// sent to another capture drive here: this re-points the clip's link
    /// and rewrites the manifest file (#1489, `route::Router::look`).
    fn look(&self, next: usize) -> Look;
    /// The hold on block `next` waits for another drive than the look
    /// before did (`check.waiting_on` changed, #1489): puts the renders on
    /// the drive `check` is for first.
    fn send_drive_changed(&self, next: usize, check: &Check);
    /// Block `next`'s clip has been unable to fit its own drive long enough
    /// to stop the batch: from now on a look may hold for another drive that
    /// will have room (#1489). True the first time, when one more look
    /// decides; false when that look was had, and the batch stops.
    fn try_other_drives(&self, next: usize) -> bool;
    /// The hold can't go on yet: asks take clean-up (when it waits for need
    /// to delete) for the room [`Check::cleanup_pieces`] names on block
    /// `next`'s drive. `said` is the shortfall this boundary already logged
    /// and toasted, so only a changed one is said again.
    fn make_room(&self, next: usize, check: &Check, said: Option<Shortfall>) -> Asked;
    /// Ends the watch on block `next` and lifts the hold; false when a clip
    /// started meanwhile and moved the watch on, and nothing changed.
    fn release(&self, next: usize) -> bool;
    /// Something is queued or rendering in the Render tab.
    fn has_pending_renders(&self) -> bool;
    /// The hold on block `next` ended with `free_bytes` free after `waited`.
    fn send_going_on(&self, next: usize, free_bytes: u64, waited: Duration);
    /// The hold on block `next` ended after `waited` with the clip's own
    /// room but not the clip to spare it waited for: nothing was left
    /// rendering to free it, for [`IDLE_HOLD_LIMIT`] (#1684) or with take
    /// clean-up saying no deletion would (#1697).
    fn send_going_on_without_spare(&self, next: usize, free_bytes: u64, waited: Duration);
    /// The hold on block `next` ended after `waited` with nothing measured:
    /// its drive's free space can't be read (the drive is there), or no clip
    /// is left to hold for (#1613).
    fn send_released_unmeasured(&self, next: usize, waited: Duration);
    /// Cancels the batch before block `next`, saying why, with the figures
    /// and drive of `check`, the last look.
    fn stop_batch(&self, next: usize, check: &Check, why: Stuck);
    /// Cancels the batch before block `next`: its capture drive can't be
    /// read, and no other capture drive can take the clip (#2014).
    fn stop_batch_drive_gone(&self, next: usize);
    /// Updates the hold's status line: `short_bytes` still to free before it
    /// goes on (the clip to spare included), and about how long until renders
    /// free it (`None` before a rate is known).
    fn send_status(&self, state: HoldState, short_bytes: u64, eta_secs: Option<f64>);
    /// The watch ends with the hold still on (cancelled, stopped here, or
    /// the batch finished): forgets the watch and the drive renders favour.
    fn end_unreleased(&self);
    /// Clears the hold line in the frontend, unless a newer hold has
    /// started since this one ended.
    fn send_cleared(&self);
}

/// What the watch has measured for the block it waits on; starts over when
/// the watch moves to another block, maybe on another drive.
struct Measured {
    /// Nothing queued or rendering since then, whatever the batch was doing:
    /// when to go on without the clip to spare.
    idle_since: Option<Instant>,
    /// Nothing queued or rendering, on looks the batch may stop. Not while
    /// the clip before still records or its take settles: its render can't
    /// be queued yet, so a clip longer than [`IDLE_HOLD_LIMIT`] would stop
    /// the batch just before the render it waits for (#1489).
    idle_stop: StopDebounce,
    cannot_fit: StopDebounce,
    /// The clip's drive can't be read, on looks the batch may stop (#2014).
    drive_gone: StopDebounce,
    /// The last look found the clip's drive gone (or the hold began for
    /// that): the next look that finds it says it is back (#2014).
    saw_gone: bool,
    /// A look with the drive there and its free space unknown has been
    /// looked at again with the cache dropped ([`run_watch`], #2014).
    relooked: bool,
    first_free: Option<(Instant, u64)>,
    /// The last look that could measure the drive.
    last_check: Option<Check>,
    /// The watch moved here and hasn't said yet what this boundary needs.
    unannounced: bool,
    /// The drive was said to be back since the last time it was said gone:
    /// a drive that goes again says so again (#2014).
    said_back: bool,
    /// The last time this boundary asked take clean-up for room.
    asked: Option<RoomAsk>,
    /// The last shortfall this boundary said (no deletion makes room).
    short_said: Option<Shortfall>,
    /// The other drive the hold waits for; `None`: the clip's own.
    waiting_on: Option<OtherDrive>,
}

impl Default for Measured {
    fn default() -> Self {
        Self {
            idle_since: None,
            idle_stop: StopDebounce::lasting(IDLE_HOLD_LIMIT),
            cannot_fit: StopDebounce::default(),
            drive_gone: StopDebounce::lasting(DRIVE_GONE_LIMIT),
            saw_gone: false,
            relooked: false,
            first_free: None,
            last_check: None,
            unannounced: false,
            said_back: false,
            asked: None,
            short_said: None,
            waiting_on: None,
        }
    }
}

/// The block a hold began waiting for, as the room check left it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct WatchStart {
    pub next: usize,
    /// The hold's first line already said what this boundary needs; false
    /// when clips slipped past the boundary the check measured and the hold
    /// landed further on, where the first look says it (#1614).
    pub announced: bool,
    /// The other drive whose renders the hold put first as it began.
    pub waiting_on: Option<OtherDrive>,
    /// The hold began because the clip's drive isn't there (#2014).
    pub drive_gone: bool,
}

/// Watches a held batch until it may go on, has to stop, or ends. Waits for
/// the block [`WatchEnv::watching`] names, read at every look: a clip that
/// starts meanwhile moves it on. Starts from the block the hold began for,
/// so a clip that starts before the first look moves the watch like any
/// other, with its lines (#1614).
pub(super) fn run_watch(env: &impl WatchEnv, start: WatchStart) {
    let started = env.now();
    let mut measured = Measured {
        unannounced: !start.announced,
        waiting_on: start.waiting_on,
        saw_gone: start.drive_gone,
        ..Measured::default()
    };
    let mut watched = Some(start.next);
    let mut released = false;
    loop {
        if env.is_over() {
            break;
        }
        let Some(next) = env.watching() else {
            break;
        };
        if watched != Some(next) {
            if let Some(from) = watched {
                let slipped = env.take_slipped();
                env.send_moved(
                    from,
                    &slipped,
                    next,
                    measured.last_check.as_ref(),
                    measured.saw_gone,
                );
                measured = Measured {
                    unannounced: true,
                    ..Measured::default()
                };
            }
            watched = Some(next);
        }
        let look = env.look(next);
        if env.watching() != Some(next) {
            // A clip started during the look and moved the watch on. The
            // look may have counted that clip twice, as the one recording and
            // as the one after the boundary, so it neither makes room nor
            // stands as what the clip started with: the next pass moves on
            // (#1613).
            continue;
        }
        // Not while the clip before still records or its take settles: a
        // stop then cuts that clip, or leaves its take unhanded.
        let may_give_up = look.held && !look.settling;
        // A clip whose drive is gone, with no other drive to take it, would
        // record into nothing: the hold stays until the drive can be read
        // again, and stops the batch once it has stayed gone for
        // `DRIVE_GONE_LIMIT` with the game held (#2014).
        let gone_too_long =
            measured
                .drive_gone
                .should_stop(look.drive_gone && may_give_up, 0, env.now());
        if gone_too_long {
            env.stop_batch_drive_gone(next);
            break;
        }
        if look.drive_gone {
            measured.saw_gone = true;
            // A run of looks is only "every look for that long" if nothing
            // came between: the next look at the drive starts them over, and
            // a drive that comes back unmeasured is looked at again (#2014).
            measured.relooked = false;
            measured.cannot_fit.should_stop(false, 0, env.now());
            measured.idle_stop.should_stop(false, 0, env.now());
            // Clean-up's answer from before it went too: its refusal ends the
            // hold only on two looks in a row (#1697), and it is asked again
            // as soon as the drive is back.
            measured.asked = None;
            let said_back = std::mem::take(&mut measured.said_back);
            if std::mem::take(&mut measured.unannounced) || said_back {
                env.send_boundary_drive_gone(next);
            }
            env.send_drive_gone_status(next, look.held, measured.drive_gone.left(env.now()));
            env.pause();
            continue;
        }
        if look.moved {
            measured.saw_gone = false;
        } else if measured.saw_gone && look.check.as_ref().is_none_or(|c| c.waiting_on.is_none()) {
            // Only a look at the clip's own drive finds it back: one for
            // another drive it waits for says nothing about it (#2014).
            measured.saw_gone = false;
            measured.said_back = true;
            env.send_drive_back(next);
        }
        let Some(check) = look.check else {
            // The drive is there with its free space unknown: once per run
            // of such looks, look again with the cache dropped, since a
            // drive just plugged back in reads so until the disk list is
            // read again (#2014). Still unknown (a share), or the clip
            // recording is the last: don't hold on a guess (#1613).
            if !std::mem::replace(&mut measured.relooked, true) {
                env.forget_free_space();
                continue;
            }
            if env.release(next) {
                env.send_released_unmeasured(next, env.now().duration_since(started));
                released = true;
                break;
            }
            continue;
        };
        measured.relooked = false;
        if check.waiting_on != measured.waiting_on {
            // Another drive's figures: how fast it frees, when clean-up was
            // asked and how long nothing rendered start over. Whether the
            // clip's own drive was gone is about that drive, and stays.
            env.send_drive_changed(next, &check);
            measured = Measured {
                unannounced: measured.unannounced,
                said_back: measured.said_back,
                saw_gone: measured.saw_gone,
                waiting_on: check.waiting_on.clone(),
                ..Measured::default()
            };
        }
        if std::mem::take(&mut measured.unannounced) {
            env.send_boundary(next, &check);
        }
        measured.last_check = Some(check.clone());
        let free = check.free_bytes;
        let (at, free0) = *measured.first_free.get_or_insert((env.now(), free));
        let rate = (free > free0)
            .then(|| (free - free0) as f64 / env.now().duration_since(at).as_secs_f64().max(1.0));
        let short = check.needed_bytes.saturating_sub(free);

        let renders = env.has_pending_renders();
        measured.idle_since = if renders {
            None
        } else {
            measured.idle_since.or(Some(env.now()))
        };
        let idle = measured
            .idle_since
            .is_some_and(|t| env.now().duration_since(t) >= IDLE_HOLD_LIMIT);
        // Idle with the clip's own room there: only the extra clip's worth
        // is missing, and nothing is left running to free it, so the clip
        // goes on rather than the batch stopping for room it has (#1684).
        // Not for room on another drive: the clip isn't sent there yet.
        if check.resume() || (idle && short == 0 && check.waiting_on.is_none()) {
            if !env.release(next) {
                continue;
            }
            let waited = env.now().duration_since(started);
            if check.resume() {
                env.send_going_on(next, free, waited);
            } else {
                env.send_going_on_without_spare(next, free, waited);
            }
            released = true;
            break;
        }
        // "Can't fit" must last (`STOP_DEBOUNCE`): a take between losing
        // its rows and its files, or a render that just errored, can say so
        // for a moment.
        let now = env.now();
        let gave_up = measured.cannot_fit.should_stop(
            may_give_up && matches!(check.decision, RoomDecision::CannotFit { .. }),
            free,
            now,
        );
        let idle_stop = measured
            .idle_stop
            .should_stop(may_give_up && !renders, free, now);
        if gave_up || idle_stop {
            let why = match check.decision {
                RoomDecision::CannotFit { .. } if env.try_other_drives(next) => continue,
                RoomDecision::CannotFit { short_bytes } => Stuck::CannotFit { short_bytes },
                _ => Stuck::Idle { short_bytes: short },
            };
            env.stop_batch(next, &check, why);
            break;
        }
        // Up to the figure the release waits for, not only the clip's own
        // room: with "Only when space is needed" nothing else deletes the
        // finished takes that figure counts on (#1684). After the stop is
        // decided, never before: clean-up can take longer than a stop waits,
        // and the room it just made is only in the next look (#1489).
        if should_ask(measured.asked.as_ref(), &check, env.now()) {
            let asked = env.make_room(next, &check, measured.short_said);
            if let Asked::Short(fall) = asked
                && fall.worth_saying_after(measured.short_said.as_ref())
            {
                measured.short_said = Some(fall);
            }
            // The clip to spare counts on finished takes clean-up won't
            // delete, so its room can't come, and waiting out the minute they
            // count for (`FINISHED_GRACE`) is no use (#1697). Only once the
            // clip before has settled: until then its render isn't queued yet.
            // Not on a shortfall: the clip's own room, which this look saw,
            // was gone when clean-up measured, so the next look decides.
            let spare_refused = asked == Asked::NoSpare
                && short == 0
                && check.waiting_on.is_none()
                && may_give_up
                && !check.render_awaited
                && !env.has_pending_renders();
            let refused_before = measured
                .asked
                .is_some_and(|a| a.spare_refused && a.finished_takes == check.finished_takes);
            measured.asked = Some(RoomAsk {
                at: env.now(),
                planned_free: planned_free(&check),
                finished_takes: check.finished_takes,
                spare_refused,
            });
            // Clean-up can take seconds: a cancel meanwhile ends the watch
            // before it says anything more about this batch.
            if env.is_over() {
                break;
            }
            if spare_refused && refused_before {
                if !env.release(next) {
                    continue;
                }
                let waited = env.now().duration_since(started);
                env.send_going_on_without_spare(next, free, waited);
                released = true;
                break;
            }
        }
        // What the hold still waits for: with the clip's own room there,
        // the extra clip's worth, never "0 MB" (#1684).
        let waiting = check.resume_bytes.saturating_sub(free);
        env.send_status(
            HoldState::of(look.held),
            waiting,
            hold_seconds(waiting, rate),
        );
        env.pause();
    }
    if !released {
        env.end_unreleased();
    }
    env.send_cleared();
}

#[cfg(test)]
#[path = "capture_room_watch_tests.rs"]
mod tests;
