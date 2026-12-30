//! What goes wrong with a demo backup, and the activity log's lines about the
//! Backups tab's scans and copies (`demo_backup`, #1331).

use std::fmt::Display;

use hl_demo_auditor::{Checksums, Likeness};

use crate::demo_backup::{CompareReport, CopyReport, FailedDemo, Found, Scan, ScannedDemo};
use crate::utils::duration_text::duration_text;
use crate::utils::plural::{counted, plural};

const BYTES_PER_MB: f64 = 1024.0 * 1024.0;
const BYTES_PER_GB: f64 = 1024.0 * BYTES_PER_MB;

/// The most folders the activity log names as left out of one scan.
const LEFT_OUT_NAMED: usize = 5;

/// The most demos the activity log names as failed or different in one job; the
/// rest are counted.
const FAILED_LINES: usize = 20;

fn demos(count: usize) -> String {
    counted(count, "demo", "demos")
}

fn listed(folders: &[String]) -> String {
    folders.join(", ")
}

/// None of the folders to back up is there.
pub fn no_demo_folder(folders: &[String]) -> String {
    if folders.is_empty() {
        return "Add a folder with demos first.".to_string();
    }
    format!("There is no such folder now: {}", listed(folders))
}

/// None of the backup folders is there.
pub fn no_backup_folder(folders: &[String]) -> String {
    if folders.is_empty() {
        return "Add a backup folder first.".to_string();
    }
    format!(
        "The backup folder can't be reached: {}. If it is on a USB drive or a network drive, connect that first.",
        listed(folders)
    )
}

/// The demos to back up are in the backup folder already.
pub fn inside_backup(folder: impl Display, backup: impl Display) -> String {
    format!(
        "{folder} is inside the backup folder {backup}, so its demos would count as their own backups. Pick another folder."
    )
}

/// One folder is among the demos and among the backups, under two names.
/// `is_inside`: it is inside a folder with demos, so it can be a backup folder
/// by the name it has there.
pub fn one_folder(folder: impl Display, backup: impl Display, is_inside: bool) -> String {
    let or_by_name = match is_inside {
        true => format!(", or pick this one as {folder}"),
        false => String::new(),
    };
    format!(
        "{folder} and {backup} are one folder with two names, so its demos would count as their own backups. Pick a backup folder somewhere else{or_by_name}."
    )
}

/// A file in the way of a copy may be the demo.
pub fn may_be_the_demo(path: impl Display) -> String {
    format!(
        "{path} may be the demo itself under another name, and the drive doesn't tell. Back it up to another folder to be sure of a copy."
    )
}

pub fn not_from_scan(path: impl Display) -> String {
    format!("{path} is not a demo in one of the scanned folders.")
}

/// The scanned folder a demo is in went away since the scan.
pub fn folder_gone(folder: impl Display) -> String {
    format!(
        "{folder} can't be reached. If it is on a USB drive or a network drive, connect that and check again."
    )
}

/// A folder in the backup folder is a link whose target is gone.
pub fn dead_link(link: impl Display) -> String {
    format!(
        "{link} is a link to a folder that can't be reached. If that is on a USB drive or a network drive, connect it, or take the link away."
    )
}

/// The place for a copy is among the demos.
pub fn leads_back(folder: impl Display) -> String {
    format!(
        "{folder} is the folder of the demos themselves by another path, so a copy there would be no backup"
    )
}

/// Another program has the demo open to write.
pub fn being_written(path: impl Display) -> String {
    format!(
        "{path} is being written to by another program. If the game is recording it, wait until that has ended."
    )
}

/// The original can't be read, or a copy can't be compared with it.
pub fn could_not_read(path: impl Display, err: impl Display) -> String {
    format!("{path} could not be read: {err}")
}

pub fn could_not_write(path: impl Display, err: impl Display) -> String {
    format!("{path} could not be written: {err}")
}

