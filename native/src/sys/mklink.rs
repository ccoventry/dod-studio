//! `cmd /C mklink /J`, which the capture batch links its folders with
//! (#1846).
//!
//! `mklink` is a `cmd` built-in with its own switch parser: any argument
//! piece that starts with `/` is read as a switch, so a capture folder typed
//! as `G:/captures/test` stopped the batch with "Parameter format not correct -
//! "captures"". Windows takes `/` and `\` alike everywhere else, so a typed
//! folder is accepted, shows as found, and only failed here.

use std::path::Path;

/// Why [`link_junction`] made no link.
#[derive(Debug)]
pub enum MklinkError {
    /// A path is empty or not valid UTF-8, so it can't go on `cmd`'s line.
    UnusablePath,
    /// `cmd` could not be started.
    NotRun(std::io::Error),
    /// `mklink` ran and refused; what it printed.
    Failed(String),
}

/// Makes `link` a junction to `target` with `cmd /C mklink /J`, both paths
/// written by [`mklink_path`]. `cmd` runs with no window: Studio has no
/// console of its own, so without `CREATE_NO_WINDOW` Windows opens one for
/// each link, and a batch makes its links just before it starts the game
/// (#2229).
pub fn link_junction(link: &Path, target: &Path) -> Result<(), MklinkError> {
    let (Some(link_str), Some(target_str)) = (mklink_path(link), mklink_path(target)) else {
        return Err(MklinkError::UnusablePath);
    };
    let mut cmd = std::process::Command::new("cmd");
    cmd.args(["/C", "mklink", "/J", &link_str, &target_str]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(super::CREATE_NO_WINDOW);
    }
    match cmd.output() {
        Ok(out) if out.status.success() => Ok(()),
        Ok(out) => Err(MklinkError::Failed(
            String::from_utf8_lossy(&out.stderr).trim().to_string(),
        )),
        Err(e) => Err(MklinkError::NotRun(e)),
    }
}

/// `path` as `mklink /J` takes it: every `/` turned into `\`, and a trailing
/// separator dropped (Rust quotes a path with a space in it, and a quoted
/// argument that ends in `\` reaches `cmd` with that `\` doubled). A root
/// (`G:\`, `\\?\Volume{...}\`, `\\server\share\`) keeps its `\`: without it
/// `\\?\Volume{...}` names the volume device, not its root folder, and the
/// link `mklink` makes to it can't be opened. `None` when the path is empty
/// or not valid UTF-8.
pub fn mklink_path(path: &Path) -> Option<String> {
    let text = path.to_str()?;
    let mut fixed = text.replace('/', "\\");
    while fixed.ends_with('\\') && Path::new(&fixed).parent().is_some() {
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

    /// A volume with no drive letter, named the way `mountvol` prints it:
    /// its root keeps the `\`, a folder on it loses it.
    #[test]
    fn a_volume_guid_root_keeps_its_separator() {
        let root = r"\\?\Volume{8a04a634-0000-0000-0000-100000000000}\";
        assert_eq!(mklink_path(Path::new(root)).as_deref(), Some(root));
        assert_eq!(
            mklink_path(Path::new(&format!("{root}caps\\"))).as_deref(),
            Some(r"\\?\Volume{8a04a634-0000-0000-0000-100000000000}\caps")
        );
    }

    #[test]
    fn a_unc_path_typed_with_forward_slashes_reads_as_unc() {
        assert_eq!(
            mklink_path(Path::new("//server/share/takes/")).as_deref(),
            Some(r"\\server\share\takes")
        );
        assert_eq!(
            mklink_path(Path::new("//server/share/")).as_deref(),
            Some(r"\\server\share\")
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
    }

    #[test]
    fn a_bare_root_is_kept() {
        assert_eq!(mklink_path(Path::new("/")).as_deref(), Some(r"\"));
    }
}
