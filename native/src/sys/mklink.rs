//! Paths for `cmd /C mklink /J`, which the capture batch links its folders
//! with (#1846).
//!
//! `mklink` is a `cmd` built-in with its own switch parser: any argument
//! piece that starts with `/` is read as a switch, so a capture folder typed
//! as `G:/captures/test` stops the batch with "Parameter format not correct -
//! "captures"". Windows takes `/` and `\` alike everywhere else, so a typed
//! folder is accepted, shows as found, and only fails here.

use std::path::Path;

/// `path` as `mklink /J` takes it: every `/` turned into `\`, and a trailing
/// separator dropped (Rust quotes a path with a space in it, and a quoted
/// argument that ends in `\` reaches `cmd` with that `\` doubled). A drive
/// root keeps its `\`. `None` when the path is empty or not valid UTF-8.
pub fn mklink_path(path: &Path) -> Option<String> {
    let text = path.to_str()?;
    let mut fixed = text.replace('/', "\\");
    while fixed.len() > 1 && fixed.ends_with('\\') && !fixed.ends_with(":\\") {
        fixed.pop();
    }
    (!fixed.is_empty()).then_some(fixed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forward_slashes_become_backslashes() {
        assert_eq!(
            mklink_path(Path::new("G:/captures/test")).as_deref(),
            Some(r"G:\captures\test")
        );
    }

    #[test]
    fn mixed_slashes_and_a_folder_joined_on_become_one_kind() {
        let joined = Path::new("G:/captures/test/").join("session_1");
        assert_eq!(
            mklink_path(&joined).as_deref(),
            Some(r"G:\captures\test\session_1")
        );
    }

    #[test]
    fn a_trailing_separator_is_dropped_but_a_drive_root_keeps_it() {
        assert_eq!(
            mklink_path(Path::new(r"G:\My Captures\")).as_deref(),
            Some(r"G:\My Captures")
        );
        assert_eq!(
            mklink_path(Path::new("G:/My Captures//")).as_deref(),
            Some(r"G:\My Captures")
        );
        assert_eq!(mklink_path(Path::new("G:/")).as_deref(), Some(r"G:\"));
        assert_eq!(mklink_path(Path::new(r"G:\")).as_deref(), Some(r"G:\"));
    }

    #[test]
    fn a_unc_path_typed_with_forward_slashes_reads_as_unc() {
        assert_eq!(
            mklink_path(Path::new("//server/share/takes/")).as_deref(),
            Some(r"\\server\share\takes")
        );
    }

    #[test]
    fn a_backslash_path_is_unchanged() {
        assert_eq!(
            mklink_path(Path::new(r"C:\Program Files (x86)\Steam\dod_pool_0")).as_deref(),
            Some(r"C:\Program Files (x86)\Steam\dod_pool_0")
        );
    }

    #[test]
    fn an_empty_path_is_refused() {
        assert_eq!(mklink_path(Path::new("")), None);
        assert_eq!(mklink_path(Path::new("/")).as_deref(), Some(r"\"));
    }
}