/// The backup folder's drive has no room for the demo and the space Studio
/// keeps free.
pub fn no_room(folder: impl Display, needed: u64, headroom: u64, free: u64) -> String {
    format!(
        "{folder} has {:.2} GB free, and the copy needs {:.2} GB with {:.0} GB to spare",
        free as f64 / BYTES_PER_GB,
        needed as f64 / BYTES_PER_GB,
        headroom as f64 / BYTES_PER_GB,
    )
}

/// A file was written to while it was copied or compared.
pub fn changed_meanwhile(path: impl Display) -> String {
    format!("{path} changed while Studio was reading it. Try again in a moment.")
}

/// The copy can't be read back; it was removed again.
pub fn could_not_read_back(path: impl Display, err: &std::io::Error) -> String {
    let failing = match crate::sys::file_in_use::is_in_use(err) {
        true => "",
        false => ". The drive may be failing.",
    };
    format!("{path} could not be read back, so that copy was not kept: {err}{failing}")
}

/// The copy read back isn't what was written; it was removed again.
pub fn copy_differs(path: impl Display) -> String {
    format!(
        "{path} did not read back as it was written, so that copy was not kept. The drive may be failing."
    )
}

/// The backup folder went away while demos were copied to it or compared.
pub fn backup_folder_gone(folder: impl Display) -> String {
    format!("{folder} can't be reached any more, so the job stopped.")
}

pub fn scan_started(folders: usize, backups: usize) -> String {
    format!(
        "[demo backup] comparing the demos in {} with {}",
        counted(folders, "folder", "folders"),
        counted(backups, "backup folder", "backup folders")
    )
}

pub fn scan_failed(why: impl Display) -> String {
    format!("[demo backup] nothing compared: {why}")
}

pub fn scan_cancelled(secs: f64) -> String {
    format!(
        "[demo backup] comparing cancelled after {}",
        duration_text(secs)
    )
}

/// How a scan ended; `reads` files had to be opened, and `checksums` says how
/// many of the ones in the cloud told theirs: none at all may be Google Drive
/// not keeping them any more.
pub fn scan_ended(scan: &Scan, (reads, checksums): (usize, Checksums), secs: f64) -> String {
    let count = |which: fn(&ScannedDemo) -> bool| scan.demos.iter().filter(|d| which(d)).count();
    // As `backup_logic.js`'s demoState has them.
    let surest = |d: &ScannedDemo| {
        let sure = d.copies.iter().filter(|c| !c.may_be_demo);
        sure.map(|c| c.likeness).min()
    };
    let matched = |by: Likeness| {
        let demos = scan.demos.iter();
        demos.filter(|d| surest(d) == Some(by)).count()
    };
    let (whole, ends) = (matched(Likeness::Whole), matched(Likeness::Ends));
    let size_only = matched(Likeness::SizeOnly);
    let in_doubt = count(|d| !d.copies.is_empty() && d.copies.iter().all(|c| c.may_be_demo));
    let unreadable = count(|d| d.unreadable);
    let not_there = if scan.missing_backups.is_empty() {
        String::new()
    } else {
        format!(
            "; not connected, so not looked in: {}",
            listed(&scan.missing_backups)
        )
    };
    let unread = match scan.unread_backups.len() {
        0 => String::new(),
        count => format!(
            "; {} in the backup folders couldn't be read",
            counted(count, "file", "files")
        ),
    };
    let cloud = match checksums.told + checksums.not_told {
        0 => String::new(),
        asked => format!(
            "; {} of {} that may match and {} only in the cloud told a checksum",
            checksums.told,
            counted(asked, "file", "files"),
            plural(asked, "is", "are")
        ),
    };
    let not_sure = match in_doubt {
        0 => String::new(),
        count => format!(", {count} with only a match that may be the demo itself"),
    };
    format!(
        "[demo backup] compared in {}: {}, {whole} backed up, {ends} matched by start and end, {size_only} by size only, {} not backed up, {unreadable} unreadable{not_sure}; opened {}, the rest remembered{cloud}{not_there}{unread}{}",
        duration_text(secs),
        demos(scan.demos.len()),
        scan.demos.len() - whole - ends - size_only - in_doubt - unreadable,
        counted(reads, "file", "files"),
        left_out(&scan.left_out),
    )
}

