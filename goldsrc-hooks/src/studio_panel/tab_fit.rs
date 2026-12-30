//! Where a page's controls go at the page's size now (#899, #785): a tab, the
//! playback strip or the console.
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
/// bigger as its text is (`text`, a fraction), but no more than the window,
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

/// What a control does along one axis as its tab grows.
#[derive(Clone, Copy)]
enum Rule {
    Grows,
    /// Moves along with one that grows and ends before it.
    Follows,
    Stays,
}

/// Where `at` (start, length) goes along one axis when the tab has `more`
/// room than the layout needs (below 0 when it has less).
fn fit_axis(at: (i32, i32), more: i32, rule: Rule) -> (i32, i32) {
    match rule {
        Rule::Grows => (at.0, (at.1 + more).max(1)),
        Rule::Follows => (at.0 + more, at.1),
        Rule::Stays => at,
    }
}

/// The margin a layout keeps past its last control.
const MARGIN: i32 = 8;

/// How tall a page with controls at `places` is, with the margin.
pub(super) fn layout_tall(places: &[Rect]) -> i32 {
    places.iter().map(|at| at.1 + at.3).max().unwrap_or(0) + MARGIN
}

/// Each of `controls` in a tab now `now` in size, at `percent` of its layout's
/// sizes. A tab bigger than its controls and the margin gives the difference
/// to what grows, and a smaller one takes it from there, so the last row stays
/// in it.
pub(super) fn fit_tab(controls: &[Control], now: (i32, i32), percent: i32) -> Vec<Rect> {
    let content_wide = controls.iter().map(|c| c.at.0 + c.at.2).max().unwrap_or(0);
    let content_tall = controls.iter().map(|c| c.at.1 + c.at.3).max().unwrap_or(0);
    let widens = |c: &Control| !c.keeps_size && c.at.2 * 2 >= content_wide;
    let heightens = |c: &Control| !c.keeps_size && (c.fills_height || c.at.3 * 2 >= content_tall);
    let more = (
        now.0 - enlarged(content_wide + MARGIN, percent),
        now.1 - enlarged(content_tall + MARGIN, percent),
    );
    let across = |c: &Control| (c.at.0, c.at.2);
    let down = |c: &Control| (c.at.1, c.at.3);
    let ends_before = |a: (i32, i32), b: (i32, i32)| a.0 + a.1 <= b.0;
    let rule = |grows: bool, follows: bool| match (grows, follows) {
        (true, _) => Rule::Grows,
        (false, true) => Rule::Follows,
        (false, false) => Rule::Stays,
    };
    controls
        .iter()
        .map(|c| {
            let in_row = |o: &Control| overlap(down(o), down(c));
            let in_column = |o: &Control| overlap(across(o), across(c));
            let after_wide = controls
                .iter()
                .any(|o| widens(o) && ends_before(across(o), across(c)) && in_row(o));
            let below_tall = controls
                .iter()
                .any(|o| heightens(o) && ends_before(down(o), down(c)) && in_column(o));
            let (x, y, w, h) = enlarged_rect(c.at, percent);
            let (x, w) = fit_axis((x, w), more.0, rule(widens(c), after_wide));
            let (y, h) = fit_axis((y, h), more.1, rule(heightens(c), below_tall));
            (x, y, w, h)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::{ENABLE_BUTTONS, FILL_HEIGHT, HISTORY_SLOT, LOAD_STRIP_TALL, PAGES};
    use super::*;

    /// A tab as wide as the layouts, and about as tall as the
    /// pre-Anniversary build's in the smallest window: what the tabs' titles
    /// leave of `TABS_TALL`.
    const TAB: (i32, i32) = (536, 212);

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

    /// The size at which `page` is as its layout file has it.
    fn drawn_size(page: &str) -> (i32, i32) {
        let places: Vec<Rect> = layout(page).iter().map(|c| c.3).collect();
        let wide = places.iter().map(|at| at.0 + at.2).max().unwrap();
        (wide + MARGIN, layout_tall(&places))
    }

    /// Where `page`'s controls go at a size of `now`, by name.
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
        let placed = fit_tab(&controls, now, percent);
        move |name| placed[layout.iter().position(|c| c.0 == name).expect(name)]
    }

    #[test]
    fn at_its_own_size_a_tab_is_as_drawn() {
        for page in [
            "Playback",
            "Demos",
            "Highlights",
            "Console",
            "Review",
            "Problems",
        ] {
            let at = fitted(page, drawn_size(page), 100);
            for (name, _, _, drawn) in layout(page) {
                assert_eq!(at(&name), drawn, "{page} {name}");
            }
        }
    }

    /// #785: the box went to the right edge and left its label behind.
    #[test]
    fn a_label_and_its_box_stay_together_in_a_wide_window() {
        for (page, label, field) in [
            ("Demos", "SearchLabel", "DemoFilter"),
            ("Demos", "MapLabel", "MapFilter"),
            ("Demos", "DaysLabel", "DaysFilter"),
            ("Demos", "PlayerLabel", "PlayerFilter"),
            ("Demos", "PlayerFilter", "PlayerRecorded"),
            ("Playback", "GotoLabel", "GotoTime"),
            ("Playback", "GotoTime", "GotoButton"),
            ("Playback", "endButton", "stopButton"),
            ("Highlights", "StreakPlayerLabel", "StreakPlayer"),
            ("Review", "NextButton", "StopButton"),
        ] {
            let size = drawn_size(page);
            let wide = (size.0 + 600, size.1 + 300);
            let (drawn, at) = (fitted(page, size, 100), fitted(page, wide, 100));
            let gap = |of: &dyn Fn(&str) -> Rect| of(field).0 - of(label).0;
            assert_eq!(gap(&at), gap(&drawn), "{page} {field}");
        }
    }

    #[test]
    fn the_console_takes_the_room_and_its_row_follows() {
        let size = drawn_size("Console");
        let at = fitted("Console", (size.0 + 600, size.1 + 300), 100);
        assert_eq!(at(HISTORY_SLOT), (8, 2, 520 + 600, 96 + 300));
        assert_eq!(at("ConsoleEntrySlot"), (8, 102 + 300, 332 + 600, 24));
        assert_eq!(at("ConsoleSubmitSlot"), (348 + 600, 102 + 300, 76, 24));
        assert_eq!(at("StatusButton"), (432 + 600, 102 + 300, 96, 24));
        // Its button is as wide as half the page, and stays a button.
        assert_eq!(at("EnableConsoleButton").2, 400);
    }

    /// With no room for the history, the input line's row is all there is.
    #[test]
    fn a_folded_console_shows_its_input_line_whole() {
        for percent in [100, 200] {
            let (wide, tall) = drawn_size("Console");
            let now = (
                enlarged(wide, percent),
                enlarged(tall, percent) - enlarged(96, percent),
            );
            let at = fitted("Console", now, percent);
            for name in ["ConsoleEntrySlot", "ConsoleSubmitSlot", "StatusButton"] {
                let (_, y, _, h) = at(name);
                assert!(y >= 0 && y + h <= now.1, "{name} {percent}%: {y}+{h}");
            }
        }
    }

    /// In a wide window the slider takes the room, the time stays at its end
    /// and the buttons stay together.
    #[test]
    fn the_playback_strip_gives_its_slider_the_width() {
        let size = drawn_size("Playback");
        let at = fitted("Playback", (size.0 + 600, size.1), 100);
        assert_eq!(at("DemoName").2, 520 + 600);
        assert_eq!(at("TimeSliderSlot"), (8, 24, 352 + 600, 28));
        assert_eq!(at("TimeLabelSlot").0, 368 + 600);
        assert_eq!(at("Forward10Button"), (402, 56, 52, 24));
        assert_eq!(at("GotoButton").0, 484);
        // As tall as it is drawn: nothing on it can take more.
        assert!(size.1 <= 120, "{}", size.1);
    }

    /// #612: the demo list is under half the tab's height.
    #[test]
    fn a_list_takes_the_height_whatever_its_share() {
        let size = drawn_size("Demos");
        let at = fitted("Demos", (size.0, size.1 + 300), 100);
        assert_eq!(at("DemoListSlot").3, 96 + 300);
        assert_eq!(at("DemoLoadSlot").1, 208 + 300);
        // The rows above it stay.
        assert_eq!(at("FolderPath").1, 85);
    }

    #[test]
    fn a_tab_with_no_list_keeps_its_rows_together_in_a_tall_window() {
        let size = drawn_size("Review");
        let (drawn, at) = (
            fitted("Review", size, 100),
            fitted("Review", (size.0, 900), 100),
        );
        for name in ["YesButton", "ReviewHint", "FromStartButton"] {
            assert_eq!(at(name), drawn(name));
        }
    }

    /// The smallest window, taller tabs' titles or the loading strip leave a
    /// tab less than its layout needs: the list gives, and the row under it
    /// stays in.
    #[test]
    fn a_tab_shorter_than_its_layout_keeps_its_last_row() {
        for (page, last) in [
            ("Demos", "DemoLoadSlot"),
            ("Highlights", "StreakGoSlot"),
            ("Problems", "ClearProblemsButton"),
        ] {
            for tall in [TAB.1, TAB.1 - LOAD_STRIP_TALL] {
                for percent in [100, 200] {
                    let now = (enlarged(TAB.0, percent), enlarged(tall, percent));
                    let (_, y, _, h) = fitted(page, now, percent)(last);
                    assert!(y + h <= now.1, "{page} {tall} {percent}%: {}", y + h);
                }
            }
        }
    }

    #[test]
    fn shrinking_never_inverts() {
        for name in [HISTORY_SLOT, "ConsoleEntrySlot"] {
            let (_, _, w, h) = fitted("Console", (10, 10), 100)(name);
            assert!(w >= 1 && h >= 1);
        }
    }

    #[test]
    fn the_layout_grows_with_the_text_as_far_as_the_window_has_room() {
        let window = (560, 560);
        // Twice the text at 1440 lines, in a window with room for it.
        assert_eq!(layout_percent((1440, 720), window, (1446, 1120)), 200);
        assert_eq!(layout_percent((1440, 720), window, (840, 1120)), 150);
        // No room, or less than its own size: as laid out.
        assert_eq!(layout_percent((1440, 720), window, window), 100);
        assert_eq!(layout_percent((1440, 720), window, (300, 200)), 100);
        // Text of one size: the pre-Anniversary build, or the menus' size
        // setting (#985).
        assert_eq!(layout_percent((1, 1), window, (1446, 1120)), 100);
        let size = drawn_size("Console");
        let at = fitted("Console", (size.0 * 2, size.1 * 2), 200);
        assert_eq!(at("ConsoleEntrySlot"), (16, 204, 664, 48));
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

    /// In the smallest window a tab is about [`TAB`]: one with no list to give
    /// room fits it, and no two controls that show together overlap.
    #[test]
    fn the_layouts_fit_the_smallest_window() {
        // Shown one at a time, in one place.
        let one_at_a_time = ["Hint", "PlayerNote", "FolderProgress", "StreakProgress"];
        for page in [
            "Playback",
            "Demos",
            "Highlights",
            "Console",
            "Review",
            "Problems",
        ] {
            let controls = layout(page);
            let bottom = if ["Review", "Problems"].contains(&page) {
                TAB.1
            } else {
                i32::MAX
            };
            for (i, (name, _, _, a)) in controls.iter().enumerate() {
                assert!(a.0 >= 8 && a.0 + a.2 <= 528, "{page} {name}");
                assert!(a.1 + a.3 <= bottom, "{page} {name}");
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
