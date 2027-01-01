//! The folder links a capture batch makes beside `hl.exe`
//! (`dodstudio_session`, `dod_pool_N`, `_dodstudio_capture_link_N`): the junction `mklink /J`
//! makes, written through the Win32 reparse-point call (`sys::junction`)
//! rather than by running `cmd /C mklink /J` (#1915).
//!
//! `cmd` parses its line itself, so a capture folder named with `&` ran the
//! rest of its name as a command, `,` `;` and `=` stopped the batch, and `^`
//! and `%VAR%` linked another folder with no error, which left the takes
//! nowhere. The target is only made absolute, as `mklink` does, never looked
//! up on disk: `canonicalize` fails on some RAM and virtual drives and resolves
//! a `subst` drive to the folder behind it.
//!
//! A path is still written the way `mklink /J` wrote it ([`link_path`]): a
//! capture folder can be typed with `/` (#1846), and a junction's target holds
//! only `\`.

use std::path::Path;

/// Why [`link_junction`] made no link.
#[derive(Debug)]
pub enum FolderLinkError {
    /// The target is empty or not valid Unicode, so no link can name it.
    UnusablePath,
    /// Windows refused the link, or the target is on a network share.
    Failed(std::io::Error),
}

impl FolderLinkError {
    /// The activity-log line for `link` not linked to `target`.
    pub fn line(&self, link: &Path, target: &Path) -> String {
        match self {
            Self::UnusablePath => {
                crate::messages::folder_link_unusable_path(link.display(), target.display())
            }
            Self::Failed(e) => {
                crate::messages::folder_link_failed(link.display(), target.display(), e)
            }
        }
    }
}

/// Makes `link` a junction to `target`, made absolute and written by
/// [`junction_target`]. `link` must not exist yet; nothing is left there on a
/// failure.
pub fn link_junction(link: &Path, target: &Path) -> Result<(), FolderLinkError> {
    let absolute = std::path::absolute(target).map_err(|_| FolderLinkError::UnusablePath)?;
    let text = junction_target(&absolute)?;
    crate::sys::junction::create_to_text(link, &text).map_err(FolderLinkError::Failed)
}