/// The folders a scan did not look in, the first few by name.
fn left_out(folders: &[String]) -> String {
    if folders.is_empty() {
        return String::new();
    }
    let named = &folders[..folders.len().min(LEFT_OUT_NAMED)];
    let more = match folders.len() - named.len() {
        0 => String::new(),
        more => format!(" and {more} more"),
    };
    format!(
        "; {} left out (links, or folders Studio can't open): {}{more}",
        counted(folders.len(), "folder", "folders"),
        listed(named)
    )
}

pub fn copy_started(count: usize, bytes: u64, folder: impl Display) -> String {
    format!(
        "[demo backup] copying {} to {folder} ({:.1} MB)",
        demos(count),
        bytes as f64 / BYTES_PER_MB
    )
}

pub fn copy_not_started(why: impl Display) -> String {
    format!("[demo backup] nothing copied: {why}")
}

/// A line for each failure, up to [`FAILED_LINES`]; `what` wasn't done.
fn failed(demos: &[FailedDemo], what: &str) -> Vec<String> {
    named(demos, &format!("not {what}"), |demo| demo.why.clone())
}

/// A line for each of `items`, up to [`FAILED_LINES`], and how many more.
fn named<T>(items: &[T], what: &str, text: impl Fn(&T) -> String) -> Vec<String> {
    let mut lines: Vec<String> = items
        .iter()
        .take(FAILED_LINES)
        .map(|item| format!("[demo backup] {what}: {}", text(item)))
        .collect();
    if items.len() > FAILED_LINES {
        lines.push(format!(
            "[demo backup] and {} more {what}",
            items.len() - FAILED_LINES
        ));
    }
    lines
}

/// Comparing a file in full would download it.
pub fn only_in_the_cloud(path: impl Display) -> String {
    format!("{path} is only in the cloud, and comparing it would download it.")
}

/// A match is the demo by another path, since the scan.
pub fn is_the_demo(path: impl Display) -> String {
    format!("{path} is the demo itself by another path, so it is no backup.")
}

/// A match has the demo's size, start and end, and something else in between.
/// Which of the two is the good one, a compare can't tell.
pub fn differs_in_the_middle(copy: impl Display) -> String {
    format!(
        "{copy} starts and ends as this demo does but is not the same in between: one of the two is damaged or was changed. Keep both until you know which."
    )
}

/// A match no longer has the demo's size, start and end. Either can have
/// changed since the check.
pub fn differs_since_the_check(copy: impl Display) -> String {
    format!(
        "{copy} doesn't start and end as this demo does any more: one of the two was replaced, changed or damaged. Keep both until you know which."
    )
}

/// The checksum the cloud drive keeps isn't the demo's.
pub fn other_checksum(copy: impl Display) -> String {
    format!(
        "{copy} is as big as this demo but holds something else, by the checksum Google Drive keeps. If it should be a copy, one of the two is damaged or was changed. Keep both until you know which."
    )
}

/// Read again, a copy isn't what it was, and its demo is.
pub fn copy_went_bad(copy: impl Display) -> String {
    format!(
        "{copy} is not what it was when Studio compared it before, and this demo is: the copy was damaged on its drive, or changed. Keep the demo: this copy is no backup of it."
    )
}

/// Read again, a demo isn't what it was, and its copy is.
pub fn demo_went_bad(copy: impl Display) -> String {
    format!(
        "This demo is not what it was when Studio compared it before, and {copy} is: the demo was damaged on its drive, or changed. Keep that copy, and copy it over the demo to repair it. Then check the backups again and compare it in full."
    )
}

