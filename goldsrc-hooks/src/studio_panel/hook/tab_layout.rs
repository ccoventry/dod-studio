//! Lays each tab's controls out for the tab's size, every frame, by
//! `tab_fit`'s rules. The empty slots follow them too, so what is borrowed
//! into a slot does: the console's history grows with the window.

use std::sync::atomic::{AtomicI32, Ordering};

use super::*;

/// How big the window is laid out now, in percent of its layout files.
static PERCENT: AtomicI32 = AtomicI32::new(100);

/// `px` of a layout file, at the size the window is laid out at now.
pub(super) fn enlarged(px: i32) -> i32 {
    tab_fit::enlarged(px, PERCENT.load(Ordering::Acquire))
}

/// How tall the text in the tabs' boxes is, 0 until a tab with one was shown:
/// a box has no font before that.
static TEXT_TALL: AtomicI32 = AtomicI32::new(0);
/// A text box of each tab that has one, by the tab's place in [`PAGES`].
const TEXT_BOXES: [(usize, &str); 4] = [
    (PLAYBACK_PAGE, "GotoTime"),
    (DEMOS_PAGE, "DemoFilter"),
    (STREAKS_PAGE, "StreakPlayer"),
    (REVIEW_PAGE, "ReviewNote"),
];

/// Reads [`TEXT_TALL`] from the tab showing. Measured rather than worked out
/// from the screen's height, since a `TrackerScheme.res` can turn the growth
/// off: Studio's own setting for the menus' size writes one (#985).
unsafe fn measure_text(vgui: &Vgui) -> i32 {
    unsafe {
        for (index, name) in TEXT_BOXES {
            let page = vpanel_of(PAGE_OBJECTS[index].load(Ordering::Acquire) as *mut c_void);
            if page != 0
                && vgui.visible(page)
                && let Some(tall) = review_form::box_font(vgui, page, name).tall()
            {
                TEXT_TALL.store(tall, Ordering::Release);
            }
        }
        TEXT_TALL.load(Ordering::Acquire)
    }
}

/// Works out how big to lay the window out. Runs every frame, before the tab
/// strip and the help line are placed.
pub(super) unsafe fn update_size(vgui: &Vgui, frame_vp: Vpanel) {
    unsafe {
        let (_, _, wide, tall) = vgui.rect(frame_vp);
        let percent = match (gameui(), designed_size()) {
            (Ok((_, build)), Some(design)) if build.font_scales_with_screen => {
                tab_fit::layout_percent(measure_text(vgui), design, (wide, tall))
            }
            _ => 100,
        };
        if PERCENT.swap(percent, Ordering::AcqRel) != percent {
            crate::debug::report(&format!(
                "studio_panel: a {wide}x{tall} window, laid out at {percent}%"
            ));
        }
    }
}

/// Places every tab's controls. Writes only what differs.
pub(super) unsafe fn fit_pages(vgui: &Vgui, lent: &mut Lent) {
    unsafe {
        let percent = PERCENT.load(Ordering::Acquire);
        for (index, stored) in PAGE_OBJECTS.iter().enumerate() {
            let page = vpanel_of(stored.load(Ordering::Acquire) as *mut c_void);
            if page == 0 {
                continue;
            }
            let (_, _, w, h) = vgui.rect(page);
            if w <= 0 || h <= 0 {
                continue;
            }
            let scroll = lent.settings_scroll;
            let Some(design) = lent.designs.iter_mut().find(|d| d.page == page) else {
                continue;
            };
            if index == SETTINGS_PAGE {
                let controls: Vec<_> = design
                    .controls
                    .iter()
                    .map(|&(c, at)| (c, tab_fit::enlarged_rect(at, percent)))
                    .collect();
                let (scroll, content) = place_settings(vgui, &controls, scroll, w, h);
                if design.logged != Some((w, h)) {
                    design.logged = Some((w, h));
                    crate::debug::report(&format!(
                        "studio_panel: tab Settings is {w}x{h}, its rows {content} tall ({})",
                        if content > h - load_strip::inset() {
                            "it scrolls"
                        } else {
                            "all in view"
                        }
                    ));
                }
                lent.settings_scroll = scroll;
                continue;
            }
            if design.size.is_none() {
                design.size = designed_tab(vgui, (w, h));
            }
            let Some(size) = design.size else { continue };
            // The loading strip takes the top of the tab (#797): fit the
            // controls to the rest and move them down under it.
            let inset = load_strip::inset();
            let controls: Vec<tab_fit::Control> = design
                .controls
                .iter()
                .map(|&(control, at)| {
                    let name = vgui.name(control);
                    tab_fit::Control {
                        at,
                        fills_height: FILL_HEIGHT.contains(&name.as_str()),
                        keeps_size: ENABLE_BUTTONS.iter().any(|(b, _, _)| *b == name),
                    }
                })
                .collect();
            let placed = tab_fit::fit_tab(&controls, size, (w, (h - inset).max(1)), percent);
            for (&(control, _), at) in design.controls.iter().zip(placed) {
                vgui.place(control, (at.0, at.1 + inset, at.2, at.3));
            }
            if design.logged != Some((w, h)) {
                design.logged = Some((w, h));
                crate::debug::report(&format!(
                    "studio_panel: tab {} is {w}x{h}, laid out for {}x{}",
                    vgui.name(page),
                    size.0,
                    size.1
                ));
            }
        }
    }
}

/// The size of a tab, `now` in size, in a window as big as its `.res` laid it
/// out: #410 may have resized the window already. `None` until the sheet has
/// laid the tab out, nearly as wide as itself, and as tall less the tab row.
unsafe fn designed_tab(vgui: &Vgui, now: (i32, i32)) -> Option<(i32, i32)> {
    unsafe {
        let (_, window) = window(vgui)?;
        let (_, _, wide, tall) = vgui.rect(window);
        let (design_wide, design_tall) = designed_size()?;
        let sheet = vpanel_of(SHEET.load(Ordering::Acquire) as *mut c_void);
        let (_, _, sheet_wide, sheet_tall) = vgui.rect(sheet);
        if now.0 < sheet_wide - 24 || now.1 < sheet_tall - enlarged(64) {
            return None;
        }
        // The help line takes more of an enlarged window than of the design.
        let help = enlarged(HELP_TALL) - HELP_TALL;
        Some((
            now.0 - (wide - design_wide),
            now.1 + help - (tall - design_tall),
        ))
    }
}
