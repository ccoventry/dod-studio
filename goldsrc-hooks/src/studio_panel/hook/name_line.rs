//! Writes the playing demo's name over the playback controls (#899).

use std::ffi::CString;

use lock_recover::lock_or_recover;

use super::*;

/// The label and the text last written on it: a rebuilt window's label is
/// written again.
static SHOWN: std::sync::Mutex<(Vpanel, String)> = std::sync::Mutex::new((0, String::new()));

/// Pixels a character takes at most on average, in a layout at its own size:
/// the label cuts off what is past its end, which is where names differ.
const CHARACTER_WIDE: i32 = 8;

/// Runs every frame while the window shows.
pub(super) unsafe fn update(vgui: &Vgui) {
    unsafe {
        let page = vpanel_of(PAGE_OBJECTS[PLAYBACK_PAGE].load(Ordering::Acquire) as *mut c_void);
        // A layout edited before #899 has no such line.
        let Some(label) = vgui.child_named(page, demo_name::DEMO_NAME) else {
            return;
        };
        let room = vgui.rect(label).2 / tab_layout::enlarged(CHARACTER_WIDE).max(1);
        let playing = crate::engine::playing_demo() || load_progress::demo_percent().is_some();
        let name = crate::demo_reload::current_demo();
        let text = demo_name::line(playing, name.as_deref(), room.max(0) as usize);
        let mut shown = lock_or_recover(&SHOWN);
        if shown.0 == label && shown.1 == text {
            return;
        }
        let object = vgui.object(label);
        if let (false, Ok(c_text)) = (object.is_null(), CString::new(text.as_str())) {
            let set_text: SetTextFn = slot(object, LABEL_SLOT_SET_TEXT);
            set_text(object, c_text.as_ptr());
        }
        *shown = (label, text);
    }
}
