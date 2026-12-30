//! Lays the window out, every frame: its parts by `regions`' rules, and each
//! page's controls for the page's size by `tab_fit`'s. The empty slots follow
//! them too, so what is borrowed into a slot does: the console's history grows
//! with the window.

use std::sync::atomic::{AtomicI32, Ordering};

use super::*;

/// How big the window is laid out now, in percent of its layout files.
static PERCENT: AtomicI32 = AtomicI32::new(100);

/// `px` of a layout file, at the size the window is laid out at now.
pub(super) fn enlarged(px: i32) -> i32 {
    tab_fit::enlarged(px, PERCENT.load(Ordering::Acquire))
}

/// How tall each part is at `percent`: the playback controls and the console
/// as tall as their layouts, which the player may have edited.
pub(super) unsafe fn heights(vgui: &Vgui, lent: &Lent, percent: i32) -> regions::Heights {
    let content = |index: usize| {
        let page = unsafe { vpanel_of(PAGE_OBJECTS[index].load(Ordering::Acquire) as *mut c_void) };
        lent.designs
            .iter()
            .find(|d| d.page == page)
            .map(|d| d.controls.as_slice())
            .unwrap_or_default()
    };
    let tall = |controls: &[(Vpanel, Rect)]| {
        let places: Vec<Rect> = controls.iter().map(|c| c.1).collect();
        tab_fit::layout_tall(&places)
    };
    let console = content(CONSOLE_PAGE);
    let history = console
        .iter()
        .find(|c| unsafe { vgui.name(c.0) } == HISTORY_SLOT)
        .map_or(0, |c| c.1.3);
    let e = |px| tab_fit::enlarged(px, percent);
    regions::Heights {
        playback: e(tall(content(PLAYBACK_PAGE))),
        tabs: e(TABS_TALL),
        grip: e(GRIP_TALL),
        console: e(tall(console)) - e(history),
        help: e(HELP_TALL),
        margin: SHEET_MARGIN,
    }
}

/// Places the window's parts, the sheet as `PropertyDialog::PerformLayout`
/// does its own, and returns where they are. Writes only what differs.
pub(super) unsafe fn place_parts(vgui: &Vgui, frame: *mut c_void, lent: &Lent) -> regions::Regions {
    unsafe {
        let frame_vp = vpanel_of(frame);
        update_size(vgui, frame_vp);
        let tall = heights(vgui, lent, PERCENT.load(Ordering::Acquire));
        let parts = regions::regions(client_area(frame), tall, console_grip::share());
        for (object, at) in [
            (&PAGE_OBJECTS[PLAYBACK_PAGE], parts.playback),
            (&SHEET, parts.tabs),
            (&PAGE_OBJECTS[CONSOLE_PAGE], parts.console),
        ] {
            let vp = vpanel_of(object.load(Ordering::Acquire) as *mut c_void);
            if vp != 0 {
                vgui.place(vp, at);
            }
        }
        for (name, at) in [
            (
                CONSOLE_GRIP,
                regions::grip_bounds(parts.grip, enlarged(GRIP_WIDE)),
            ),
            (HELP_LINE, parts.help),
        ] {
            if let Some(vp) = vgui.child_named(frame_vp, name) {
                vgui.place(vp, at);
            }
        }
        parts
    }
}

const GRIP_WIDE: i32 = 60;

/// Works out how big to lay the window out. Runs every frame, before its
/// parts are placed.
unsafe fn update_size(vgui: &Vgui, frame_vp: Vpanel) {
    unsafe {
        let (_, _, wide, tall) = vgui.rect(frame_vp);
        let text = text_scale::text_scale(vgui);
        let percent = designed_size().map_or(100, |design| {
            tab_fit::layout_percent(text, design, (wide, tall))
        });
        if PERCENT.swap(percent, Ordering::AcqRel) != percent {
            crate::debug::report(&format!(
                "studio_panel: a {wide}x{tall} window, laid out at {percent}%"
            ));
        }
    }
}

/// Places every page's controls. Writes only what differs. `history` is how
/// tall the console's history is, 0 when it is folded away.
pub(super) unsafe fn fit_pages(vgui: &Vgui, lent: &mut Lent, history: i32) {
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
            // The loading strip takes the top of the tab (#797): fit the
            // controls to the rest and move them down under it.
            let inset = if is_tab(index) {
                load_strip::inset()
            } else {
                0
            };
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
            let placed = tab_fit::fit_tab(&controls, (w, (h - inset).max(1)), percent);
            for (&(control, drawn), at) in design.controls.iter().zip(placed) {
                let at = if history == 0 && vgui.name(control) == HISTORY_SLOT {
                    // Folded: past the top of the page, where it isn't drawn.
                    (at.0, -2 * drawn.3, at.2, drawn.3)
                } else {
                    (at.0, at.1 + inset, at.2, at.3)
                };
                vgui.place(control, at);
            }
            if design.logged != Some((w, h)) {
                design.logged = Some((w, h));
                crate::debug::report(&format!(
                    "studio_panel: page {} is {w}x{h}",
                    vgui.name(page)
                ));
            }
        }
    }
}
