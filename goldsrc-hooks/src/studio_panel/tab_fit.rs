//! Where a tab's controls go at the tab's size now (#899, #785).
//!
//! What a layout means to fill its tab grows with it: a control as wide as
//! half the tab's content, and a list or box as tall as half of it. What
//! comes after one of those in its row, or below it, moves along. Everything
//! else stays where the layout put it, so a label and its box stay together:
//! moving whatever sat near the right edge pulled boxes away from their
//! labels.
//!
//! On the 25th Anniversary build the text grows with the screen and the
//! layouts' sizes don't, so above 720 lines the layout is enlarged by as much
//! as the text ([`layout_percent`]), as far as the window has room for it.

pub(super) type Rect = (i32, i32, i32, i32);

/// A control as its layout file has it.
#[derive(Clone, Copy)]
pub(super) struct Control {
    pub at: Rect,
    /// A list that takes all the height its tab gains, whatever its share of
    /// it (#612).
    pub fills_height: bool,
    /// Never grows, however wide it is.
    pub keeps_size: bool,
}

/// How big to lay the window out, in percent of its layout files: as much
/// bigger as the text is (`text`, a fraction), but no more than the window,
/// `now` in size, has grown from its `design`, and never smaller.
pub(super) fn layout_percent(text: (i32, i32), design: (i32, i32), now: (i32, i32)) -> i32 {
    let percent = |num: i32, den: i32| num.saturating_mul(100) / den.max(1);
    percent(text.0, text.1)
        .min(percent(now.0, design.0))
        .min(percent(now.1, design.1))
        .max(100)
}

pub(super) fn enlarged(px: i32, percent: i32) -> i32 {
    px.saturating_mul(percent) / 100
}

pub(super) fn enlarged_rect((x, y, w, h): Rect, percent: i32) -> Rect {
    let e = |px| enlarged(px, percent);
    (e(x), e(y), e(w), e(h))
}

/// Whether `a` and `b`, each a start and a length, share any of their span.
fn overlap(a: (i32, i32), b: (i32, i32)) -> bool {
    a.0 < b.0 + b.1 && b.0 < a.0 + a.1
}

/// One axis: where `at` (start, length) goes when the tab grew by `grow` (or
/// shrank, below 0). `ends_before`: a control that grows ends before it.
fn fit_axis(at: (i32, i32), grow: i32, grows: bool, ends_before: bool) -> (i32, i32) {
    if grows {
        (at.0, (at.1 + grow).max(1))
    } else if ends_before {
        (at.0 + grow, at.1)
    } else {
        at
    }
}

