//! Takes kept after their clip finished, as room a batch can still get
//! (#1489). With "Only when space is needed", a drive normally holds finished
//! takes, this batch's and older ones, and they go only when take clean-up is
//! asked. How long ago a take finished says nothing about that: a clip that
//! is short only while nobody asked must not count as one that can never fit.
//!
//! So a room check that finds a clip can't fit counts what clean-up would
//! delete there before it says so ([`count_kept`]). Clean-up takes the oldest
//! first and tries the same one again at the next ask, so once one has failed
//! for [`FAILED_GRACE`], no kept take on its drive counts: nothing behind it
//! is reached. That lasts only while it keeps failing in this hold
//! ([`KeptTakes::asked`], [`KeptTakes::start_hold`]).
//!
//! Finding those takes walks every Destinations folder, so one walk serves
//! every drive until clean-up may be asked again ([`REASK_EVERY`]), and it
//! runs with the state unlocked.

use super::State;
use super::room_check::RoomDrive;
use super::watch::{Asked, REASK_EVERY};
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
    since: Instant,
}

impl KeptTakes {
    /// A hold begins: a take that failed in an earlier one gets another
    /// chance, as what kept its files open may be gone.
    pub(super) fn start_hold(&mut self) {
        self.failed.clear();
    }

    /// Clean-up was asked for room on `volume`, and `made` is what came of it;
    /// returns it as the watch needs it. The takes it couldn't delete count as
    /// failing from the first time; one on that drive it deleted or no longer
    /// needed isn't failing any more. What failed on another drive stays
    /// noted, since this ask never tried it: else two drives with a take that
    /// can't be deleted would send the hold back and forth for good.
    pub(super) fn asked(&mut self, volume: &str, made: MadeRoom) -> Asked {
        let failed = match made {
            MadeRoom::Short(fall) => return Asked::Short(fall),
            MadeRoom::Nothing => return Asked::Other,
            MadeRoom::Deleted { failed } => failed,
        };
        let keys: Vec<String> = failed
            .iter()
            .map(|folder| folder_key(&folder.to_string_lossy()))
            .collect();
        self.failed
            .retain(|key, failing| failing.volume != volume || keys.contains(key));
        for key in keys {
            self.failed.entry(key).or_insert_with(|| Failing {
                volume: volume.to_string(),
                since: Instant::now(),
            });
        }
        Asked::Other
    }

    fn given_up_on(&self, folder: &Path) -> bool {
        self.failed
            .get(&folder_key(&folder.to_string_lossy()))
            .is_some_and(|failing| failing.since.elapsed() >= FAILED_GRACE)
    }

    /// Time passes: everything noted is `by` older.
    #[cfg(test)]
    pub(super) fn age(&mut self, by: Duration) {
        let older = |at: &mut Instant| *at = at.checked_sub(by).expect("a clock that old");
        self.failed.values_mut().for_each(|f| older(&mut f.since));
        if let Some((at, _)) = self.listed.as_mut() {
            older(at);
        }
    }
}

/// The finished takes on `volume` clean-up will get to, oldest first, from
/// the last walk while it is fresh, else from a new one. None while it keeps
/// failing on one there ([`FAILED_GRACE`]).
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
    let there: Vec<KeptTake> = takes
        .iter()
        .filter(|t| t.volume == volume)
        .cloned()
        .collect();
    let state = lock_or_recover(state);
    if there.iter().any(|t| state.kept.given_up_on(&t.folder)) {
        return vec![];
    }
    there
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
