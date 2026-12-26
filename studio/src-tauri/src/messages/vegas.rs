// messages/vegas.rs
// Activity-log lines of the VEGAS script window (`vegas_manager.rs`)
// (#237, #1514, #2067, #1928).

use std::fmt::Display;

/// `count` and `noun`, with an `s` unless it is one.
fn counted(count: usize, noun: &str) -> String {
    if count == 1 {
        format!("1 {noun}")
    } else {
        format!("{count} {noun}s")
    }
}

pub fn installing_scripts(count: usize) -> String {
    format!(
        "[vegas] installing {} into the script menu",
        counted(count, "script")
    )
}

pub fn scripts_installed(count: usize, icons: usize, folder: impl Display, ms: u128) -> String {
    format!(
        "[vegas] {} and {} installed in {folder} in {ms} ms",
        counted(count, "script"),
        counted(icons, "icon")
    )
}

pub fn script_install_failed(err: impl Display) -> String {
    format!("[vegas] script install failed: {err}")
}

/// How VEGAS's script menu has the scripts Studio ships, for
/// [`menu_checked`]: named fields, so two counts can't swap at the call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuCounts {
    /// Every script of the catalogue.
    pub scripts: usize,
    /// Copies with this version's bytes.
    pub current: usize,
    /// Copies with other bytes.
    pub different: usize,
    /// Copies left unread because they are online-only.
    pub in_cloud: usize,
    /// Files under earlier names.
    pub old_copies: usize,
}

pub fn menu_checked(counts: &MenuCounts, ms: u128) -> String {
    let MenuCounts {
        scripts,
        current,
        different,
        in_cloud,
        old_copies,
    } = *counts;
    format!(
        "[vegas] script menu checked: {current} of {scripts} current, {different} different \
         from this version, {in_cloud} online-only (not read), {} under old names, in {ms} ms",
        counted(old_copies, "script")
    )
}

pub fn menu_check_failed(err: impl Display) -> String {
    format!("[vegas] script menu check failed: {err}")
}

pub fn recycling_old_copy(name: impl Display) -> String {
    format!("[vegas] sending old copy {name} to the Recycle Bin")
}

pub fn old_copy_recycled(name: impl Display, files: usize, ms: u128) -> String {
    format!(
        "[vegas] old copy {name}: {} sent to the Recycle Bin in {ms} ms",
        counted(files, "file")
    )
}

pub fn old_copy_recycle_failed(name: impl Display, err: impl Display) -> String {
    format!("[vegas] old copy {name} not removed: {err}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vegas_lines_keep_their_wording() {
        assert_eq!(
            scripts_installed(2, 1, "D:/menu", 12),
            "[vegas] 2 scripts and 1 icon installed in D:/menu in 12 ms"
        );
        assert_eq!(
            script_install_failed("no"),
            "[vegas] script install failed: no"
        );
        assert_eq!(
            installing_scripts(3),
            "[vegas] installing 3 scripts into the script menu"
        );
        assert_eq!(
            menu_checked(
                &MenuCounts {
                    scripts: 3,
                    current: 1,
                    different: 2,
                    in_cloud: 0,
                    old_copies: 1,
                },
                4
            ),
            "[vegas] script menu checked: 1 of 3 current, 2 different from this version, 0 online-only (not read), 1 script under old names, in 4 ms"
        );
        assert_eq!(
            recycling_old_copy("DoD Studio Nameplates.cs"),
            "[vegas] sending old copy DoD Studio Nameplates.cs to the Recycle Bin"
        );
        assert_eq!(
            old_copy_recycled("[DoD Studio] X.cs", 2, 9),
            "[vegas] old copy [DoD Studio] X.cs: 2 files sent to the Recycle Bin in 9 ms"
        );
        assert!(old_copy_recycle_failed("a.cs", "denied").ends_with("not removed: denied"));
        assert!(menu_check_failed("x").starts_with("[vegas] script menu check failed"));
    }
}
