//! The review box's draw (`review_keys::draw`, #660): the panel's lines in
//! their colours, on a dark box, through the engine's console-string calls.
//! The draw is 32-bit only, as the engine's calls are; the layout before it
//! also builds for the host's tests.

use std::ffi::CString;

use super::{Action, DEMO_KEYS, FORM_KEY, KEYS_LIST, Key, KillState, Panel, SPEED_KEYS, XRAY_KEY};
#[cfg(target_arch = "x86")]
use crate::review_header::NOTE_LABEL;
use crate::review_header::Tone;
#[cfg(target_arch = "x86")]
use crate::review_key_places as places;

const WHITE: (f32, f32, f32) = (1.0, 1.0, 1.0);
const GREY: (f32, f32, f32) = (0.75, 0.75, 0.75);
/// The keys, in DoD's HUD amber.
const KEY: (f32, f32, f32) = (1.0, 0.75, 0.25);
/// A key that does nothing now, and its word (B Back on the first
/// highlight): greyed rather than hidden, so the keys keep their places.
const DIM: (f32, f32, f32) = (0.4, 0.4, 0.4);
/// A kill already played (#1140), and the scan's kill range beside a
/// changed one (#1399): readable, but quieter than the rest.
const PAST: (f32, f32, f32) = (0.55, 0.55, 0.55);
/// The header's labels (#1437): orange, apart from the keys' amber and
/// the kills' white and grey. `pfnDrawSetTextColor` takes any colour on
/// both builds, and the box's dark fill keeps each one readable over
/// bright and dark maps alike.
const LABEL: (f32, f32, f32) = (1.0, 0.5, 0.1);
/// The answer in the header, by what it says. No is a full red: a pinker
/// one read as the labels' orange in the game.
const YES: (f32, f32, f32) = (0.35, 1.0, 0.35);
const MAYBE: (f32, f32, f32) = (1.0, 0.9, 0.2);
const NO: (f32, f32, f32) = (1.0, 0.15, 0.15);
/// The mark in front of the next kill, and the gap that keeps the other
/// lines in step with it.
const NEXT_MARK: &str = "> ";
const NO_MARK: &str = "   ";
#[cfg(target_arch = "x86")]
const PADDING: i32 = 8;
#[cfg(target_arch = "x86")]
const GAP: i32 = 4;
/// Between two keys on a key line.
const KEY_GAP: &str = "    ";

/// One entry of the line under the keys: the keys it names, what they do and
/// the action that says whether they do it now.
struct LastLineKey {
    keys: &'static [&'static Key],
    word: &'static str,
    /// `None` for ESC, which always works and is no key of ours.
    action: Option<Action>,
}

impl LastLineKey {
    /// What its keys say, `label_of` giving each one's: `Up/Down`.
    fn label(&self, label_of: impl Fn(&Key) -> String) -> String {
        if self.keys.is_empty() {
            return ESC_LABEL.to_string();
        }
        self.keys
            .iter()
            .map(|k| label_of(k))
            .collect::<Vec<_>>()
            .join("/")
    }
}

const ESC_LABEL: &str = "ESC";

/// The line under the keys, each key in the key colour, then what it does:
/// E opens the kill range and note form (#1139), X turns X-ray on or off,
/// Up and Down change the speed (#1437), PgUp and PgDn move by demo (#1601),
/// ESC opens the menu on the Review tab, as before.
const LAST_LINE: [LastLineKey; 5] = [
    LastLineKey {
        keys: &[&FORM_KEY],
        word: FORM_KEY.word,
        action: Some(Action::Form),
    },
    LastLineKey {
        keys: &[&XRAY_KEY],
        word: XRAY_KEY.word,
        action: Some(Action::Xray),
    },
    LastLineKey {
        keys: &[&SPEED_KEYS[0], &SPEED_KEYS[1]],
        word: "speed",
        action: Some(Action::Faster),
    },
    LastLineKey {
        keys: &[&DEMO_KEYS[1], &DEMO_KEYS[0]],
        word: "demo",
        action: Some(Action::NextDemo),
    },
    LastLineKey {
        keys: &[],
        word: "Review tab",
        action: None,
    },
];

