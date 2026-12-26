//! How far each player walked while alive and in the demo's snapshots (#448).
//!
//! A running sum kept while `position`'s entity replay goes through the demo:
//! at each stored snapshot every player entity is compared with its previous
//! sighting, and the step counts when it is short enough to be a walk and
//! close enough in time. No track is stored. The sum is held per client slot
//! and handed to the slot's `Player` before the slot changes hands, so a
//! leaver's walk is theirs. The recorder of a POV demo has no origin on its
//! own entity; its walk comes from `svc_clientdata` (see `position`).

use crate::{AnalyzerState, position::distance};
use std::time::Duration;

/// Two sightings of a player further apart than this are not one walk: the
/// player was out of the snapshot (a POV demo's enemy leaving view) or the
/// demo paused between them.
const TRAVEL_MAX_GAP: Duration = Duration::from_millis(250);

/// A step longer than this is a teleport, not a walk: a respawn, or a player
/// re-entering the snapshot elsewhere. Full sprint is about 3 units per 11
/// ms and a fall about 66 per 33 ms; the largest steps measured were
/// respawns of thousands (`docs/position_data_in_demos.md`).
const TRAVEL_MAX_STEP: f32 = 100.0;

/// How far one player moved while alive and in the snapshot (#448).
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Travel {
    /// Straight-line steps between consecutive sightings, summed, in world
    /// units (one unit is about an inch).
    pub distance: f32,
    /// How long the player was followed, in seconds: the time the steps
    /// cover, so a standing player counts and an unseen one does not. On a
    /// POV demo an enemy is followed only while the recorder could see them.
    pub seconds: f32,
}

impl Travel {
    /// The distance in metres, taking one world unit as an inch like the kill
    /// distances do (`METRES_PER_UNIT` in `studio/src/kill_distance.js`).
    pub fn metres(&self) -> f32 {
        self.distance * 0.0254
    }
}

/// What `Walks` keeps per entity index to build a `Travel`.
#[derive(Clone, Copy, Debug, Default)]
struct Walk {
    /// Where and when the player was last sighted, while that is still
    /// one walk.
    last: Option<([f32; 3], Duration)>,
    /// Dead players do not walk: a body keeps its entity for a while.
    dead: bool,
    /// Not yet handed to the `Player` in this slot.
    travel: Travel,
}

/// Every player entity's walk, by entity index (0 unused). Working state of
/// `PositionTracker`; never serialized.
#[derive(Clone, Debug, Default)]
pub(crate) struct Walks(Vec<Walk>);

impl Walks {
    /// One walk per entity 1..=`max_players`.
    pub(crate) fn new(max_players: u8) -> Self {
        Self(vec![Walk::default(); usize::from(max_players.max(1)) + 1])
    }

    /// The player entity `index` stands at `origin` at demo time `now`.
    pub(crate) fn sighted(&mut self, index: u16, origin: [f32; 3], now: Duration) {
        let Some(walk) = self.0.get_mut(usize::from(index)) else {
            return;
        };
        if walk.dead {
            walk.last = None;
            return;
        }
        if let Some((from, then)) = walk.last {
            match now.checked_sub(then) {
                // The same moment twice (a packet and a clientdata message).
                Some(dt) if dt.is_zero() => return,
                Some(dt) if dt <= TRAVEL_MAX_GAP => {
                    let step = distance(from, origin);
                    if step <= TRAVEL_MAX_STEP {
                        walk.travel.distance += step;
                        walk.travel.seconds += dt.as_secs_f32();
                    }
                }
                _ => {}
            }
        }
        walk.last = Some((origin, now));
    }

    /// A death (`dead`) or a spawn: the next sighting starts a new walk.
    pub(crate) fn restart(&mut self, index: u16, dead: bool) {
        if let Some(walk) = self.0.get_mut(usize::from(index)) {
            walk.dead = dead;
            walk.last = None;
        }
    }

    /// Forgets every walk so far, dead or not (the match went live).
    pub(crate) fn clear_travel(&mut self) {
        for walk in &mut self.0 {
            walk.travel = Travel::default();
            walk.last = None;
        }
    }

    /// Takes what client slot `slot` walked since the last time.
    fn take(&mut self, slot: u8) -> Travel {
        self.0
            .get_mut(usize::from(slot) + 1)
            .map(|walk| std::mem::take(&mut walk.travel))
            .unwrap_or_default()
    }

    fn slots(&self) -> usize {
        self.0.len().saturating_sub(1)
    }
}

/// Hands the distance walked in a client slot to the player there now. Called
/// before the slot can change hands, and at the end. What nobody in the slot
/// owns (steps seen before its first player's userinfo: 1-2 s on the demos
/// measured) is dropped.
pub(crate) fn settle(state: &mut AnalyzerState, slot: u8) {
    let travel = state.positions.walks.take(slot);
    if travel == Travel::default() {
        return;
    }
    if let Some(player) = state.find_player_by_client_index_mut(slot) {
        player.travel.distance += travel.distance;
        player.travel.seconds += travel.seconds;
    }
}

/// [`settle`] for every slot.
pub(crate) fn settle_all(state: &mut AnalyzerState) {
    for slot in 0..state.positions.walks.slots() {
        settle(state, slot as u8);
    }
}

/// Starts every player's distance walked over: the match went live, and the
/// warm-up is not part of it, as with kills and lifespans.
pub(crate) fn clear_all(state: &mut AnalyzerState) {
    state.positions.walks.clear_travel();
    for player in &mut state.players {
        player.travel = Travel::default();
    }
}

#[cfg(test)]
#[path = "travel_tests.rs"]
pub(crate) mod tests;