/// [`copy_went_bad`] of a demo of which only Google Drive's checksum is known:
/// whether that one is what it was can't be said.
pub fn copy_changed(copy: impl Display) -> String {
    format!(
        "{copy} is not what it was when Studio last read it, and not this demo by the checksum Google Drive keeps: the copy was damaged on its drive, or changed. Keep the demo, and back it up again."
    )
}

/// [`demo_went_bad`] with a copy of which only Google Drive's checksum is known:
/// whether that one is what it was can't be said.
pub fn demo_changed(copy: impl Display) -> String {
    format!(
        "This demo is not what it was when Studio last read it: it was damaged on its drive, or changed. {copy} holds something else, by the checksum Google Drive keeps, so it is probably the good one. Keep both, and check that copy before you copy it over the demo."
    )
}

/// `why` a demo or its copy couldn't be read, on the demo's row.
pub fn keep_backups(why: impl Display) -> String {
    format!("{why}. Keep this demo's backups.")
}

/// Studio's own `file` can't be written: another program has it, or its drive
/// is full.
pub fn cant_note(file: impl Display, err: impl Display) -> String {
    format!(
        "Studio can't write {file} ({err}), and would forget a backup it finds bad, so the job stopped. Try again in a moment, and check that its drive has room."
    )
}

pub fn read_again_started(copies: usize) -> String {
    format!(
        "[demo backup] reading {} and their demos again",
        counted(copies, "backup", "backups")
    )
}

pub fn compare_started(count: usize) -> String {
    format!(
        "[demo backup] comparing {} with {} copies in full",
        demos(count),
        plural(count, "its", "their")
    )
}

pub fn compare_not_started(why: impl Display) -> String {
    format!("[demo backup] nothing compared in full: {why}")
}

/// How a compare job ended: a line for each copy that isn't the same and each
/// demo that wasn't compared, then what it came to.
pub fn compare_ended(report: &CompareReport, secs: f64) -> Vec<String> {
    let count = |found: Found| report.compared.iter().filter(|c| c.found == found).count();
    let others: Vec<_> = report
        .compared
        .iter()
        .filter(|c| c.found != Found::Same)
        .collect();
    let mut lines = named(&others, "no sure backup", |c| {
        format!("of {}: {}", c.demo, c.why.as_deref().unwrap_or_default())
    });
    lines.extend(named(
        &report.went_bad,
        "damaged, or changed with its old date",
        String::clone,
    ));
    lines.extend(failed(&report.failed, "compared"));
    if report.from_memory > 0 {
        lines.push(format!(
            "[demo backup] {} could only be compared with what Windows holds in memory: the drive takes no other read",
            counted(report.from_memory, "file", "files")
        ));
    }
    let ended = match (&report.stopped, report.cancelled) {
        (Some(why), _) => format!("comparing in full stopped ({why})"),
        (None, true) => "comparing in full cancelled".to_string(),
        (None, false) => "compared in full".to_string(),
    };
    let (same, different) = (
        count(Found::Same),
        count(Found::Different) + count(Found::DemoWentBad),
    );
    let by_checksum = match report.compared.iter().filter(|c| c.by_checksum).count() {
        0 => String::new(),
        count => format!(" ({count} by the checksum Google Drive keeps)"),
    };
    lines.push(format!(
        "[demo backup] {ended} after {}: {same} the same{by_checksum}, {different} different, {} unreadable or in doubt, {} not compared",
        duration_text(secs),
        others.len() - different,
        counted(report.failed.len(), "file", "files")
    ));
    lines
}

