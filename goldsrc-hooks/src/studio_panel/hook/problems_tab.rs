//! The Problems tab (#1602): what went wrong in this game, from
//! `notice.rs`, one line each, and how many are new in the tab's own name.
//!
//! Nothing here opens the window: the tab waits to be looked at. While it is
//! on the screen its problems are seen, so the count goes; one that comes
//! with another tab open, or the menu closed, counts again.

use lock_recover::lock_or_recover;
use std::ffi::CString;
use std::sync::atomic::{AtomicU32, Ordering};

use super::*;

/// The tab's list, laid out by `Problems.res`.
const LIST: &str = "ProblemList";

/// The button in the tab strip, or 0 before the window is built.
static TAB: AtomicU32 = AtomicU32::new(0);
/// The tab button and the name last put on it.
static NAMED: std::sync::Mutex<(Vpanel, String)> = std::sync::Mutex::new((0, String::new()));
/// The list and the version of its text last put in it.
static SHOWN: std::sync::Mutex<Option<(Vpanel, u32)>> = std::sync::Mutex::new(None);

/// GameUI's class for a tab's button, a `Button` and so a `Label`, as MSVC's
/// type information names it.
const TAB_CLASS: &str = ".?AVPageTab@vgui2@@";

/// Notes the strip's button for this tab: the child of `sheet` that adding
/// `page` made, those `before` aside. Only a button of the known class is
/// ever renamed: on any other the name's call could be anything.
pub(super) unsafe fn note_tab(vgui: &Vgui, sheet: Vpanel, before: &[Vpanel], page: Vpanel) {
    unsafe {
        let tab = vgui
            .child_list(sheet)
            .into_iter()
            .filter(|c| !before.contains(c) && *c != page)
            .find(|&c| {
                let object = vgui.object(c);
                !object.is_null()
                    && crate::hudelement::rtti_class_name(*(object as *const usize)).as_deref()
                        == Some(TAB_CLASS)
            });
        if tab.is_none() {
            crate::debug::report(
                "studio_panel: the Problems tab's button wasn't found, so its name shows no count",
            );
        }
        TAB.store(tab.unwrap_or(0), Ordering::Release);
        *lock_or_recover(&NAMED) = (0, String::new());
        *lock_or_recover(&SHOWN) = None;
    }
}

/// Runs every frame while the window shows.
pub(super) unsafe fn update(vgui: &Vgui) {
    unsafe {
        let page = vpanel_of(PAGE_OBJECTS[PROBLEMS_PAGE].load(Ordering::Acquire) as *mut c_void);
        if page == 0 {
            return;
        }
        if vgui.shown(page) {
            crate::notice::tab_seen();
            fill(vgui, page);
        }
        name_tab(vgui, &problems_title(crate::notice::new_problems()));
    }
}

/// Puts the problems in the list when they changed.
unsafe fn fill(vgui: &Vgui, page: Vpanel) {
    unsafe {
        let Some(list) = vgui.child_named(page, LIST) else {
            return;
        };
        let version = crate::notice::problems_version();
        let mut shown = lock_or_recover(&SHOWN);
        if *shown == Some((list, version)) {
            return;
        }
        let object = vgui.object(list);
        let (false, Ok((base, build))) = (object.is_null(), gameui()) else {
            return;
        };
        let wide: Vec<u16> = crate::notice::problems_text()
            .encode_utf16()
            .chain([0])
            .collect();
        let set_text: SetWideTextFn = std::mem::transmute(base + build.rich_text_set_text_wide);
        set_text(object, wide.as_ptr());
        *shown = Some((list, version));
    }
}

/// Names the tab, and makes it wide enough for the longest name it can have:
/// the strip sizes a tab to its name only as it is made, and cuts a longer
/// one off. One width, so nothing moves as the count changes.
unsafe fn name_tab(vgui: &Vgui, title: &str) {
    unsafe {
        let tab = TAB.load(Ordering::Acquire);
        if tab == 0 {
            return;
        }
        let object = vgui.object(tab);
        if object.is_null() {
            return;
        }
        let mut named = lock_or_recover(&NAMED);
        if named.0 != tab || named.1 != title {
            if let Ok(text) = CString::new(title) {
                let set_text: SetTextFn = slot(object, LABEL_SLOT_SET_TEXT);
                set_text(object, text.as_ptr());
            }
            *named = (tab, title.to_string());
        }
        let (x, y, wide, tall) = vgui.rect(tab);
        let longest = problems_title(crate::notice::PROBLEMS_KEPT);
        let needed = tab_wide(&longest, text_scale::text_scale(vgui));
        if wide < needed {
            vgui.place(tab, (x, y, needed, tall));
        }
    }
}
