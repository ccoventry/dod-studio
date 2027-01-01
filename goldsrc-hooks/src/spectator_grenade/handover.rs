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

/// Free Look's own spot, kept while a grenade has the view: the engine flies
/// that camera on from `simorg`, which the grenade's view writes.
pub struct Lent(Option<(u64, V)>);

impl Lent {
    pub const NONE: Self = Self(None);

    /// Keeps `spot`, in this play of a demo.
    pub fn keep(&mut self, play: u64, spot: V) {
        self.0 = Some((play, spot));
    }

    /// The spot to go back to, once, in the same play.
    pub fn give_back(&mut self, play: u64) -> Option<V> {
        self.0
            .take()
            .filter(|(of, _)| *of == play)
            .map(|(_, spot)| spot)
    }
}

/// Whether `entity` is left out of the frame: the grenade the view is inside
/// (`inside`), or, when the view is its player's after all, the in-eye player
/// let through for it (`hide_again`). Both are known only once the view is
/// worked out, after `HUD_AddEntity` has answered for the entity.
pub fn left_out(entity: i32, away: bool, inside: i32, hide_again: i32) -> bool {
    entity == if away { inside } else { hide_again }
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
        assert!(left_out(210, true, 210, -1), "the view is inside it");
        assert!(!left_out(5, true, 210, 5), "drawn while the view is away");
        // Let through before the view turned out to be theirs again.
        assert!(left_out(5, false, 210, 5));
        assert!(!left_out(210, false, 210, 5), "drawn in an ordinary frame");
        assert!(!left_out(6, false, -1, -1));
    }

    #[test]
    fn free_look_gets_its_spot_back_once_and_in_the_same_play() {
        let mut lent = Lent::NONE;
        assert_eq!(lent.give_back(1), None);
        lent.keep(1, [1.0, 2.0, 3.0]);
        assert_eq!(lent.give_back(1), Some([1.0, 2.0, 3.0]));
        assert_eq!(lent.give_back(1), None);
        lent.keep(1, [1.0, 2.0, 3.0]);
        assert_eq!(lent.give_back(2), None, "another demo");
    }
}