/// How a copy job ended: a line for each failure, up to [`FAILED_LINES`], then
/// what it came to.
pub fn copy_ended(report: &CopyReport, secs: f64) -> Vec<String> {
    let mut lines = failed(&report.failed, "copied");
    lines.extend(named(
        &report.went_bad,
        "damaged, or changed with its old date, before it was copied",
        String::clone,
    ));
    let made = report.copied.iter().filter(|c| c.made).count();
    if report.read_from_drive < made {
        lines.push(
            "[demo backup] this drive can't be read past Windows' memory, so the copies were \
             compared with what Windows holds of them"
                .to_string(),
        );
    }
    let ended = match (&report.stopped, report.cancelled) {
        (Some(why), _) => format!("stopped ({why})"),
        (None, true) => "cancelled".to_string(),
        (None, false) => "done".to_string(),
    };
    lines.push(format!(
        "[demo backup] {ended} after {}: {made} copied and checked, {} already there, {} failed",
        duration_text(secs),
        report.copied.len() - made,
        report.failed.len()
    ));
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo_backup::{BackupCopy, ComparedCopy, CopiedDemo};

    #[test]
    fn a_scan_counts_what_is_backed_up_and_names_what_it_could_not_look_in() {
        let demo = |copies: &[Likeness]| ScannedDemo {
            path: "D:/a.dem".into(),
            size_bytes: 1,
            copies: copies
                .iter()
                .map(|&likeness| BackupCopy {
                    path: "E:/a.dem".into(),
                    likeness,
                    read_whole_at: None,
                    may_be_demo: false,
                    by_checksum: false,
                })
                .collect(),
            no_backup: Vec::new(),
            went_bad: false,
            in_cloud: false,
            unreadable: false,
        };
        let mut scan = Scan {
            demos: vec![
                demo(&[Likeness::Ends, Likeness::SizeOnly]),
                demo(&[Likeness::SizeOnly]),
                demo(&[]),
                demo(&[Likeness::Whole, Likeness::Ends]),
            ],
            ..Scan::default()
        };
        assert_eq!(
            scan_ended(&scan, (4, Checksums::default()), 2.1),
            "[demo backup] compared in 2.1 s: 4 demos, 1 backed up, 1 matched by start and end, 1 by size only, 1 not backed up, 0 unreadable; opened 4 files, the rest remembered"
        );
        scan.unread_backups = vec!["E:/x.dem".into()];
        // Its other copy is matched by its size.
        scan.demos[0].copies[0].may_be_demo = true;
        assert!(
            scan_ended(&scan, (4, Checksums::default()), 2.1).contains(
                "1 backed up, 0 matched by start and end, 2 by size only, 1 not backed up,"
            )
        );
        scan.demos[1].copies[0].may_be_demo = true;
        let line = scan_ended(&scan, (4, Checksums::default()), 2.1);
        assert!(line.contains(
            "1 by size only, 1 not backed up, 0 unreadable, 1 with only a match that may be the demo itself;"
        ));
        assert!(line.ends_with("; 1 file in the backup folders couldn't be read"));
        scan.unread_backups.clear();
        scan.missing_backups = vec!["E:/backup".into()];
        assert!(
            scan_ended(&scan, (4, Checksums::default()), 2.1).ends_with("not looked in: E:/backup")
        );
        scan.left_out = (1..8).map(|i| format!("D:/{i}")).collect();
        assert!(scan_ended(&scan, (4, Checksums::default()), 2.1).ends_with(
            "E:/backup; 7 folders left out (links, or folders Studio can't open): D:/1, D:/2, D:/3, D:/4, D:/5 and 2 more"
        ));
    }

    #[test]
    fn a_job_names_its_first_failures_and_counts_the_rest() {
        let copy = |made| CopiedDemo {
            from: "D:/a.dem".into(),
            to: "E:/a.dem".into(),
            made,
        };
        let failed = |i: usize| FailedDemo {
            path: format!("D:/{i}.dem"),
            why: format!("why {i}"),
        };
        let mut report = CopyReport {
            copied: vec![copy(true), copy(false), copy(true)],
            failed: (0..22).map(failed).collect(),
            read_from_drive: 2,
            ..CopyReport::default()
        };
        let lines = copy_ended(&report, 2.1);
        assert_eq!(lines.len(), 22);
        assert_eq!(lines[0], "[demo backup] not copied: why 0");
        assert_eq!(lines[20], "[demo backup] and 2 more not copied");
        assert_eq!(
            lines[21],
            "[demo backup] done after 2.1 s: 2 copied and checked, 1 already there, 22 failed"
        );
        report.failed.clear();
        report.read_from_drive = 1;
        assert!(copy_ended(&report, 2.1)[0].contains("what Windows holds of them"));
        report.read_from_drive = 2;
        report.stopped = Some("it is gone".into());
        assert!(copy_ended(&report, 2.1)[0].contains("stopped (it is gone) after 2.1 s"));
    }

    #[test]
    fn a_compare_names_the_copies_that_differ() {
        let compared = |copy: &str, found| ComparedCopy {
            demo: "D:/a.dem".into(),
            copy: copy.into(),
            found,
            read_whole_at: None,
            by_checksum: copy == "E:/3.dem",
            why: (found != Found::Same).then(|| format!("{copy} is bad")),
        };
        let mut report = CompareReport {
            compared: vec![
                compared("E:/1.dem", Found::Different),
                compared("E:/2.dem", Found::Unreadable),
                compared("E:/3.dem", Found::Same),
            ],
            failed: vec![FailedDemo {
                path: "D:/b.dem".into(),
                why: "why".into(),
            }],
            from_memory: 1,
            went_bad: vec!["D:/c.dem".into()],
            ..CompareReport::default()
        };
        assert_eq!(
            compare_ended(&report, 2.1),
            [
                "[demo backup] no sure backup: of D:/a.dem: E:/1.dem is bad",
                "[demo backup] no sure backup: of D:/a.dem: E:/2.dem is bad",
                "[demo backup] damaged, or changed with its old date: D:/c.dem",
                "[demo backup] not compared: why",
                "[demo backup] 1 file could only be compared with what Windows holds in memory: the drive takes no other read",
                "[demo backup] compared in full after 2.1 s: 1 the same (1 by the checksum Google Drive keeps), 1 different, 1 unreadable or in doubt, 1 file not compared",
            ]
        );
        report.cancelled = true;
        let last = |report: &CompareReport| compare_ended(report, 2.1).pop().unwrap();
        assert!(last(&report).contains("comparing in full cancelled after"));
        report.stopped = Some("it is gone".into());
        assert!(last(&report).contains("stopped (it is gone) after"));
    }

    #[test]
    fn a_differing_copy_is_not_blamed_and_one_demo_has_its_copies() {
        assert!(differs_in_the_middle("E:/a.dem").ends_with("Keep both until you know which."));
        assert!(compare_started(1).contains("1 demo with its copies"));
        assert!(compare_started(2).contains("2 demos with their copies"));
    }

    #[test]
    fn a_copy_that_can_not_be_read_back_points_at_the_drive() {
        let crc = std::io::Error::from_raw_os_error(23);
        let text = could_not_read_back("E:/a.dem", &crc);
        assert!(text.starts_with("E:/a.dem could not be read back, so that copy was not kept: "));
        assert!(text.ends_with("The drive may be failing."));
        #[cfg(windows)]
        {
            let in_use = std::io::Error::from_raw_os_error(32);
            assert!(!could_not_read_back("E:/a.dem", &in_use).contains("failing"));
        }
    }

    #[test]
    fn one_folder_with_two_names_is_offered_by_its_own_only_inside_the_demos() {
        assert!(one_folder("a", "b", false).ends_with("somewhere else."));
        assert!(one_folder("a", "b", true).ends_with("somewhere else, or pick this one as a."));
    }

    #[test]
    fn an_empty_list_asks_for_a_folder_and_a_gone_one_is_named() {
        assert_eq!(no_backup_folder(&[]), "Add a backup folder first.");
        assert!(no_backup_folder(&["E:/x".into()]).contains("E:/x"));
        assert!(no_demo_folder(&["D:/x".into()]).contains("D:/x"));
    }
}