/// One run of text in one colour.
struct Run {
    text: CString,
    colour: (f32, f32, f32),
}

fn run(text: &str, colour: (f32, f32, f32)) -> Option<Run> {
    CString::new(text).ok().map(|text| Run { text, colour })
}

fn colour(tone: Tone) -> (f32, f32, f32) {
    match tone {
        Tone::Label => LABEL,
        Tone::Value => WHITE,
        Tone::Quiet => PAST,
        Tone::Yes => YES,
        Tone::Maybe => MAYBE,
        Tone::No => NO,
    }
}

/// One line of the box: its runs, and whether it starts under the note's
/// text rather than at the box's left (a wrapped note's later lines).
struct BoxLine {
    runs: Vec<Run>,
    under_note: bool,
    /// A key line's keys, each with its word, and no runs yet;
    /// [`fit_keys`] turns them into runs with the gaps put in, broken into
    /// rows when the line is wider than the screen (#1601). Kept as pairs
    /// so a key can never be shown with another key's word.
    keys: Vec<(Run, Run)>,
}

fn plain(runs: Vec<Run>) -> BoxLine {
    BoxLine {
        runs,
        under_note: false,
        keys: Vec::new(),
    }
}

fn key_line(keys: Vec<(Run, Run)>) -> BoxLine {
    BoxLine {
        runs: Vec::new(),
        under_note: false,
        keys,
    }
}

/// The box's lines; `label_of` gives what each key says on this keyboard.
fn lines(panel: &Panel, label_of: impl Fn(&Key) -> String) -> Vec<BoxLine> {
    let mut lines = Vec::new();
    for line in &panel.header {
        lines.push(BoxLine {
            runs: line
                .spans
                .iter()
                .filter_map(|s| run(&s.text, colour(s.tone)))
                .collect(),
            under_note: line.under_note,
            keys: Vec::new(),
        });
    }
    if !panel.status.is_empty() {
        lines.push(plain(run(&panel.status, GREY).into_iter().collect()));
    }
    // The console font has one size and no bold, so the next kill stands
    // out by colour and a mark (#1140).
    for kill in &panel.kills {
        let (mark, colour) = match kill.state {
            KillState::Next => (NEXT_MARK, KEY),
            KillState::Later => (NO_MARK, WHITE),
            KillState::Past => (NO_MARK, PAST),
        };
        lines.push(plain(
            run(&format!("{mark}{}", kill.text), colour)
                .into_iter()
                .collect(),
        ));
    }
    if panel.keys {
        let mut keys = Vec::new();
        // Each key in the key colour, then its button's word.
        for k in KEYS_LIST.iter() {
            let (key, word) = if panel.key_live(k.action) {
                (KEY, WHITE)
            } else {
                (DIM, DIM)
            };
            // A key and its word go in together or not at all.
            keys.extend(run(&label_of(k), key).zip(run(&format!(" {}", k.word), word)));
        }
        lines.push(key_line(keys));
        // E, X and the speed keys stay lit through the lockout (#1744)
        // but are greyed with the rest while a highlight loads, the
        // speed keys at the end too; the demo keys wait out the lockout
        // as Back and Next do; ESC always works.
        let mut last = Vec::new();
        for last_key in LAST_LINE.iter() {
            let (key_colour, word_colour) = if last_key.action.is_none_or(|a| panel.key_live(a)) {
                (KEY, WHITE)
            } else {
                (DIM, DIM)
            };
            let word = if last_key.action == Some(Action::Xray) {
                super::xray_word(panel.xray)
            } else {
                last_key.word.to_string()
            };
            last.extend(
                run(&last_key.label(&label_of), key_colour)
                    .zip(run(&format!(" {word}"), word_colour)),
            );
        }
        lines.push(key_line(last));
    }
    lines
}

