//! The review's kill range and note form (#1139): while a review highlight
//! plays or waits at its end, E (or `ds_demo_review form`) opens a small form
//! over the demo, with the menu closed: the kill range's first and last kill
//! and a one-line note, as Highlight Details has them. Tab moves between the
//! boxes, Enter saves, Esc cancels (and the menu the engine brings up on that
//! same Esc goes away again). The keyboard is enough: the form takes
//! the keys while it shows, so typing a Y or an N in it never answers.
//! Its boxes and buttons take clicks too, on both builds (#1311).
//!
//! This file holds what the form shows, what it saved and the rules for the
//! typed range; `studio_panel`'s `review_form` builds and drives the vgui2
//! window, and `review` applies a save to the highlight and sends it to
//! DoD Studio.
//!
//! ## Threads
//!
//! Everything here runs on the engine's thread: the review's poll asks for
//! the form, the panel's poll opens it, and vgui2 calls the form's key and
//! button handlers from the engine's input. The atomics and the lock only
//! hand values between those calls; what is asked every frame is an atomic
//! load (CLAUDE.md's rule for per-frame code).

#![cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "the window is 32-bit only")
)]

use lock_recover::write_or_recover;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{OnceLock, RwLock};
use std::time::{Duration, Instant};

/// What the form shows for one highlight.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FormView {
    /// Studio's key for the highlight: a save for another one is dropped.
    pub key: String,
    /// "Demo 3 of 10, highlight 2 of 5 | m00cat | 4 kills" ([`title`]).
    pub title: String,
    /// The kill range, from 1.
    pub from: usize,
    pub to: usize,
    /// How many kills the highlight has.
    pub kills: usize,
    pub note: String,
}

/// What Enter saved: the kill range (already checked against the kills) and
/// the note, for the highlight `key`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Saved {
    pub key: String,
    pub from: usize,
    pub to: usize,
    pub note: String,
}

/// Set by the review when E is pressed; the panel's next poll opens the form.
static OPEN_REQUESTED: AtomicBool = AtomicBool::new(false);
/// Whether the form shows now, set by the panel as it shows and hides it.
static SHOWN: AtomicBool = AtomicBool::new(false);
/// A save waiting for the review's next poll, and whether there is one.
static SAVED: RwLock<Option<Saved>> = RwLock::new(None);
static HAS_SAVED: AtomicBool = AtomicBool::new(false);

/// Asks for the form over the playing demo, on the next frame.
pub(crate) fn request_open() {
    OPEN_REQUESTED.store(true, Ordering::Release);
}

/// Whether the form was asked for since the last call.
pub(crate) fn take_open_request() -> bool {
    OPEN_REQUESTED.swap(false, Ordering::AcqRel)
}

/// Notes whether the form shows: while it does, the answer keys do nothing.
pub(crate) fn set_shown(shown: bool) {
    SHOWN.store(shown, Ordering::Release);
}

/// Whether the form shows now.
pub(crate) fn is_shown() -> bool {
    SHOWN.load(Ordering::Acquire)
}

/// Whether the demo was playing (in the player and read) at the last look
/// while the form showed.
static DEMO_WAS_PLAYING: AtomicBool = AtomicBool::new(false);

/// Notes whether the demo plays as the form opens.
pub(crate) fn note_demo_at_open(playing: bool) {
    DEMO_WAS_PLAYING.store(playing, Ordering::Release);
}

/// Whether a demo load ended the clip the form is for, with the demo
/// playing now or not: it played at the last look and doesn't now. A demo
/// loaded by hand mid-review (when the review's lock couldn't wrap
/// `viewdemo`) keeps the review on the same highlight, so the highlight check
/// alone leaves the form up over another demo. A form opened while its demo
/// still loads stays up until it has played.
pub(crate) fn demo_load_ended(playing_now: bool) -> bool {
    load_ended(
        DEMO_WAS_PLAYING.swap(playing_now, Ordering::AcqRel),
        playing_now,
    )
}

