//! Takes kept after their clip finished, as room a batch can still get
//! (#1489). With "Only when space is needed", a drive normally holds finished
//! takes, this batch's and older ones, and they go only when take clean-up is
//! asked. How long ago a take finished says nothing about that: a clip that
//! is short only while nobody asked must not count as one that can never fit.
//!
//! So a room check that finds a clip can't fit counts what clean-up would
//! delete there before it says so ([`count_kept`]). Once clean-up has failed
//! on a take for [`FAILED_GRACE`], that take is no room; the takes behind it
//! still count, as clean-up tries them before one whose delete failed lately
//! (#1988). That lasts only while it keeps failing in this hold
//! ([`KeptTakes::asked`], [`KeptTakes::start_hold`]).
//!
//! Finding those takes walks every Destinations folder, so one walk serves
//! every drive until clean-up may be asked again ([`REASK_EVERY`]), and it
//! runs with the state unlocked.

use super::State;
use super::room_check::RoomDrive;
use super::watch::{Asked, Check, REASK_EVERY};
use crate::take_cleanup_manager::MadeRoom;
use lock_recover::lock_or_recover;
use native::hlcr::capture_room::PendingTake;
use native::hlcr::take_cleanup::folder_key;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long a take clean-up fails to delete still counts: a few asks, for a
/// file a player or Explorer had open for a moment. Shorter than the minute
/// after which a hold nothing renders for stops, so by then the clip is one
/// that can't fit there, and the other drives are tried first.
const FAILED_GRACE: Duration = Duration::from_secs(30);

/// How long after its last failure a take still counts as failing while the
/// asks on its drive try nothing: two asks, as one alone can come from free
/// space dipping for a moment.
const FAILED_LAPSES: Duration = REASK_EVERY.saturating_mul(2);

/// A finished take clean-up may delete when a job needs its room.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct KeptTake {
    pub folder: PathBuf,
    pub volume: String,
}

/// What a batch knows about the finished takes on its capture drives.
#[derive(Debug, Default)]
pub(super) struct KeptTakes {
    /// The last walk's list, and when it ended.
    listed: Option<(Instant, Arc<Vec<KeptTake>>)>,
    /// The takes clean-up keeps failing to delete, by `folder_key`.
    failed: HashMap<String, Failing>,
}

/// A take clean-up tried to delete and couldn't, every time it tried since.
#[derive(Debug)]
struct Failing {
    /// The drive it was asked for room on.
    volume: String,
    /// When the ask that first failed on it began.
    since: Instant,
    /// When an ask last failed on it.
    last: Instant,
}

impl KeptTakes {
    /// A hold begins: a take that failed in an earlier one gets another
    /// chance, as what kept its files open may be gone.
    pub(super) fn start_hold(&mut self) {
        self.failed.clear();
    }

    /// A hold asked clean-up for the room `check` is short of, on the drive it
    /// waits for (`own`: the clip's own volume), in an ask that started at
    /// `began`; [`KeptTakes::asked`] notes what came of it.
    pub(super) fn asked_for(
        &mut self,
        check: &Check,
        own: &str,
        began: Instant,
        made: MadeRoom,
    ) -> Asked {
        self.asked(check.volume(own), began, made)
    }

    /// Clean-up was asked for room on `volume` at `began`, and `made` is what
    /// came of it; returns it as the watch needs it. The takes it couldn't
    /// delete count as failing from the start of the first such ask, which can
    /// itself take long; one on that drive it deleted or no longer needed
    /// isn't failing any more, nor one no ask there has tried for
    /// [`FAILED_LAPSES`]. What failed on another drive stays noted, since this
    /// ask never tried it: else two drives with a take that can't be deleted
    /// would send the hold back and forth for good.
    fn asked(&mut self, volume: &str, began: Instant, made: MadeRoom) -> Asked {
        let failed = match made {
            MadeRoom::Deleted { failed, .. } => failed,
            tried_nothing => {
                self.failed.retain(|_, failing| {
                    failing.volume != volume || failing.last.elapsed() < FAILED_LAPSES
                });
                return match tried_nothing {
                    MadeRoom::Short(fall) => Asked::Short(fall),
                    MadeRoom::OnlyFallbackFits => Asked::NoSpare,
                    _ => Asked::Other,
                };
            }
        };
        let keys: Vec<String> = failed
            .iter()
            .map(|folder| folder_key(&folder.to_string_lossy()))
            .collect();
        self.failed
            .retain(|key, failing| failing.volume != volume || keys.contains(key));
        for key in keys {
            let last = Instant::now();
            self.failed
                .entry(key)
                .and_modify(|failing| failing.last = last)
                .or_insert_with(|| Failing {
                    volume: volume.to_string(),
                    since: began,
                    last,
                });
        }
        Asked::Other
    }

