//! Moving a file without replacing one already at the new name: the map
//! builds' placement (#1547) and the in-place protocol-47 conversion (#1553),
//! where `std::fs::rename` replacing a file would lose someone's demo or map.

use std::path::Path;

/// Moves `from` to `to`, failing with `AlreadyExists` when `to` exists:
/// Windows' `MoveFileExW` without `MOVEFILE_REPLACE_EXISTING` (std's rename
/// replaces).
#[cfg(windows)]
pub fn move_no_replace(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    unsafe extern "system" {
        fn MoveFileExW(existing: *const u16, new: *const u16, flags: u32) -> i32;
    }
    const MOVEFILE_WRITE_THROUGH: u32 = 0x8;
    let wide = |p: &Path| -> Vec<u16> {
        long_path_form(p)
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect()
    };
    let (from_w, to_w) = (wide(from), wide(to));
    // SAFETY: both are NUL-terminated wide strings that outlive the call.
    let moved = unsafe { MoveFileExW(from_w.as_ptr(), to_w.as_ptr(), MOVEFILE_WRITE_THROUGH) };
    if moved != 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// `path` in the `\\?\` form Win32 calls take past `MAX_PATH` (260
/// characters), which std's own file calls add for themselves but a direct
/// `MoveFileExW` does not: a demo deep in a folder tree would otherwise fail
/// to move while std reads it fine. Only an absolute drive or UNC path is
/// changed, with its separators made backslashes (the prefix turns off
/// Windows' own clean-up of the path); anything else is left as given.
#[cfg(windows)]
fn long_path_form(path: &Path) -> std::path::PathBuf {
    let text = path.to_string_lossy().replace('/', "\\");
    if text.starts_with(r"\\?\") || text.split('\\').any(|part| part == "." || part == "..") {
        return path.to_path_buf();
    }
    let bytes = text.as_bytes();
    if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && &bytes[1..3] == b":\\" {
        return std::path::PathBuf::from(format!(r"\\?\{text}"));
    }
    match text.strip_prefix(r"\\") {
        Some(unc) => std::path::PathBuf::from(format!(r"\\?\UNC\{unc}")),
        None => path.to_path_buf(),
    }
}

#[cfg(not(windows))]
pub fn move_no_replace(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::hard_link(from, to).and_then(|()| std::fs::remove_file(from))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    #[test]
    fn the_move_without_replace_never_overwrites() {
        let dir = Scratch::new("file_move");
        let (from, to) = (dir.join("part"), dir.join("slot.bsp"));
        std::fs::write(&from, b"ours").unwrap();
        std::fs::write(&to, b"theirs").unwrap();
        let err = move_no_replace(&from, &to).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(&to).unwrap(), b"theirs");
        std::fs::remove_file(&to).unwrap();
        move_no_replace(&from, &to).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"ours");
    }

    /// A file whose path is longer than `MAX_PATH` moves like any other.
    #[test]
    fn a_path_past_max_path_still_moves() {
        let dir = Scratch::new("file_move_long");
        let mut deep = dir.path().to_path_buf();
        while deep.as_os_str().len() < 300 {
            deep.push("a folder name forty characters long here");
        }
        std::fs::create_dir_all(&deep).unwrap();
        let (from, to) = (deep.join("match.dem"), deep.join("match_p47.dem"));
        std::fs::write(&from, b"demo").unwrap();
        move_no_replace(&from, &to).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"demo");
        assert!(!from.exists());
    }

    #[cfg(windows)]
    #[test]
    fn only_absolute_paths_take_the_long_form() {
        let form = |p: &str| long_path_form(Path::new(p)).to_string_lossy().to_string();
        assert_eq!(form("C:/d/a.dem"), r"\\?\C:\d\a.dem");
        assert_eq!(form(r"\\nas\share\a.dem"), r"\\?\UNC\nas\share\a.dem");
        assert_eq!(form(r"\\?\C:\d\a.dem"), r"\\?\C:\d\a.dem");
        assert_eq!(form("rel/a.dem"), "rel/a.dem");
        assert_eq!(form(r"C:\d\..\a.dem"), r"C:\d\..\a.dem");
    }
}
