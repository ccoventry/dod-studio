//! Draws the notices over the HUD: one line each, newest on top, under the
//! spectator view's top bar and centred, clear of the flags and the map at
//! the top left, the kill feed at the top right, the review's box further
//! down the left and the chat below it.
//!
//! In the engine's console font, on a dark box, as the review's box is. The
//! engine can't draw that text see-through, so a notice fades in two halves:
//! the text sinks into its box, then the box goes.

#![cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "the drawing is 32-bit only")
)]

use super::queue::SHOWN_MAX;

/// In front of each notice, in the review keys' amber: what is speaking, as
/// the console's `[DoD Studio]` says.
const TAG: &str = "DoD Studio  ";
/// Ends a notice that doesn't fit on one line.
const MORE: &str = "... (all of it is in the console)";
const PADDING: i32 = 4;
/// Between one notice's box and the next.
const GAP: i32 = 2;
/// Below the top bar's lower edge.
const BELOW_BAR: i32 = 6;
const BOX_ALPHA: f32 = 160.0;
/// How much of the screen's width a notice may take, box included.
const WIDTH_PERCENT: i32 = 60;

/// How bright the text is, 0..=1, and the box's alpha at `strength`.
fn fade(strength: f32) -> (f32, i32) {
    let text = (strength * 2.0 - 1.0).clamp(0.0, 1.0);
    let alpha = (strength * 2.0).clamp(0.0, 1.0) * BOX_ALPHA;
    (text, alpha as i32)
}

/// The top of the first notice's box on a screen `height` tall.
fn top(height: i32) -> i32 {
    crate::spectator_hud::bar_height(height) + BELOW_BAR
}

/// How tall a notice's box is, the gap under it included.
fn step(text_height: i32) -> i32 {
    text_height + 2 * PADDING + GAP
}

/// How many notices there is room for: all that may show at once, or, with
/// the review's box up, as many as end above it, one at least.
fn room(height: i32, text_height: i32, review: bool) -> usize {
    if !review {
        return SHOWN_MAX;
    }
    let free = crate::review_keys::box_top(height) - top(height);
    let fit = free / step(text_height).max(1);
    usize::try_from(fit).unwrap_or(0).clamp(1, SHOWN_MAX)
}

/// `text` as it is when it is at most `max` wide, else as many of its words
/// as fit with [`MORE`] after them.
fn fit(text: &str, max: i32, width: impl Fn(&str) -> i32) -> String {
    if width(text) <= max {
        return text.to_string();
    }
    let ends: Vec<usize> = text.match_indices(' ').map(|(at, _)| at).collect();
    let cut = |end: usize| format!("{}{MORE}", &text[..end]);
    let fitting = ends.partition_point(|&end| width(&cut(end)) <= max);
    cut(fitting.checked_sub(1).map_or(0, |at| ends[at]))
}

/// # Safety
///
/// On the engine's thread, inside `HUD_Redraw`.
#[cfg(target_arch = "x86")]
pub(super) unsafe fn draw(queue: &mut super::queue::Queue) {
    use std::ffi::CString;

    let Some(e) = crate::engine::engfuncs() else {
        return;
    };
    let Some((screen_width, screen_height)) = crate::engine::screen_size(e) else {
        return;
    };
    let size = |text: &str| {
        let (mut w, mut h) = (0, 0);
        if let Ok(text) = CString::new(text) {
            // Safety: the engine's own measure, of a NUL-terminated string.
            unsafe { (e.pfn_draw_console_string_len)(text.as_ptr(), &mut w, &mut h) };
        }
        (w, h)
    };
    let (tag_width, text_height) = size(TAG);
    let room = room(screen_height, text_height, crate::review::running());
    let max = screen_width * WIDTH_PERCENT / 100 - tag_width - 2 * PADDING;
    let mut y = top(screen_height);
    for line in queue.frame(std::time::Instant::now(), room) {
        let text = fit(&line.text, max, |text| size(text).0);
        let (bright, alpha) = fade(line.strength);
        let width = tag_width + size(&text).0 + 2 * PADDING;
        let x = (screen_width - width) / 2;
        let height = text_height + 2 * PADDING;
        // Safety: inside HUD_Redraw, with the engine's GL context current.
        unsafe { crate::deathmsg::fill_box([x, y, x + width, y + height], (0, 0, 0), alpha) };
        let mut left = x + PADDING;
        for (text, (r, g, b)) in [
            (TAG, crate::review_keys::AMBER),
            (text.as_str(), (1.0, 1.0, 1.0)),
        ] {
            let Ok(text) = CString::new(text) else {
                continue;
            };
            if bright > 0.0 {
                // Safety: the engine's own calls, inside HUD_Redraw.
                left = unsafe {
                    (e.pfn_draw_set_text_color)(r * bright, g * bright, b * bright);
                    (e.pfn_draw_console_string)(left, y + PADDING, text.as_ptr())
                };
            }
        }
        y += step(text_height);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ten pixels a character.
    fn width(text: &str) -> i32 {
        text.chars().count() as i32 * 10
    }

    #[test]
    fn a_notice_that_fits_is_left_as_it_is() {
        assert_eq!(fit("one two", 70, width), "one two");
    }

    #[test]
    fn a_long_notice_is_cut_between_words_and_says_where_the_rest_is() {
        let text = "one two three four five six seven eight nine ten eleven twelve";
        for max in [450, 500, 600] {
            let cut = fit(text, max, width);
            assert!(width(&cut) <= max, "{cut}");
            let kept = cut.strip_suffix(MORE).expect("it says where the rest is");
            let rest = text.strip_prefix(kept).expect("the text's own start");
            assert!(rest.starts_with(' '), "cut inside a word: {cut}");
            let more = rest[1..].split(' ').next().unwrap();
            assert!(width(&format!("{kept} {more}{MORE}")) > max, "{cut}");
        }
    }

    /// A screen too narrow for a word still says where to look.
    #[test]
    fn a_notice_with_no_room_for_a_word_names_the_console() {
        assert_eq!(fit("caf\u{e9} b", 10, width), MORE);
        assert_eq!(fit("one-long-word-and-no-space", 100, width), MORE);
    }

    #[test]
    fn the_text_goes_before_its_box() {
        assert_eq!(fade(1.0), (1.0, 160));
        assert_eq!(fade(0.75), (0.5, 160));
        assert_eq!(fade(0.5), (0.0, 160));
        assert_eq!(fade(0.25), (0.0, 80));
        assert_eq!(fade(0.0), (0.0, 0));
    }

    #[test]
    fn the_notices_stay_above_the_middle_of_the_screen() {
        for (height, text) in [(480, 14), (720, 16), (1080, 18), (1440, 20), (2160, 24)] {
            let bottom = top(height) + SHOWN_MAX as i32 * step(text);
            assert!(bottom < height * 2 / 5, "{height}: {bottom}");
        }
    }

    #[test]
    fn a_running_review_leaves_room_for_what_ends_above_its_box() {
        for (height, text) in [(720, 14), (1080, 14), (1440, 14), (2160, 24)] {
            let lines = room(height, text, true) as i32;
            let bottom = top(height) + lines * step(text);
            assert!(
                lines == 1 || bottom <= crate::review_keys::box_top(height),
                "{height}"
            );
            assert_eq!(room(height, text, false), SHOWN_MAX);
        }
        assert!(room(2160, 24, true) > 1);
    }
}