fn load_ended(was_playing: bool, playing_now: bool) -> bool {
    was_playing && !playing_now
}

/// How long after the form's Esc a menu coming up is Esc's doing. The engine
/// brings the menu up on the same Esc that cancels the form (seen live on
/// PRE), within a frame or two.
const ESC_MENU_WINDOW: Duration = Duration::from_millis(500);

/// When Esc last closed the form, as milliseconds since [`EPOCH`] plus one;
/// 0 for never. An atomic, since [`menu_is_from_esc`] is asked every frame
/// (CLAUDE.md: no blocking locks per frame).
static ESC_AT: AtomicU64 = AtomicU64::new(0);
static EPOCH: OnceLock<Instant> = OnceLock::new();

fn millis_now() -> u64 {
    let epoch = *EPOCH.get_or_init(Instant::now);
    u64::try_from(epoch.elapsed().as_millis()).unwrap_or(u64::MAX - 1)
}

/// Notes that Esc closed the form: the menu the same Esc brings up is put
/// away again, and doesn't open the Review tab.
pub(crate) fn note_esc() {
    ESC_AT.store(millis_now() + 1, Ordering::Release);
}

/// Whether Esc closed the form just now, so a menu coming up is its doing.
pub(crate) fn menu_is_from_esc() -> bool {
    match ESC_AT.load(Ordering::Acquire) {
        0 => false,
        at => millis_now().saturating_sub(at - 1) < ESC_MENU_WINDOW.as_millis() as u64,
    }
}

/// Hands a save to the review's next poll; a second save before it replaces
/// the first.
pub(crate) fn save(saved: Saved) {
    *write_or_recover(&SAVED) = Some(saved);
    HAS_SAVED.store(true, Ordering::Release);
}

/// The save since the last call, if any. Asked every frame: an atomic load
/// until there is one.
pub(crate) fn take_saved() -> Option<Saved> {
    if !HAS_SAVED.swap(false, Ordering::AcqRel) {
        return None;
    }
    write_or_recover(&SAVED).take()
}

/// The kill range typed in the From and To boxes, for a highlight with
/// `kills` kills whose range is `current` now. An empty box keeps its end of
/// the range; two ends typed the wrong way round are swapped. `Err` says what
/// to type instead, for the form to show while it stays open.
pub(crate) fn typed_range(
    from: &str,
    to: &str,
    current: (usize, usize),
    kills: usize,
) -> Result<(usize, usize), String> {
    let kill = |text: &str, keep: usize| -> Result<usize, String> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(keep);
        }
        text.parse::<usize>()
            .ok()
            .filter(|n| (1..=kills).contains(n))
            .ok_or_else(|| range_hint(kills))
    };
    let (a, b) = (kill(from, current.0)?, kill(to, current.1)?);
    Ok((a.min(b), a.max(b)))
}

/// What a kill number must be, said when one isn't.
fn range_hint(kills: usize) -> String {
    match kills {
        1 => "This highlight has one kill: type 1.".to_string(),
        n => format!("Type a kill from 1 to {n}."),
    }
}

/// The line under the boxes: how to use the form.
pub(crate) const KEYS_HINT: &str = "Tab next box   Enter save   Esc cancel";

/// "of 4 kills" beside the To box.
pub(crate) fn kill_count_text(kills: usize) -> String {
    match kills {
        1 => "of 1 kill".to_string(),
        n => format!("of {n} kills"),
    }
}

/// The screen height the layout files' sizes are drawn for, and the base a
/// GameUI that scales its font with the screen ships with: at and below it the
/// font is the size the layouts are made for. Its list rows are 22 px there, as
/// on the pre-Anniversary build, and 44 px at 1440 (#781). Its text box font is
/// taller than the pre-Anniversary one even there (24 px against 16 px,
/// measured for #1311), which [`fit_boxes`] makes room for.
const LAYOUT_SCREEN_TALL: i32 = 720;

