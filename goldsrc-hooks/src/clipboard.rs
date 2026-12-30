//! Puts text on the Windows clipboard.

use std::ffi::c_void;

use windows_sys::Win32::Foundation::GlobalFree;
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};

const CF_UNICODETEXT: u32 = 13;
/// Another program (a clipboard manager) can hold the clipboard for a moment:
/// how often to ask for it, and how long to wait in between. Short enough
/// that a click never visibly stops the game.
const TRIES: u32 = 5;
const WAIT: std::time::Duration = std::time::Duration::from_millis(5);

#[link(name = "user32")]
unsafe extern "system" {
    fn OpenClipboard(owner: *mut c_void) -> i32;
    fn EmptyClipboard() -> i32;
    fn SetClipboardData(format: u32, memory: *mut c_void) -> *mut c_void;
    fn CloseClipboard() -> i32;
    fn GetActiveWindow() -> *mut c_void;
}

/// Replaces what is on the clipboard with `text`. Call it on the game's own
/// thread: the clipboard's owner is that thread's active window.
pub(crate) fn set_text(text: &str) -> Result<(), String> {
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    // Safety: plain Win32 calls; the clipboard is closed on every path once
    // it is open.
    unsafe {
        let owner = GetActiveWindow();
        let open = (0..TRIES).any(|attempt| {
            if attempt > 0 {
                std::thread::sleep(WAIT);
            }
            OpenClipboard(owner) != 0
        });
        if !open {
            return Err("another program is using the clipboard".to_string());
        }
        let result = if EmptyClipboard() == 0 {
            Err(last_error("could not empty the clipboard"))
        } else {
            put(&wide)
        };
        CloseClipboard();
        result
    }
}

/// Hands `wide`, with its closing 0, to the open clipboard.
///
/// # Safety
/// The clipboard is open and was emptied by this thread.
unsafe fn put(wide: &[u16]) -> Result<(), String> {
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of_val(wide));
        if memory.is_null() {
            return Err(last_error("no memory for the clipboard"));
        }
        let to = GlobalLock(memory).cast::<u16>();
        if to.is_null() {
            let why = last_error("no memory for the clipboard");
            GlobalFree(memory);
            return Err(why);
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), to, wide.len());
        GlobalUnlock(memory);
        // The clipboard owns the memory once it takes it.
        if SetClipboardData(CF_UNICODETEXT, memory).is_null() {
            let why = last_error("the clipboard refused the text");
            GlobalFree(memory);
            return Err(why);
        }
    }
    Ok(())
}

fn last_error(what: &str) -> String {
    format!("{what}: {}", std::io::Error::last_os_error())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetClipboardData(format: u32) -> *mut c_void;
    }

    #[test]
    #[ignore = "replaces what is on the clipboard"]
    fn text_put_on_the_clipboard_reads_back() {
        let text = "hud_draw 0\r\nds_hd_style ultrasharp\r\n";
        set_text(text).unwrap();
        // Safety: the clipboard holds the text `set_text` put there, 0-ended,
        // and its memory stays put while the clipboard is open.
        let read = unsafe {
            assert_ne!(OpenClipboard(std::ptr::null_mut()), 0);
            let memory = GetClipboardData(CF_UNICODETEXT);
            let from = GlobalLock(memory).cast::<u16>();
            let wide: Vec<u16> = (0..)
                .map(|i| *from.add(i))
                .take_while(|&c| c != 0)
                .collect();
            GlobalUnlock(memory);
            CloseClipboard();
            String::from_utf16(&wide).unwrap()
        };
        assert_eq!(read, text);
    }
}
