//! "Open Folder" and "Show in folder" all over Studio: the system's file
//! manager, with the file or folder picked.

use std::path::Path;

/// Reveals a file or folder in the OS file explorer, selecting it if the
/// platform supports that. Explorer never says that it couldn't: it opens
/// Documents instead, so `path`, which may be as the user typed it, is put
/// the way Explorer reads it first.
pub fn reveal(path: &str) -> Result<(), String> {
    let file = Path::new(path);

    if !file.exists() {
        return Err(crate::messages::path_no_longer_exists(path));
    }

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;

        // `..`, doubled separators and a folder relative to Studio's own.
        let whole = std::path::absolute(file).unwrap_or_else(|_| file.to_path_buf());
        std::process::Command::new("explorer")
            .raw_arg(select_argument(&hl_demo_auditor::shown_path(&whole)))
            .spawn()
            .map_err(crate::messages::failed_to_open_explorer)?;
    }

    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg("-R")
            .arg(file)
            .spawn()
            .map_err(crate::messages::failed_to_open_finder)?;
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        // Linux fallback: no universal "select this file" behavior, so just
        // open the parent directory via the desktop's default file manager.
        let parent = file
            .parent()
            .ok_or(crate::messages::NO_PARENT_DIRECTORY_FOR_PATH)?;
        std::process::Command::new("xdg-open")
            .arg(parent)
            .spawn()
            .map_err(crate::messages::failed_to_open_folder)?;
    }

    Ok(())
}

/// What follows `explorer` to have it pick `path`. Quoted here, not by
/// `Command`, whose quoting is for programs that read their arguments as C
/// does. Explorer reads its own way: a `\` doubled before the closing quote is
/// lost on it, and an unquoted comma ends the path. No Windows path holds a
/// quote.
#[cfg_attr(not(windows), allow(dead_code, reason = "called only on Windows"))]
fn select_argument(path: &str) -> String {
    let path = path.replace('/', "\\");
    let folder = path.trim_end_matches('\\');
    // A drive is `C:\`; `C:` alone is the folder the program is in there. It
    // needs no quotes, and one after its `\` could read as part of the path.
    if folder.len() == 2 && folder.ends_with(':') {
        return format!("/select,{folder}\\");
    }
    format!("/select,\"{folder}\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As typed into a capture folder's box. In the real app the first and
    /// `X:/caps` opened Documents (2026-12-29).
    #[test]
    fn a_folder_as_typed_is_put_as_explorer_reads_it() {
        for typed in [r"X:\my caps\", "X:/my caps", "X:/my caps/", r"X:\my caps"] {
            assert_eq!(select_argument(typed), r#"/select,"X:\my caps""#, "{typed}");
        }
        for typed in ["X:/caps", r"X:\caps\"] {
            assert_eq!(select_argument(typed), r#"/select,"X:\caps""#, "{typed}");
        }
    }

    #[test]
    fn a_comma_stays_in_the_path() {
        assert_eq!(
            select_argument(r"X:\caps,old\a.dem"),
            r#"/select,"X:\caps,old\a.dem""#
        );
    }

    #[test]
    fn a_drive_keeps_its_separator_and_a_share_loses_it() {
        for drive in [r"X:\", "X:/"] {
            assert_eq!(select_argument(drive), r"/select,X:\", "{drive}");
        }
        assert_eq!(
            select_argument(r"\\nas\my caps\"),
            r#"/select,"\\nas\my caps""#
        );
    }

    #[test]
    fn what_is_gone_is_said_and_nothing_opens() {
        let gone = crate::test_support::Scratch::new("reveal")
            .path()
            .join("gone");
        let path = gone.display().to_string();
        assert_eq!(
            reveal(&path),
            Err(crate::messages::path_no_longer_exists(&path))
        );
    }
}