/// The lines with each key line's gaps put in, a key line wider than `max`
/// broken into rows between keys (`review_keys::key_rows`). `measure` gives
/// a text's width on screen.
fn fit_keys(lines: Vec<BoxLine>, max: i32, measure: impl Fn(&CString) -> i32) -> Vec<BoxLine> {
    let mut out = Vec::with_capacity(lines.len() + 1);
    for line in lines {
        if line.keys.is_empty() {
            out.push(line);
            continue;
        }
        let gap = CString::new(KEY_GAP).unwrap_or_default();
        let widths: Vec<i32> = line
            .keys
            .iter()
            .map(|(k, w)| measure(&k.text) + measure(&w.text))
            .collect();
        let mut pairs = line.keys.into_iter();
        for count in super::key_rows(&widths, measure(&gap), max) {
            let mut row = Vec::new();
            for (i, (key, word)) in pairs.by_ref().take(count).enumerate() {
                if i > 0 {
                    row.push(Run {
                        text: gap.clone(),
                        colour: key.colour,
                    });
                }
                row.push(key);
                row.push(word);
            }
            out.push(plain(row));
        }
    }
    out
}

/// # Safety
///
/// On the engine's thread, inside `HUD_Redraw`.
#[cfg(target_arch = "x86")]
pub(super) unsafe fn panel(panel: &Panel) {
    if panel.header.is_empty() {
        return;
    }
    let Some(e) = crate::engine::engfuncs() else {
        return;
    };
    let mut info = crate::engine::ScreenInfo {
        size: size_of::<crate::engine::ScreenInfo>() as i32,
        width: 0,
        height: 0,
        flags: 0,
        char_height: 0,
        char_widths: [0; 256],
    };
    // Safety: the engine's own calls, on its thread, in a HUD draw.
    unsafe {
        (e.pfn_get_screen_info)(&mut info);
        if info.width <= 0 || info.height <= 0 {
            return;
        }
        let x = info.width / 40;
        // The box keeps the same margin on the right as on the left.
        let max = info.width - 2 * (x + PADDING);
        let lines = fit_keys(lines(panel, places::label), max, |text| {
            let (mut w, mut h) = (0, 0);
            (e.pfn_draw_console_string_len)(text.as_ptr(), &mut w, &mut h);
            w
        });
        // A wrapped note's later lines start where its first line's text
        // does, after the label.
        let note_indent = CString::new(NOTE_LABEL).map_or(0, |label| {
            let (mut w, mut h) = (0, 0);
            (e.pfn_draw_console_string_len)(label.as_ptr(), &mut w, &mut h);
            w
        });
        let mut sizes = Vec::with_capacity(lines.len());
        for line in &lines {
            let mut width = if line.under_note { note_indent } else { 0 };
            let mut height = 0;
            for r in &line.runs {
                let (mut w, mut h) = (0, 0);
                (e.pfn_draw_console_string_len)(r.text.as_ptr(), &mut w, &mut h);
                width += w;
                height = height.max(h);
            }
            sizes.push((width, height));
        }
        let width = sizes.iter().map(|s| s.0).max().unwrap_or(0);
        let height: i32 = sizes.iter().map(|s| s.1).sum::<i32>() + GAP * (sizes.len() as i32 - 1);
        // Left, a fifth of the way down: clear of the HLTV bars at the
        // top, the chat at the bottom left and the kill feed at the
        // top right.
        let y = info.height / 5;
        crate::deathmsg::fill_box(
            [
                x - PADDING,
                y - PADDING,
                x + width + PADDING,
                y + height + PADDING,
            ],
            (0, 0, 0),
            160,
        );
        let mut top = y;
        for (line, (_, h)) in lines.iter().zip(&sizes) {
            let mut left = if line.under_note { x + note_indent } else { x };
            for r in &line.runs {
                (e.pfn_draw_set_text_color)(r.colour.0, r.colour.1, r.colour.2);
                left = (e.pfn_draw_console_string)(left, top, r.text.as_ptr());
            }
            top += h + GAP;
        }
    }
}

#[cfg(test)]
#[path = "review_keys_draw_tests.rs"]
mod tests;