/// How much bigger to make a window than its layout file says, as a fraction,
/// on a build whose font grows with the screen: by as much as the font, so the
/// text fits its boxes (the form drew its text past them at 1440 lines), and
/// never smaller. The font grows by the screen's height over `base`, the
/// scheme's; `None`, or one no scheme would have, counts as the shipped one.
pub(crate) fn layout_scale(screen_tall: i32, base: Option<i32>) -> (i32, i32) {
    let base = base
        .filter(|base| (240..=20_000).contains(base))
        .unwrap_or(LAYOUT_SCREEN_TALL);
    if screen_tall > base {
        (screen_tall, base)
    } else {
        (1, 1)
    }
}

/// A panel's place and size, `(x, y, wide, tall)`.
pub(crate) type Rect = (i32, i32, i32, i32);

/// A panel's place and size at `scale`.
pub(crate) fn scaled_rect((x, y, wide, tall): Rect, (num, den): (i32, i32)) -> Rect {
    let s = |v: i32| v.saturating_mul(num) / den.max(1);
    (s(x), s(y), s(wide), s(tall))
}

/// How much taller than its font a text box is made. A vgui2 `TextEntry`
/// shows `tall / (font tall + 1)` lines, and one that shows none reads past
/// its line-break list on a click: on the Anniversary build, whose font is as
/// tall as the layout file's boxes (24 px at 720 lines), that put up GameUI's
/// "Assertion failed" dialogs (#1311). A few pixels more than the one needed
/// keeps the text off the box's edges.
pub(crate) const BOX_SPARE_PX: i32 = 4;

/// One control of the form as laid out: its place and size and, for a text
/// box whose font is known, the font's height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct LaidOutControl {
    pub rect: Rect,
    pub font_tall: Option<i32>,
}

/// Where [`fit_boxes`] puts the form's controls.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Fit {
    /// Each control's new place and size, in the order they were given.
    pub placed: Vec<Rect>,
    /// How much taller the form gets.
    pub form_grow: i32,
}

/// A row of the form that grows to fit a box's font.
struct GrowingRow {
    top: i32,
    /// Its bottom before growing: controls starting at or below it move down.
    bottom: i32,
    grow: i32,
}

/// The form's controls placed so each text box is [`BOX_SPARE_PX`] taller
/// than its font (#1311). A row holding a box too short for its font grows by
/// what that box lacks, every control starting on that row with it, and
/// everything below the row moves down as much. Controls with no known font
/// are moved, never grown for themselves; once every box fits, nothing
/// changes.
pub(crate) fn fit_boxes(controls: &[LaidOutControl]) -> Fit {
    let mut rows: Vec<GrowingRow> = Vec::new();
    for control in controls {
        let (_, top, _, tall) = control.rect;
        let Some(font_tall) = control.font_tall.filter(|f| *f > 0) else {
            continue;
        };
        let grow = font_tall + BOX_SPARE_PX - tall;
        if grow <= 0 {
            continue;
        }
        match rows.iter_mut().find(|row| row.top == top) {
            Some(row) => {
                row.bottom = row.bottom.max(top + tall);
                row.grow = row.grow.max(grow);
            }
            None => rows.push(GrowingRow {
                top,
                bottom: top + tall,
                grow,
            }),
        }
    }
    let placed = controls
        .iter()
        .map(|control| {
            let (x, y, wide, tall) = control.rect;
            let grow: i32 = rows.iter().filter(|r| r.top == y).map(|r| r.grow).sum();
            let down: i32 = rows.iter().filter(|r| y >= r.bottom).map(|r| r.grow).sum();
            (x, y + down, wide, tall + grow)
        })
        .collect();
    Fit {
        placed,
        form_grow: rows.iter().map(|r| r.grow).sum(),
    }
}

/// What the hook found where the layout names a text box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum BoxFont {
    /// No control by that name (a user's own layout).
    Missing,
    /// A control that isn't a plain vgui2 `TextEntry`, whose font the hook
    /// can't read.
    NotTextEntry,
    /// A `TextEntry` whose first layout hasn't given it a font yet.
    NotKnownYet,
    /// A `TextEntry`'s font height.
    Tall(i32),
}