/// Each of `controls` in a tab now `now` in size, laid out for one of
/// `design`, at `percent` of its layout's sizes.
pub(super) fn fit_tab(
    controls: &[Control],
    design: (i32, i32),
    now: (i32, i32),
    percent: i32,
) -> Vec<Rect> {
    let content_wide = controls.iter().map(|c| c.at.0 + c.at.2).max().unwrap_or(0);
    let content_tall = controls.iter().map(|c| c.at.1 + c.at.3).max().unwrap_or(0);
    let widens = |c: &Control| !c.keeps_size && c.at.2 * 2 >= content_wide;
    let heightens = |c: &Control| !c.keeps_size && (c.fills_height || c.at.3 * 2 >= content_tall);
    let grow = (
        now.0 - enlarged(design.0, percent),
        now.1 - enlarged(design.1, percent),
    );
    controls
        .iter()
        .map(|c| {
            let (x, y, w, h) = c.at;
            let after_wide = controls
                .iter()
                .any(|o| widens(o) && o.at.0 + o.at.2 <= x && overlap((o.at.1, o.at.3), (y, h)));
            let below_tall = controls
                .iter()
                .any(|o| heightens(o) && o.at.1 + o.at.3 <= y && overlap((o.at.0, o.at.2), (x, w)));
            let (x, y, w, h) = enlarged_rect(c.at, percent);
            let (x, w) = fit_axis((x, w), grow.0, widens(c), after_wide);
            let (y, h) = fit_axis((y, h), grow.1, heightens(c), below_tall);
            (x, y, w, h)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::{ENABLE_BUTTONS, FILL_HEIGHT, PAGES};
    use super::*;

    /// A tab about as big as the pre-Anniversary build's in the default
    /// window.
    const TAB: (i32, i32) = (551, 242);

    /// Every control of a tab's layout file: its name, its class, its text
    /// and its place.
    fn layout(page: &str) -> Vec<(String, String, String, Rect)> {
        let page = PAGES
            .iter()
            .find(|p| p.name.to_str() == Ok(page))
            .expect(page);
        let mut out: Vec<(String, String, String, Rect)> = Vec::new();
        for line in page.res.2.lines() {
            let words: Vec<&str> = line.trim().split('"').collect();
            let (Some(key), value) = (words.get(1), words.get(3)) else {
                continue;
            };
            let Some(value) = value else {
                out.push((key.to_string(), String::new(), String::new(), (0, 0, 0, 0)));
                continue;
            };
            let Some(control) = out.last_mut() else {
                continue;
            };
            let number = || value.parse().unwrap();
            match *key {
                "ControlName" => control.1 = value.to_string(),
                "labelText" => control.2 = value.to_string(),
                "xpos" => control.3.0 = number(),
                "ypos" => control.3.1 = number(),
                "wide" => control.3.2 = number(),
                "tall" => control.3.3 = number(),
                _ => {}
            }
        }
        out.retain(|c| !c.1.is_empty());
        out
    }

    /// Where `page`'s controls go in a tab of `now`, by name.
    fn fitted(page: &str, now: (i32, i32), percent: i32) -> impl Fn(&str) -> Rect {
        let layout = layout(page);
        let controls: Vec<Control> = layout
            .iter()
            .map(|(name, _, _, at)| Control {
                at: *at,
                fills_height: FILL_HEIGHT.contains(&name.as_str()),
                keeps_size: ENABLE_BUTTONS.iter().any(|(b, _, _)| b == name),
            })
            .collect();
        let placed = fit_tab(&controls, TAB, now, percent);
        move |name| placed[layout.iter().position(|c| c.0 == name).expect(name)]
    }

    #[test]
    fn at_its_own_size_a_tab_is_as_drawn() {
        for page in ["Playback", "Demos", "Highlights", "Console", "Review"] {
            let at = fitted(page, TAB, 100);
            for (name, _, _, drawn) in layout(page) {
                assert_eq!(at(&name), drawn, "{page} {name}");
            }
        }
    }

    /// #785: the box went to the right edge and left its label behind.
    #[test]
    fn a_label_and_its_box_stay_together_in_a_wide_window() {
        let wide = (TAB.0 + 600, TAB.1 + 300);
        for (page, label, field) in [
            ("Demos", "SearchLabel", "DemoFilter"),
            ("Demos", "MapLabel", "MapFilter"),
            ("Demos", "DaysLabel", "DaysFilter"),
            ("Demos", "PlayerLabel", "PlayerFilter"),
            ("Demos", "PlayerFilter", "PlayerRecorded"),
            ("Playback", "GotoLabel", "GotoTime"),
            ("Playback", "GotoTime", "GotoButton"),
            ("Playback", "stopButton", "ReloadButton"),
            ("Highlights", "StreakPlayerLabel", "StreakPlayer"),
            ("Review", "NextButton", "StopButton"),
        ] {
            let (drawn, at) = (fitted(page, TAB, 100), fitted(page, wide, 100));
            let gap = |of: &dyn Fn(&str) -> Rect| of(field).0 - of(label).0;
            assert_eq!(gap(&at), gap(&drawn), "{page} {field}");
        }
    }

    #[test]
    fn the_console_takes_the_room_and_its_row_follows() {
        let at = fitted("Console", (TAB.0 + 600, TAB.1 + 300), 100);
        assert_eq!(at("ConsoleHistorySlot"), (8, 6, 520 + 600, 196 + 300));
        assert_eq!(at("ConsoleEntrySlot"), (8, 208 + 300, 332 + 600, 24));
        assert_eq!(at("ConsoleSubmitSlot"), (348 + 600, 208 + 300, 76, 24));
        assert_eq!(at("StatusButton"), (432 + 600, 208 + 300, 96, 24));
        // Its button is as wide as half the tab, and stays a button.
        assert_eq!(at("EnableConsoleButton").2, 400);
    }

    /// #612: the demo list is under half the tab's height.
    #[test]
    fn a_list_takes_the_height_whatever_its_share() {
        let at = fitted("Demos", (TAB.0, TAB.1 + 300), 100);
        assert_eq!(at("DemoListSlot").3, 96 + 300);
        assert_eq!(at("DemoLoadSlot").1, 208 + 300);
        // The rows above it stay.
        assert_eq!(at("FolderPath").1, 85);
    }

    #[test]
    fn a_tab_with_no_list_keeps_its_rows_together_in_a_tall_window() {
        let (drawn, at) = (
            fitted("Review", TAB, 100),
            fitted("Review", (TAB.0, 900), 100),
        );
        for name in ["YesButton", "ReviewHint", "FromStartButton"] {
            assert_eq!(at(name), drawn(name));
        }
    }

    #[test]
    fn shrinking_never_inverts() {
        for name in ["ConsoleHistorySlot", "ConsoleEntrySlot"] {
            let (_, _, w, h) = fitted("Console", (10, 10), 100)(name);
            assert!(w >= 1 && h >= 1);
        }
    }

    #[test]
    fn the_layout_grows_with_the_text_as_far_as_the_window_has_room() {
        let window = (560, 336);
        // The pre-Anniversary text is one size: whatever the window's.
        assert_eq!(layout_percent((1, 1), window, (1446, 1040)), 100);
        // Twice the text at 1440 lines, in a window with room for it.
        assert_eq!(layout_percent((1440, 720), window, (1446, 1040)), 200);
        assert_eq!(layout_percent((1440, 720), window, (840, 1040)), 150);
        // No room, or less than its own size: as laid out.
        assert_eq!(layout_percent((1440, 720), window, window), 100);
        assert_eq!(layout_percent((1440, 720), window, (300, 200)), 100);
        let at = fitted("Console", (TAB.0 * 2, TAB.1 * 2), 200);
        assert_eq!(at("ConsoleEntrySlot"), (16, 416, 664, 48));
    }

    /// Six pixels a character, a little over the font's average (5.8,
    /// measured on the pre-Anniversary build), and 10 at each side. The
    /// Settings tab's arrows fit their 20 px.
    #[test]
    fn every_button_has_room_for_its_text() {
        for page in &PAGES {
            for (name, class, text, (_, _, wide, tall)) in layout(page.name.to_str().unwrap()) {
                if class == "Button" {
                    let letters = text.chars().count() as i32;
                    let needs = if letters > 1 { letters * 6 + 20 } else { 20 };
                    assert!(
                        wide >= needs && tall >= 22,
                        "{name}: {wide}x{tall}, {needs}"
                    );
                }
            }
        }
    }

    /// The default window's tab is about [`TAB`]: nothing is laid out past
    /// it, and no two controls that show together overlap.
    #[test]
    fn the_layouts_fit_the_default_window() {
        // Shown one at a time, in one place.
        let one_at_a_time = ["Hint", "PlayerNote", "FolderProgress", "StreakProgress"];
        for page in ["Playback", "Demos", "Highlights", "Console", "Review"] {
            let controls = layout(page);
            for (i, (name, _, _, a)) in controls.iter().enumerate() {
                assert!(a.0 >= 8 && a.0 + a.2 <= 528, "{page} {name}");
                assert!(a.1 + a.3 <= TAB.1 - 8, "{page} {name}");
                for (other, _, _, b) in &controls[i + 1..] {
                    let sometimes = |n: &str| {
                        one_at_a_time.contains(&n) || ENABLE_BUTTONS.iter().any(|(b, _, _)| *b == n)
                    };
                    let apart =
                        !overlap((a.0, a.2), (b.0, b.2)) || !overlap((a.1, a.3), (b.1, b.3));
                    assert!(
                        apart || sometimes(name) || sometimes(other),
                        "{page}: {name} is on {other}"
                    );
                }
            }
        }
    }
}