/// `absolute` as a junction's reparse data names its target after `\??\`:
/// written by [`link_path`], with a `\\?\` or `\\.\` prefix dropped (the
/// `\??\` stands for it). A network path is refused, as `mklink /J` refuses
/// it: a junction can only point at a local drive.
pub fn junction_target(absolute: &Path) -> Result<String, FolderLinkError> {
    let text = link_path(absolute).ok_or(FolderLinkError::UnusablePath)?;
    let after_prefix = text
        .strip_prefix(r"\\?\")
        .or_else(|| text.strip_prefix(r"\\.\"));
    let local = match after_prefix {
        Some(rest) if names_a_share(rest) => None,
        Some(rest) => Some(rest.to_string()),
        None if text.starts_with(r"\\") => None,
        None => Some(text.clone()),
    };
    local.ok_or_else(|| {
        FolderLinkError::Failed(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            crate::messages::junction_to_network_path(&text),
        ))
    })
}

/// Whether `rest`, what follows a `\\?\` or `\\.\` prefix, names a network
/// share (`UNC\server\share`). Windows reads `UNC` in any case.
fn names_a_share(rest: &str) -> bool {
    rest.get(..4)
        .is_some_and(|unc| unc.eq_ignore_ascii_case(r"UNC\"))
}

/// `path` as `mklink /J` wrote it: every `/` turned into `\`, and a trailing
/// separator dropped. A root (`G:\`, `\\?\Volume{...}\`, `\\server\share\`)
/// keeps its `\`: without it `\\?\Volume{...}` names the volume device, not
/// its root folder, and a link to it can't be opened. `None` when the path is
/// empty or not valid UTF-8.
pub fn link_path(path: &Path) -> Option<String> {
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
            link_path(Path::new("G:/captures/test")).as_deref(),
            Some(r"G:\captures\test")
        );
    }

    #[test]
    fn mixed_slashes_and_a_folder_joined_on_become_one_kind() {
        let joined = Path::new("G:/captures/test/").join("session_1");
        assert_eq!(
            link_path(&joined).as_deref(),
            Some(r"G:\captures\test\session_1")
        );
    }

    #[test]
    fn a_trailing_separator_is_dropped_but_a_drive_root_keeps_it() {
        assert_eq!(
            link_path(Path::new(r"G:\My Captures\")).as_deref(),
            Some(r"G:\My Captures")
        );
        assert_eq!(
            link_path(Path::new("G:/My Captures//")).as_deref(),
            Some(r"G:\My Captures")
        );
        assert_eq!(link_path(Path::new("G:/")).as_deref(), Some(r"G:\"));
        assert_eq!(link_path(Path::new(r"G:\")).as_deref(), Some(r"G:\"));
    }

    /// A volume with no drive letter, named the way `mountvol` prints it:
    /// its root keeps the `\`, a folder on it loses it.
    #[test]
    fn a_volume_guid_root_keeps_its_separator() {
        let root = r"\\?\Volume{8a04a634-0000-0000-0000-100000000000}\";
        assert_eq!(link_path(Path::new(root)).as_deref(), Some(root));
        assert_eq!(
            link_path(Path::new(&format!("{root}caps\\"))).as_deref(),
            Some(r"\\?\Volume{8a04a634-0000-0000-0000-100000000000}\caps")
        );
    }

    #[test]
    fn a_unc_path_typed_with_forward_slashes_reads_as_unc() {
        assert_eq!(
            link_path(Path::new("//server/share/takes/")).as_deref(),
            Some(r"\\server\share\takes")
        );
        assert_eq!(
            link_path(Path::new("//server/share/")).as_deref(),
            Some(r"\\server\share\")
        );
    }

    #[test]
    fn a_backslash_path_is_unchanged() {
        assert_eq!(
            link_path(Path::new(r"C:\Program Files (x86)\Steam\dod_pool_0")).as_deref(),
            Some(r"C:\Program Files (x86)\Steam\dod_pool_0")
        );
    }

    #[test]
    fn an_empty_path_is_refused() {
        assert_eq!(link_path(Path::new("")), None);
    }

    #[test]
    fn a_bare_root_is_kept() {
        assert_eq!(link_path(Path::new("/")).as_deref(), Some(r"\"));
    }

    /// #1915: nothing in the name is read as `cmd` syntax any more.
    #[test]
    fn a_folder_named_with_cmd_characters_is_the_target_as_typed() {
        let typed = r"G:\captures\a&b^c%TEMP%,d;e=f";
        assert_eq!(junction_target(Path::new(typed)).unwrap(), typed);
    }

    #[test]
    fn a_verbatim_prefix_gives_way_to_the_links_own() {
        assert_eq!(
            junction_target(Path::new(r"\\?\G:\captures\")).unwrap(),
            r"G:\captures"
        );
        let root = r"\\?\Volume{8a04a634-0000-0000-0000-100000000000}\";
        assert_eq!(
            junction_target(Path::new(root)).unwrap(),
            r"Volume{8a04a634-0000-0000-0000-100000000000}\"
        );
    }

    #[test]
    fn a_network_target_is_refused() {
        for path in [
            r"\\server\share\takes",
            r"\\?\UNC\server\share\takes",
            r"\\?\unc\server\share\takes",
            r"\\.\UNC\server\share\takes",
            r"\\.\Unc\server\share\takes",
        ] {
            assert!(
                matches!(
                    junction_target(Path::new(path)),
                    Err(FolderLinkError::Failed(ref e)) if e.kind() == std::io::ErrorKind::Unsupported
                ),
                "{path}"
            );
        }
    }
}

/// Real links on disk.
#[cfg(all(test, windows))]
mod link_tests {
    use super::*;
    use crate::test_support::Scratch;

    /// #1915: `cmd` ran `b` for `a&b`, refused `,` `;` `=`, and linked
    /// another folder for `^` and `%TEMP%`.
    #[test]
    fn a_folder_named_with_cmd_characters_is_linked_and_reads_through() {
        let root = Scratch::new("folder_link_cmd_characters");
        let target = root.join("caps").join("a&b^c%TEMP%,d;e=f");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(target.join("take.avi"), b"x").unwrap();
        let game = root.join("game");
        std::fs::create_dir_all(&game).unwrap();
        let link = game.join("dod_pool_0");

        link_junction(&link, &target).unwrap();

        assert_eq!(std::fs::read(link.join("take.avi")).unwrap(), b"x");
        assert_eq!(
            crate::sys::junction::target(&link),
            Some(std::path::absolute(&target).unwrap())
        );
        std::fs::remove_dir(&link).unwrap();
    }

    #[test]
    fn a_link_to_a_network_share_is_refused_and_leaves_nothing() {
        let root = Scratch::new("folder_link_network_target");
        let link = root.join("dod_pool_0");
        let refused = link_junction(&link, Path::new(r"\\server\share\takes"));
        assert!(matches!(refused, Err(FolderLinkError::Failed(_))));
        assert!(std::fs::symlink_metadata(&link).is_err());
    }

    /// The data is refused after the link's folder is made: that folder is
    /// taken away again, or the game would write takes into it.
    #[test]
    fn a_link_whose_reparse_data_is_refused_leaves_nothing() {
        let root = Scratch::new("folder_link_reparse_refused");
        let link = root.join("dod_pool_0");
        // Over the 16 KB a junction's reparse data holds.
        let target = format!(r"G:\{}", "a".repeat(9000));
        let refused = link_junction(&link, Path::new(&target));
        assert!(
            matches!(refused, Err(FolderLinkError::Failed(_))),
            "{refused:?}"
        );
        assert!(std::fs::symlink_metadata(&link).is_err());
    }

    #[test]
    fn a_link_where_its_folder_is_missing_says_why() {
        let root = Scratch::new("folder_link_missing_parent");
        let target = root.join("caps");
        std::fs::create_dir_all(&target).unwrap();
        let link = root.join("no_game").join("_dodstudio_capture_link_0");
        let refused = link_junction(&link, &target).unwrap_err();
        let line = refused.line(&link, &target);
        assert!(
            line.contains("_dodstudio_capture_link_0") && line.contains("caps"),
            "{line}"
        );
    }
}