impl BoxFont {
    /// The font's height, when known.
    pub(crate) fn tall(self) -> Option<i32> {
        match self {
            BoxFont::Tall(tall) => Some(tall),
            _ => None,
        }
    }
}

/// Whether the form's boxes can be fitted now, from what each named box is.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum BoxCheck {
    /// A box's font comes with its first layout: look again next frame.
    Wait,
    /// Fit the boxes whose font is known.
    Ready {
        /// The boxes left out of the fit and why, for the hook log; `None`
        /// when all of them are in it.
        left_out: Option<String>,
        /// Whether the form may take clicks after the fit: not while a box
        /// the hook can't read the font of may be too short for it, since a
        /// click on such a box trips GameUI's asserts.
        takes_clicks: bool,
    },
}

/// Whether to fit the boxes now, given each named box (`(name, what it is)`).
/// A missing box is left out, as nothing can be clicked there; a control
/// that isn't a plain `TextEntry` is left out too and keeps the form
/// keyboard-only; a box still waiting for its font makes the hook wait.
pub(crate) fn check_boxes(boxes: &[(&str, BoxFont)]) -> BoxCheck {
    if boxes.iter().any(|&(_, font)| font == BoxFont::NotKnownYet) {
        return BoxCheck::Wait;
    }
    let left_out: Vec<String> = boxes
        .iter()
        .filter_map(|&(name, font)| match font {
            BoxFont::Missing => Some(format!("{name} (missing)")),
            BoxFont::NotTextEntry => Some(format!("{name} (not a plain TextEntry)")),
            _ => None,
        })
        .collect();
    BoxCheck::Ready {
        left_out: (!left_out.is_empty()).then(|| left_out.join(", ")),
        takes_clicks: !boxes.iter().any(|&(_, font)| font == BoxFont::NotTextEntry),
    }
}

/// The most characters in the form's title: its label is 500 pixels, a
/// little narrower than the Review tab's 520-pixel heading (about 85).
const FORM_TITLE_CHARS: usize = 80;
/// Fewer characters than this left for the player, and the title leaves
/// the name out rather than show a stub of it.
const FORM_PLAYER_MIN: usize = 6;
const FORM_TITLE_SEP: &str = " | ";

/// The form's title for highlight `h` at `progress`: "Demo 2 of 3,
/// highlight 1 of 4 | m00cat | 4 kills", its place in the words of
/// `review_progress` (#1583). The player's name is the part cut short to fit
/// [`FORM_TITLE_CHARS`].
pub(crate) fn title(
    h: &crate::review::Highlight,
    progress: &crate::review_progress::Progress,
) -> String {
    let place = crate::review_progress::place_text(progress);
    let mut tail = vec![match h.kills.len() {
        1 => "1 kill".to_string(),
        n => format!("{n} kills"),
    }];
    if let Some(v) = h.verdict {
        tail.push(format!("answered {}", v.word()));
    }
    let used: usize = std::iter::once(&place)
        .chain(&tail)
        .map(|part| part.chars().count() + FORM_TITLE_SEP.len())
        .sum();
    let room = FORM_TITLE_CHARS.saturating_sub(used);
    let mut parts = vec![place];
    parts.extend(cut_to(h.player.trim(), room));
    parts.extend(tail);
    parts.join(FORM_TITLE_SEP)
}

