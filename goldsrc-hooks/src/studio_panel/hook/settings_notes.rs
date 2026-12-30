//! The two lines at the top of the Settings tab that change (#1825): the
//! note, which also says what Copy and Reset just did, and how many settings
//! saved by an earlier version aren't used any more.

use lock_recover::lock_or_recover;
use std::ffi::CString;

use super::*;
use crate::settings_tab::{NOTE_LABEL, SAVED_NOTE};

/// Each line's label and the text last put on it: a rebuilt window's new
/// labels are written again.
static SHOWN: std::sync::Mutex<[(Vpanel, String); 2]> =
    std::sync::Mutex::new([(0, String::new()), (0, String::new())]);

/// Writes each line whose text changed. Runs every frame while the window
/// shows. An edited layout without the labels is left as it is.
pub(super) unsafe fn update(vgui: &Vgui) {
    let lines = [
        (NOTE_LABEL, note()),
        (SAVED_NOTE, format!("{}.", unused_text(unused_count()))),
    ];
    let mut shown = lock_or_recover(&SHOWN);
    unsafe {
        let page = vpanel_of(PAGE_OBJECTS[SETTINGS_PAGE].load(Ordering::Acquire) as *mut c_void);
        if page == 0 || !vgui.visible(page) {
            return;
        }
        for ((name, text), last) in lines.into_iter().zip(shown.iter_mut()) {
            let Some(label) = vgui.child_named(page, name) else {
                continue;
            };
            if last.0 == label && last.1 == text {
                continue;
            }
            let object = vgui.object(label);
            let (false, Ok(c_text)) = (object.is_null(), CString::new(text.as_str())) else {
                continue;
            };
            let set_text: SetTextFn = slot(object, LABEL_SLOT_SET_TEXT);
            set_text(object, c_text.as_ptr());
            *last = (label, text);
        }
    }
}
