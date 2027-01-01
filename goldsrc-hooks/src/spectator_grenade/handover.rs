//! Taking the view from the game for a grenade, and giving it back, each on a
//! frame the game has got ready for it.
//!
//! By the time a frame's view is worked out the client has already chosen
//! that frame's zoom and which players are in it, for the player watched. So
//! a ride starts one frame after it has a place to be, with the zoom gone and
//! the watched player drawn, and one that ends while anyone is zoomed keeps
//! its last view for the frame a zoom needs to come back.

use super::ride::V;

/// A place, and the pitch and yaw looked from there.
pub type Look = (V, [f32; 2]);

pub struct Handover {
    wanted: bool,
    shown: Option<Look>,
}

impl Handover {
    pub const NONE: Self = Self {
        wanted: false,
        shown: None,
    };

    /// The view to draw this frame, or `None` for the game's own, when the
    /// ride has `ride`. `zoom_back` when a zoom has just been put back.
    pub fn next(&mut self, ride: Option<Look>, zoom_back: bool) -> Option<Look> {
        let wanted_before = std::mem::replace(&mut self.wanted, ride.is_some());
        let shown = self.shown.take();
        let show = match ride {
            Some(look) => wanted_before.then_some(look),
            None => return shown.filter(|_| zoom_back),
        };
        self.shown = show;
        show
    }

    /// Whether the next frame is to be got ready for a grenade's view.
    pub fn wanted(&self) -> bool {
        self.wanted
    }
}

/// The game's own `simorg`, which a grenade's view writes over, kept while it
/// has the view. First person writes it anew on every frame. Free Look flies
/// on from it, and a chase camera leaves it as it is, where the engine then
/// picks the players to draw from (`spectator_chase_pvs`, when it is off).
pub struct Lent {
    /// The game's last own one, and the play of a demo it was in.
    spot: Option<(u64, V)>,
    /// What the last frame on a grenade wrote.
    ours: Option<V>,
}

impl Lent {
    pub const NONE: Self = Self {
        spot: None,
        ours: None,
    };

    /// A frame on a grenade comes with `simorg` and writes `at`.
    pub fn write(&mut self, play: u64, simorg: V, roaming: bool, at: V) {
        let game_wrote_it = match self.ours.replace(at) {
            None => true,
            // Free Look has flown on from ours.
            Some(ours) => !roaming && simorg != ours,
        };
        if game_wrote_it {
            self.spot = Some((play, simorg));
        }
    }

    /// The spot to go back to on the first frame after, in the same play, when
    /// that frame's `simorg` still comes from ours.
    pub fn give_back(&mut self, play: u64, simorg: V, roaming: bool) -> Option<V> {
        let ours = self.ours.take();
        self.spot
            .take()
            .filter(|(of, _)| *of == play && (roaming || ours == Some(simorg)))
            .map(|(_, spot)| spot)
    }
}

/// Whether `entity` is left out of the frame: the grenade the view is inside
/// (`inside`), or, when the view is its player's after all, the in-eye player
/// let through for it (`hide_again`). Both are known only once the view is
/// worked out, after `HUD_AddEntity` has answered for the entity. The gun in
/// first person has its player's number but is no player (`is_player`), and
/// stays.
///
/// `viewer` is the player in the viewer's own slot, as a POV demo played as
/// HLTV can have one: they are drawn where the view is, in front of it.
pub fn left_out(
    (entity, is_player): (i32, bool),
    away: bool,
    inside: i32,
    hide_again: i32,
    viewer: Option<i32>,
) -> bool {
    if away {
        entity == inside || viewer == Some(entity)
    } else {
        is_player && entity == hide_again
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Option<Look> = Some(([1.0, 2.0, 3.0], [4.0, 5.0]));
    const B: Option<Look> = Some(([6.0, 7.0, 8.0], [9.0, 10.0]));

    #[test]
    fn a_ride_starts_a_frame_late_and_ends_at_once() {
        let mut handover = Handover::NONE;
        assert_eq!(handover.next(None, false), None);
        assert_eq!(handover.next(A, false), None);
        assert!(handover.wanted(), "the next frame is the grenade's");
        assert_eq!(handover.next(B, false), B);
        assert_eq!(handover.next(None, false), None);
        assert!(!handover.wanted());
        // Off and on again: another start.
        assert_eq!(handover.next(A, false), None);
        assert_eq!(handover.next(B, false), B);
    }

    #[test]
    fn a_zoom_coming_back_keeps_the_last_view_for_one_frame() {
        let mut handover = Handover::NONE;
        handover.next(A, false);
        handover.next(A, false);
        assert_eq!(handover.next(None, true), A);
        assert!(!handover.wanted(), "the next frame is the player's");
        assert_eq!(handover.next(None, false), None);
        // A ride that never showed has no view to keep.
        handover.next(A, false);
        assert_eq!(handover.next(None, true), None);
    }

    #[test]
    fn the_grenade_goes_with_the_view_and_the_watched_player_with_their_own() {
        let player = |n, away, hide_again| left_out((n, true), away, 210, hide_again, Some(13));
        let thing = |n, away, hide_again| left_out((n, false), away, 210, hide_again, Some(13));
        assert!(thing(210, true, -1), "the view is inside it");
        assert!(!player(5, true, 5), "drawn while the view is away");
        // Let through before the view turned out to be theirs again.
        assert!(player(5, false, 5));
        assert!(!thing(5, false, 5), "the gun in their hands");
        assert!(!thing(210, false, 5), "drawn in an ordinary frame");
        assert!(!player(6, false, -1));
        // In the viewer's slot, with what they carry.
        assert!(player(13, true, -1) && thing(13, true, -1));
        assert!(!player(13, false, -1), "as the game has it");
    }

    const SPOT: V = [1.0, 2.0, 3.0];
    const THERE: V = [500.0, 0.0, 0.0];

    #[test]
    fn free_look_gets_its_spot_back_once_and_in_the_same_play() {
        let mut lent = Lent::NONE;
        assert_eq!(lent.give_back(1, THERE, true), None);
        lent.write(1, SPOT, true, THERE);
        // Keys held meanwhile fly it on from the grenade.
        lent.write(1, [510.0, 0.0, 0.0], true, THERE);
        assert_eq!(lent.give_back(1, [505.0, 0.0, 0.0], true), Some(SPOT));
        assert_eq!(lent.give_back(1, THERE, true), None);
        lent.write(1, SPOT, true, THERE);
        assert_eq!(lent.give_back(2, THERE, true), None, "another demo");
    }

    #[test]
    fn free_look_chosen_during_a_ride_goes_to_where_the_player_was() {
        let mut lent = Lent::NONE;
        lent.write(1, [9.0; 3], false, THERE);
        lent.write(1, SPOT, false, THERE);
        lent.write(1, THERE, true, THERE);
        assert_eq!(lent.give_back(1, THERE, true), Some(SPOT));
    }

    #[test]
    fn a_chase_camera_gets_it_back_only_when_nothing_else_wrote_it() {
        let mut lent = Lent::NONE;
        lent.write(1, SPOT, false, THERE);
        lent.write(1, THERE, false, [600.0, 0.0, 0.0]);
        assert_eq!(lent.give_back(1, [600.0, 0.0, 0.0], false), Some(SPOT));
        // First person, or `spectator_chase_pvs`, has written its own.
        lent.write(1, SPOT, false, THERE);
        assert_eq!(lent.give_back(1, [7.0; 3], false), None);
    }
}
