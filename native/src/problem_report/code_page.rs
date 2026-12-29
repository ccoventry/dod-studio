//! Text in the 8-bit ANSI code page, as a GoldSrc process holds it.

/// `text` in the ANSI code page as Windows writes it there for a program, or
/// `None` when it has no form there or the same one as in UTF-8.
pub(super) fn ansi_form(text: &str) -> Option<Vec<u8>> {
    platform::encode(text).filter(|ansi| ansi != text.as_bytes())
}

/// The text that `bytes` are in UTF-8, or else in the ANSI code page.
pub(super) fn decoded(bytes: &[u8]) -> Option<String> {
    match std::str::from_utf8(bytes) {
        Ok(text) => Some(text.to_string()),
        Err(_) => platform::decode(bytes),
    }
}

#[cfg(windows)]
mod platform {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn WideCharToMultiByte(
            code_page: u32,
            flags: u32,
            wide: *const u16,
            wide_len: i32,
            multi: *mut u8,
            multi_len: i32,
            default_char: *const u8,
            used_default: *mut i32,
        ) -> i32;
        fn MultiByteToWideChar(
            code_page: u32,
            flags: u32,
            multi: *const u8,
            multi_len: i32,
            wide: *mut u16,
            wide_len: i32,
        ) -> i32;
    }

    /// The ANSI code page (`CP_ACP`).
    const CP_ACP: u32 = 0;
    /// Fails on bytes that are no text in the code page
    /// (`MB_ERR_INVALID_CHARS`).
    const FAIL_ON_INVALID: u32 = 8;

    pub(super) fn encode(text: &str) -> Option<Vec<u8>> {
        let wide: Vec<u16> = text.encode_utf16().collect();
        let wide_len = i32::try_from(wide.len()).ok().filter(|&n| n > 0)?;
        let mut out = vec![0u8; wide.len() * 4];
        let mut used_default = 0i32;
        // SAFETY: both buffers are valid for the lengths passed.
        let len = unsafe {
            WideCharToMultiByte(
                CP_ACP,
                0,
                wide.as_ptr(),
                wide_len,
                out.as_mut_ptr(),
                i32::try_from(out.len()).ok()?,
                std::ptr::null(),
                &mut used_default,
            )
        };
        let len = usize::try_from(len).ok().filter(|&n| n > 0)?;
        (used_default == 0).then(|| out[..len].to_vec())
    }

    pub(super) fn decode(bytes: &[u8]) -> Option<String> {
        let len = i32::try_from(bytes.len()).ok().filter(|&n| n > 0)?;
        // A character takes one byte or more there, and one unit in UTF-16.
        let mut out = vec![0u16; bytes.len()];
        // SAFETY: both buffers are valid for the length passed.
        let len = unsafe {
            MultiByteToWideChar(
                CP_ACP,
                FAIL_ON_INVALID,
                bytes.as_ptr(),
                len,
                out.as_mut_ptr(),
                len,
            )
        };
        let len = usize::try_from(len).ok().filter(|&n| n > 0)?;
        String::from_utf16(&out[..len]).ok()
    }
}

/// Latin-1, for the tests on a system without code pages.
#[cfg(not(windows))]
mod platform {
    pub(super) fn encode(text: &str) -> Option<Vec<u8>> {
        text.chars().map(|c| u8::try_from(c).ok()).collect()
    }

    pub(super) fn decode(bytes: &[u8]) -> Option<String> {
        Some(bytes.iter().copied().map(char::from).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_comes_back_from_the_code_page_as_it_was() {
        for text in ["zoé", "über", "plain"] {
            // A PC's code page need not hold the letter: then Windows writes a
            // plain one, or there is no form.
            if let Some(ansi) = ansi_form(text).filter(|a| !a.is_ascii()) {
                assert_ne!(ansi, text.as_bytes());
                assert_eq!(decoded(&ansi).as_deref(), Some(text));
            }
            assert_eq!(decoded(text.as_bytes()).as_deref(), Some(text));
        }
        assert_eq!(ansi_form("plain"), None);
    }
}
