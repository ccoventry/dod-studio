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

pub fn menu_checked(
    scripts: usize,
    current: usize,
    different: usize,
    old_copies: usize,
    ms: u128,
) -> String {
    format!(
        "[vegas] script menu checked: {current} of {scripts} current, {different} different \
         from this version, {} under old names, in {ms} ms",
        counted(old_copies, "script")
    )
}

pub fn menu_check_failed(err: impl Display) -> String {
    format!("[vegas] script menu check failed: {err}")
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
            menu_checked(2, 1, 1, 0, 4),
            "[vegas] script menu checked: 1 of 2 current, 1 different from this version, 0 scripts under old names, in 4 ms"
        );
        assert_eq!(
            old_copy_recycled("[DoD Studio] X.cs", 2, 9),
            "[vegas] old copy [DoD Studio] X.cs: 2 files sent to the Recycle Bin in 9 ms"
        );
        assert!(old_copy_recycle_failed("a.cs", "denied").ends_with("not removed: denied"));
        assert!(menu_check_failed("x").starts_with("[vegas] script menu check failed"));
    }
}