/// `text` in at most `room` characters, whole when it fits, else cut short
/// with `...`; `None` when it is empty or would be cut to less than
/// [`FORM_PLAYER_MIN`] characters (#1624: a short name that fits is kept
/// however little room there is).
fn cut_to(text: &str, room: usize) -> Option<String> {
    const DOTS: &str = "...";
    if text.is_empty() {
        return None;
    }
    if text.chars().count() <= room {
        return Some(text.to_string());
    }
    if room < FORM_PLAYER_MIN {
        return None;
    }
    let kept: String = text.chars().take(room - DOTS.len()).collect();
    Some(format!("{}{DOTS}", kept.trim_end()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_room_for_a_stub_of_the_name_leaves_it_out() {
        assert_eq!(cut_to("m00cat", FORM_PLAYER_MIN - 1), None);
        assert_eq!(cut_to("", 40), None);
        assert_eq!(cut_to("gorilla", 6).as_deref(), Some("gor..."));
    }

    /// `title` itself with a five-digit review answered, which leaves 3
    /// characters for the player (#1624).
    #[test]
    fn a_title_with_little_room_keeps_a_name_that_fits_and_drops_one_that_does_not() {
        use crate::review::{Highlight, Verdict};
        use crate::review_progress::{DemoPlace, Progress};
        let progress = Progress {
            place: DemoPlace {
                demo: 99_999,
                demos: 99_999,
                in_demo: 99_999,
                of_demo: 99_999,
            },
            overall: 99_999,
            total: 99_999,
            left: 5,
        };
        let by = |player: &str| Highlight {
            demo: "a.dem".to_string(),
            key: "0".to_string(),
            player: player.to_string(),
            kills: vec![1.0, 2.0],
            from: 1,
            to: 2,
            verdict: Some(Verdict::No),
            note: String::new(),
            spectate: None,
            details: Vec::new(),
            kill_seconds: Vec::new(),
        };
        let short = title(&by("ski"), &progress);
        assert!(short.contains(" | ski | "), "{short}");
        assert!(short.chars().count() <= FORM_TITLE_CHARS, "{short}");
        let long = title(&by("skillful"), &progress);
        assert!(!long.contains("ski"), "{long}");
        assert!(long.chars().count() <= FORM_TITLE_CHARS, "{long}");
    }

    #[test]
    fn a_short_name_that_fits_stays_whatever_the_room_left() {
        assert_eq!(cut_to("ski", FORM_PLAYER_MIN - 1).as_deref(), Some("ski"));
        assert_eq!(cut_to("ski", 3).as_deref(), Some("ski"));
        // One character short, and under the minimum: left out, not cut to a stub.
        assert_eq!(cut_to("ski", 2), None);
        assert_eq!(cut_to("ski", 0), None);
    }

    /// `ReviewForm.res`'s rows: title, Kills / from / to / count, Note / box,
    /// hint and buttons. The boxes are 24 px tall; the Kills boxes' font is
    /// `kills_font`, the Note box's `note_font`.
    fn form_with(kills_font: Option<i32>, note_font: Option<i32>) -> Vec<LaidOutControl> {
        let control = |rect: Rect, font_tall: Option<i32>| LaidOutControl { rect, font_tall };
        vec![
            control((10, 8, 500, 20), None),
            control((10, 34, 44, 24), None),
            control((58, 34, 36, 24), kills_font),
            control((122, 34, 36, 24), kills_font),
            control((164, 34, 120, 24), None),
            control((10, 64, 44, 24), None),
            control((58, 64, 452, 24), note_font),
            control((10, 96, 340, 24), None),
            control((440, 96, 70, 24), None),
        ]
    }

    /// The form with the same font in every box.
    fn form(font: Option<i32>) -> Vec<LaidOutControl> {
        form_with(font, font)
    }

    fn rects(controls: &[LaidOutControl]) -> Vec<Rect> {
        controls.iter().map(|c| c.rect).collect()
    }

    /// The fit that leaves `controls` where they are.
    fn unchanged(controls: &[LaidOutControl]) -> Fit {
        Fit {
            placed: rects(controls),
            form_grow: 0,
        }
    }

    #[test]
    fn boxes_as_tall_as_their_font_grow_and_the_rows_below_move_down() {
        // The Anniversary build at 720 lines: a 24 px font in 24 px boxes.
        let Fit { placed, form_grow } = fit_boxes(&form(Some(24)));
        assert_eq!(form_grow, 8);
        assert_eq!(placed[0], (10, 8, 500, 20));
        assert_eq!(placed[1], (10, 34, 44, 28));
        assert_eq!(placed[2], (58, 34, 36, 28));
        assert_eq!(placed[4], (164, 34, 120, 28));
        assert_eq!(placed[5], (10, 68, 44, 28));
        assert_eq!(placed[6], (58, 68, 452, 28));
        assert_eq!(placed[7], (10, 104, 340, 24));
        assert_eq!(placed[8], (440, 104, 70, 24));
        // Every box now shows a line: tall / (font + 1) >= 1.
        assert!(placed[2].3 / 25 >= 1 && placed[6].3 / 25 >= 1);
    }

    #[test]
    fn boxes_that_fit_their_font_stay_as_laid_out() {
        // The pre-Anniversary build's 16 px font.
        assert_eq!(fit_boxes(&form(Some(16))), unchanged(&form(None)));
    }

    #[test]
    fn a_font_not_known_yet_moves_nothing() {
        // 0 before the box's first layout.
        assert_eq!(fit_boxes(&form(Some(0))), unchanged(&form(None)));
    }

    #[test]
    fn controls_without_a_font_stay_as_laid_out() {
        assert_eq!(fit_boxes(&form(None)), unchanged(&form(None)));
    }

    #[test]
    fn one_row_growing_alone_moves_only_the_rows_below_it() {
        // Only the Note box is too short for its font.
        let Fit { placed, form_grow } = fit_boxes(&form_with(Some(16), Some(24)));
        assert_eq!(form_grow, 4);
        assert_eq!(&placed[..5], &rects(&form(None))[..5]);
        assert_eq!(placed[5], (10, 64, 44, 28));
        assert_eq!(placed[6], (58, 64, 452, 28));
        assert_eq!(placed[7], (10, 100, 340, 24));
        assert_eq!(placed[8], (440, 100, 70, 24));
    }

    #[test]
    fn a_layout_scaled_for_1080_lines_grows_by_the_spare_pixels() {
        // The Anniversary build at 1080 lines: the layout scaled by 1080/720,
        // so the boxes are 36 px, as tall as the font.
        let scale = layout_scale(1080, None);
        let scaled: Vec<_> = form(Some(36))
            .into_iter()
            .map(|c| LaidOutControl {
                rect: scaled_rect(c.rect, scale),
                ..c
            })
            .collect();
        assert_eq!(scaled[2].rect, (87, 51, 54, 36));
        let Fit { placed, form_grow } = fit_boxes(&scaled);
        assert_eq!(form_grow, 8);
        assert_eq!(placed[2], (87, 51, 54, 40));
        assert_eq!(placed[6], (87, 100, 678, 40));
        assert_eq!(placed[7], (15, 152, 510, 36));
        assert!(placed[2].3 / 37 >= 1 && placed[6].3 / 37 >= 1);
    }

    #[test]
    fn fitting_twice_changes_nothing_more() {
        let once = fit_boxes(&form(Some(48)));
        let again: Vec<_> = once
            .placed
            .iter()
            .zip(form(Some(48)))
            .map(|(&rect, c)| LaidOutControl { rect, ..c })
            .collect();
        assert_eq!(fit_boxes(&again), unchanged(&again));
    }

    #[test]
    fn boxes_with_known_fonts_are_ready_to_fit_and_click() {
        let boxes = [
            ("FormFrom", BoxFont::Tall(24)),
            ("FormNote", BoxFont::Tall(24)),
        ];
        let ready = BoxCheck::Ready {
            left_out: None,
            takes_clicks: true,
        };
        assert_eq!(check_boxes(&boxes), ready);
    }

    #[test]
    fn a_box_waiting_for_its_font_makes_the_fit_wait() {
        let boxes = [
            ("FormFrom", BoxFont::Tall(24)),
            ("FormNote", BoxFont::NotKnownYet),
        ];
        assert_eq!(check_boxes(&boxes), BoxCheck::Wait);
    }

    #[test]
    fn a_missing_box_is_left_out_and_the_form_still_takes_clicks() {
        let boxes = [
            ("FormFrom", BoxFont::Tall(24)),
            ("FormNote", BoxFont::Missing),
        ];
        let ready = BoxCheck::Ready {
            left_out: Some("FormNote (missing)".to_string()),
            takes_clicks: true,
        };
        assert_eq!(check_boxes(&boxes), ready);
    }

    #[test]
    fn a_box_that_is_not_a_text_entry_is_left_out_and_keeps_the_form_keyboard_only() {
        let boxes = [
            ("FormFrom", BoxFont::NotTextEntry),
            ("FormTo", BoxFont::Missing),
            ("FormNote", BoxFont::Tall(16)),
        ];
        let ready = BoxCheck::Ready {
            left_out: Some("FormFrom (not a plain TextEntry), FormTo (missing)".to_string()),
            takes_clicks: false,
        };
        assert_eq!(check_boxes(&boxes), ready);
    }

    #[test]
    fn empty_boxes_keep_the_range() {
        assert_eq!(typed_range("", " ", (2, 3), 4), Ok((2, 3)));
        assert_eq!(typed_range("1", "", (2, 3), 4), Ok((1, 3)));
    }

    #[test]
    fn a_range_typed_backwards_is_swapped() {
        assert_eq!(typed_range("4", "2", (1, 4), 4), Ok((2, 4)));
    }

    #[test]
    fn a_kill_outside_the_highlight_is_refused_with_what_to_type() {
        // "12": a 2 typed after the 1 that was in the box.
        assert_eq!(
            typed_range("12", "4", (1, 4), 4),
            Err("Type a kill from 1 to 4.".to_string())
        );
        assert!(typed_range("0", "", (1, 4), 4).is_err());
        assert!(typed_range("x", "", (1, 4), 4).is_err());
        assert_eq!(
            typed_range("2", "", (1, 1), 1),
            Err("This highlight has one kill: type 1.".to_string())
        );
    }

    #[test]
    fn a_save_is_taken_once() {
        save(Saved {
            key: "k".into(),
            from: 1,
            to: 2,
            note: "n".into(),
        });
        assert_eq!(take_saved().map(|s| s.to), Some(2));
        assert_eq!(take_saved(), None);
    }

    #[test]
    fn a_menu_just_after_the_forms_esc_is_the_escs() {
        note_esc();
        assert!(menu_is_from_esc());
        ESC_AT.store(0, Ordering::Release);
        assert!(!menu_is_from_esc(), "never pressed");
    }

    #[test]
    fn a_demo_that_stops_playing_under_the_form_ends_its_clip() {
        assert!(load_ended(true, false), "loading another demo");
        assert!(!load_ended(true, true), "still playing");
        assert!(!load_ended(false, false), "opened while the demo loads");
        assert!(!load_ended(false, true), "the demo it opened over is read");
        note_demo_at_open(true);
        assert!(!demo_load_ended(true));
        assert!(demo_load_ended(false));
        assert!(!demo_load_ended(false), "said once");
    }

    #[test]
    fn the_form_grows_with_a_font_that_grows_with_the_screen() {
        let at_1440 = layout_scale(1440, Some(720));
        assert_eq!(scaled_rect((10, 34, 36, 24), at_1440), (20, 68, 72, 48));
        assert_eq!(
            scaled_rect((0, 0, 520, 130), layout_scale(1080, Some(720))),
            (0, 0, 780, 195)
        );
        // A base as tall as the screen or taller keeps the font at its size,
        // as Studio's setting for the menus' size does (#985).
        assert_eq!(layout_scale(1440, Some(4320)), (1, 1));
        assert_eq!(layout_scale(1440, Some(1080)), (1440, 1080));
        // Not a base, or not known: the shipped one.
        assert_eq!(layout_scale(1440, Some(0)), (1440, 720));
        assert_eq!(layout_scale(1440, None), (1440, 720));
        // Never smaller than laid out.
        assert_eq!(layout_scale(600, Some(720)), (1, 1));
    }

    #[test]
    fn the_kill_count_reads_as_a_phrase() {
        assert_eq!(kill_count_text(1), "of 1 kill");
        assert_eq!(kill_count_text(4), "of 4 kills");
    }
}
