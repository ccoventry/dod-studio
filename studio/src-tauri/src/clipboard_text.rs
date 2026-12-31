// clipboard_text.rs
// The clipboard's text, for Paste in the text boxes' right-click menu
// (`text_box_menu.js`, #1111). Ctrl+V doesn't come here: the browser does it.
// The page can't read the clipboard itself without WebView2 asking for a
// permission first, so Studio reads it.

/// The clipboard's text, or `None` when it holds something else or nothing.
/// Fails when another program keeps the clipboard to itself, and off Windows.
#[tauri::command(async)]
pub fn clipboard_text() -> Result<Option<String>, String> {
    #[cfg(windows)]
    {
        win::read_text()
    }
    #[cfg(not(windows))]
    {
        Err(crate::messages::clipboard::CLIPBOARD_WINDOWS_ONLY.to_string())
    }
}

/// The text of a `CF_UNICODETEXT` block: up to its terminator, since the block
/// is often larger than the text in it.
#[cfg(any(windows, test))]
fn text_of(units: &[u16]) -> String {
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

#[cfg(windows)]
mod win {
    use super::text_of;
    use crate::messages::clipboard as messages;
    use std::io::Error;
    use std::time::Duration;
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    };
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};

    /// winuser.h's CF_UNICODETEXT. Windows also offers text a program put
    /// there in another encoding in this format.
    const CF_UNICODETEXT: u32 = 13;

    /// One program holds the clipboard at a time, each for a moment: a
    /// clipboard manager reads every new copy right after it is made.
    const OPEN_TRIES: u32 = 10;
    const OPEN_WAIT: Duration = Duration::from_millis(20);

    /// The clipboard, open; closed again when dropped.
    struct Open;

    impl Open {
        fn new() -> Result<Self, String> {
            for tries_left in (0..OPEN_TRIES).rev() {
                // SAFETY: no window is needed to read; Drop closes it on this thread.
                if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
                    return Ok(Self);
                }
                if tries_left == 0 {
                    break;
                }
                std::thread::sleep(OPEN_WAIT);
            }
            Err(messages::in_use_by_another_program(Error::last_os_error()))
        }
    }

    impl Drop for Open {
        fn drop(&mut self) {
            // SAFETY: an `Open` exists only while this thread has it open.
            unsafe { CloseClipboard() };
        }
    }

    pub fn read_text() -> Result<Option<String>, String> {
        let _open = Open::new()?;
        // SAFETY: the clipboard is open on this thread until `_open` drops, so
        // the block stays valid while it is read; it is only read, up to its
        // own size, and unlocked before the clipboard closes.
        unsafe {
            if IsClipboardFormatAvailable(CF_UNICODETEXT) == 0 {
                return Ok(None);
            }
            let block = GetClipboardData(CF_UNICODETEXT);
            if block.is_null() {
                return Err(messages::could_not_read_text(Error::last_os_error()));
            }
            let start = GlobalLock(block) as *const u16;
            if start.is_null() {
                return Err(messages::could_not_read_text(Error::last_os_error()));
            }
            let len = GlobalSize(block) / size_of::<u16>();
            let text = text_of(std::slice::from_raw_parts(start, len));
            GlobalUnlock(block);
            Ok(Some(text))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::text_of;

    #[test]
    fn the_text_ends_at_its_terminator() {
        let block: Vec<u16> = "dod_anzio\0left over".encode_utf16().collect();
        assert_eq!(text_of(&block), "dod_anzio");
    }

    #[test]
    fn a_block_without_a_terminator_is_all_text() {
        let block: Vec<u16> = "é map".encode_utf16().collect();
        assert_eq!(text_of(&block), "é map");
        assert_eq!(text_of(&[]), "");
    }
}