    /// Clean-up has failed for [`FAILED_GRACE`] on the take at `folder`, or on
    /// one inside it (a block's folder holds its take), so that take is no
    /// room. Only that take: clean-up gets to the others (#1988).
    pub(super) fn stuck_under(&self, folder: &Path) -> bool {
        self.failed.iter().any(|(key, failing)| {
            failing.since.elapsed() >= FAILED_GRACE && is_under(Path::new(key), folder)
        })
    }

    /// Time passes: everything noted is `by` older.
    #[cfg(test)]
    pub(super) fn age(&mut self, by: Duration) {
        let older = |at: &mut Instant| *at = at.checked_sub(by).expect("a clock that old");
        for failing in self.failed.values_mut() {
            older(&mut failing.since);
            older(&mut failing.last);
        }
        if let Some((at, _)) = self.listed.as_mut() {
            older(at);
        }
    }
}

/// The finished takes on `volume` clean-up will get to, oldest first, from
/// the last walk while it is fresh, else from a new one. Not one it keeps
/// failing on ([`KeptTakes::stuck_under`]).
fn kept_on(state: &Mutex<State>, volume: &str, drive: &impl RoomDrive) -> Vec<KeptTake> {
    let fresh = lock_or_recover(state)
        .kept
        .listed
        .as_ref()
        .filter(|(at, _)| at.elapsed() < REASK_EVERY)
        .map(|(_, takes)| Arc::clone(takes));
    let takes = fresh.unwrap_or_else(|| {
        let takes = Arc::new(drive.kept_takes());
        lock_or_recover(state).kept.listed = Some((Instant::now(), Arc::clone(&takes)));
        takes
    });
    let state = lock_or_recover(state);
    takes
        .iter()
        .filter(|t| t.volume == volume && !state.kept.stuck_under(&t.folder))
        .cloned()
        .collect()
}

/// `folder` is `block` or inside it, however the two are spelled.
fn is_under(folder: &Path, block: &Path) -> bool {
    let key = |p: &Path| PathBuf::from(folder_key(&p.to_string_lossy()));
    key(folder).starts_with(key(block))
}

/// A recorded take of this batch, by its block's folder, as the check that
/// couldn't fit the clip counted it.
pub(super) struct Counted {
    pub block: PathBuf,
    pub take: PendingTake,
}

/// The room a clip is short of.
pub(super) struct Wanted<'a> {
    pub volume: &'a str,
    pub bytes: u64,
}

/// Counts in `counted` what take clean-up would delete for `wanted`: this
/// batch's takes it left out, and other takes there, sized one by one until
/// they add up to it. Only for a policy that deletes when space is needed
/// (`CleanupPolicy::makes_room`).
pub(super) fn count_kept(
    state: &Mutex<State>,
    wanted: Wanted,
    counted: &mut Vec<Counted>,
    drive: &impl RoomDrive,
) {
    let mut others = 0u64;
    for kept in kept_on(state, wanted.volume, drive) {
        let own = counted
            .iter()
            .position(|c| is_under(&kept.folder, &c.block));
        if own.is_some_and(|i| counted[i].take.render_coming) || others >= wanted.bytes {
            continue;
        }
        let Some(bytes) = drive.deletion_bytes(&kept.folder) else {
            continue;
        };
        match own {
            Some(i) => counted[i].take = PendingTake::kept(counted[i].take.raw_bytes),
            None => {
                others = others.saturating_add(bytes);
                counted.push(Counted {
                    block: kept.folder,
                    take: PendingTake::kept(bytes),
                });
            }
        }
    }
}

#[cfg(test)]
#[path = "capture_room_kept_tests.rs"]
mod tests;
