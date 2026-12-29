//! Where the window's parts go (#899): the playback controls along the top,
//! the tabs in the middle and the console along the bottom, all three always
//! in view. The tabs keep the height they need; what the window has past that
//! is shared between them and the console's history, by a grip the player
//! drags. No game in it.

use super::tab_fit::Rect;

/// The console history's part of the height to share, in thousandths, until
/// the player drags the grip.
pub(super) const DEFAULT_SHARE: i32 = 500;
/// A history shorter than this, about one line, folds away: the console is
/// its input line alone.
const FOLDED_BELOW: i32 = 20;

/// How tall each part is laid out, at the window's scale now.
#[derive(Clone, Copy)]
pub(super) struct Heights {
    pub playback: i32,
    /// The tabs, at their smallest.
    pub tabs: i32,
    pub grip: i32,
    /// The console without its history: the input line's row.
    pub console: i32,
    pub help: i32,
    /// The gap round the parts.
    pub margin: i32,
}

impl Heights {
    /// What the window's client area needs with the console folded.
    pub(super) fn needed(&self) -> i32 {
        self.playback + self.tabs + self.grip + self.console + self.help + 2 * self.margin
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Regions {
    pub playback: Rect,
    pub tabs: Rect,
    pub grip: Rect,
    pub console: Rect,
    pub help: Rect,
    /// How tall the console's history is, 0 when folded.
    pub history: i32,
    /// The height the tabs and the history share.
    pub spare: i32,
}

/// The parts of a client area `client`, with `share` thousandths of the spare
/// height the console history's. With too little height for them all, the
/// tabs give.
pub(super) fn regions(client: Rect, tall: Heights, share: i32) -> Regions {
    let (left, top, wide, high) = client;
    let spare = (high - tall.needed()).max(0);
    let history = (i64::from(spare) * i64::from(share.clamp(0, 1000)) / 1000) as i32;
    let history = if history < FOLDED_BELOW { 0 } else { history };
    let (x, w) = (left + tall.margin, (wide - 2 * tall.margin).max(1));
    let tabs_tall = (high - tall.needed() + tall.tabs - history).max(1);

    let playback = (x, top + tall.margin, w, tall.playback);
    let tabs = (x, playback.1 + playback.3, w, tabs_tall);
    let grip = (x, tabs.1 + tabs.3, w, tall.grip);
    let console = (x, grip.1 + grip.3, w, tall.console + history);
    let help = (
        x + 2,
        console.1 + console.3 + 2,
        (w - 4).max(1),
        (tall.help - 2).max(1),
    );
    Regions {
        playback,
        tabs,
        grip,
        console,
        help,
        history,
        spare,
    }
}

/// The grip's button in the middle of its row.
pub(super) fn grip_bounds(row: Rect, wide: i32) -> Rect {
    let w = wide.min(row.2);
    (row.0 + (row.2 - w) / 2, row.1 + 1, w, (row.3 - 2).max(1))
}

/// The share that makes the history `history` tall, of `spare` to share.
fn share_of(history: i32, spare: i32) -> i32 {
    // Rounded up, so the history never comes back a pixel shorter than the
    // mouse is.
    let history = i64::from(history.clamp(0, spare));
    ((history * 1000 + i64::from(spare) - 1) / i64::from(spare)) as i32
}

/// The mouse has to move this far for a press on the grip to be a drag.
const DRAG_FROM: i32 = 3;

/// The share after the grip, pressed with the history `history` tall, was
/// moved down by `down` pixels. `None` leaves it as it is: a press that isn't
/// a drag, or a window with nothing to share.
pub(super) fn dragged(history: i32, down: i32, spare: i32, dragging: bool) -> Option<i32> {
    (spare > 0 && (dragging || down.abs() >= DRAG_FROM)).then(|| share_of(history - down, spare))
}

/// Where the console's type-ahead list starts, for an input line at `entry`
/// (top, height) on screen: under it, or over it when it would pass the
/// bottom of the screen, as the console is along the bottom of the window.
pub(super) fn list_top(entry: (i32, i32), list_tall: i32, screen_tall: i32) -> i32 {
    let under = entry.0 + entry.1;
    if under + list_tall > screen_tall && entry.0 - list_tall >= 0 {
        entry.0 - list_tall
    } else {
        under
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TALL: Heights = Heights {
        playback: 116,
        tabs: 240,
        grip: 10,
        console: 32,
        help: 24,
        margin: 4,
    };

    #[test]
    fn the_parts_follow_each_other_and_fill_the_window() {
        for high in [TALL.needed(), 520, 700, 1300] {
            for share in [0, 300, DEFAULT_SHARE, 1000] {
                let r = regions((2, 28, 556, high), TALL, share);
                assert_eq!(r.playback, (6, 32, 548, 116));
                assert_eq!(r.tabs.1, r.playback.1 + r.playback.3);
                assert_eq!(r.grip.1, r.tabs.1 + r.tabs.3);
                assert_eq!(r.console.1, r.grip.1 + r.grip.3);
                assert_eq!(r.console.3, TALL.console + r.history);
                assert_eq!(r.help.1 + r.help.3 + TALL.margin, 28 + high);
                assert!(r.tabs.3 >= TALL.tabs, "{high} {share}: {}", r.tabs.3);
            }
        }
    }

    #[test]
    fn the_smallest_window_folds_the_console_to_its_input_line() {
        let r = regions((0, 0, 556, TALL.needed()), TALL, 1000);
        assert_eq!((r.history, r.console.3), (0, TALL.console));
        // Less than a line of history isn't worth its height.
        let r = regions((0, 0, 556, TALL.needed() + 30), TALL, DEFAULT_SHARE);
        assert_eq!((r.history, r.tabs.3), (0, TALL.tabs + 30));
    }

    #[test]
    fn a_window_too_small_takes_it_from_the_tabs_and_never_inverts() {
        let r = regions((0, 0, 556, TALL.needed() - 100), TALL, DEFAULT_SHARE);
        assert_eq!((r.tabs.3, r.history), (TALL.tabs - 100, 0));
        let r = regions((0, 0, 3, 3), TALL, DEFAULT_SHARE);
        for part in [r.playback, r.tabs, r.grip, r.console, r.help] {
            assert!(part.2 >= 1 && part.3 >= 1);
        }
    }

    #[test]
    fn dragging_the_grip_gives_the_history_the_height_dragged_to() {
        let client = (0, 0, 556, TALL.needed() + 333);
        for history in [0, 20, 100, 333] {
            let r = regions(client, TALL, share_of(history, 333));
            assert_eq!(r.history, history);
        }
        // Past either end stops there.
        assert_eq!(share_of(900, 333), 1000);
        assert_eq!(share_of(-5, 333), 0);
    }

    #[test]
    fn a_press_on_the_grip_is_a_drag_once_the_mouse_moves() {
        for down in [-2, 0, 2] {
            assert_eq!(dragged(100, down, 333, false), None);
        }
        assert_eq!(dragged(100, 3, 333, false), Some(share_of(97, 333)));
        assert_eq!(dragged(100, -40, 333, false), Some(share_of(140, 333)));
        // Back to where it was pressed, still the same drag.
        assert_eq!(dragged(100, 0, 333, true), Some(share_of(100, 333)));
        // The smallest window has nothing to share.
        assert_eq!(dragged(0, -40, 0, true), None);
    }

    #[test]
    fn the_suggestions_open_upwards_at_the_bottom_of_the_screen() {
        assert_eq!(list_top((500, 24), 120, 720), 524);
        assert_eq!(list_top((680, 24), 120, 720), 560);
        // No room above either: under it, as the console does.
        assert_eq!(list_top((60, 24), 700, 720), 84);
    }

    #[test]
    fn the_grip_sits_in_the_middle_of_its_row() {
        assert_eq!(grip_bounds((6, 400, 548, 10), 60), (250, 401, 60, 8));
        assert_eq!(grip_bounds((0, 0, 40, 10), 60).2, 40);
    }
}
