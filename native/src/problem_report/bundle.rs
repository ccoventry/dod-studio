//! Writes a problem report's `.zip` (#934): the report's text, and each
//! picked file with the user name taken out ([`super::scrub`]), the PC name
//! and Steam sign-ins masked, a dump's private values and a log's email
//! addresses and tokens too ([`super::mask`]), a log's password values
//! blanked ([`super::secrets`]) and a long log cut to its end. A zip that
//! Studio sends also has its logs' folder paths cut ([`super::cut_paths`]).

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use chrono::{Datelike, Timelike};
use serde::Serialize;
use zip::write::SimpleFileOptions;

use super::files::{ReportFile, ReportFileKind};
use super::identity::Identity;
use super::{console_secrets, cut_paths, mask, scrub, secrets, user_name};
use crate::messages::problem_report as msg;

/// The report's own text inside the zip.
pub const REPORT_TEXT_NAME: &str = "report.txt";

/// Bytes written between two progress calls.
const PROGRESS_CHUNK_BYTES: usize = 1024 * 1024;

/// What goes in one report.
pub struct ReportBundle<'a> {
    /// What the user wrote, the versions and the file list.
    pub report_text: &'a str,
    pub files: &'a [ReportFile],
    /// The Windows account to take out ([`Identity`]).
    pub identity: &'a Identity,
}

/// What happens to the folder paths in a zip's logs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FolderPaths {
    /// They stay: the user sends the file themselves.
    Kept,
    /// Each is cut to its last name: Studio sends it ([`cut_paths`]).
    Cut,
}

/// How far a zip is, in bytes of the files read.
#[derive(Debug, Clone, Serialize)]
pub struct BundleProgress {
    pub done_bytes: u64,
    pub total_bytes: u64,
    /// The file being added.
    pub file: String,
}

/// What a finished zip holds.
#[derive(Debug, Clone, Serialize)]
pub struct BundleSummary {
    pub zip_bytes: u64,
    /// Files added besides the report's text.
    pub files: usize,
    /// Logs that went in cut to their end.
    pub cut_logs: usize,
}

/// Why a report's zip could not be written.
#[derive(Debug)]
pub enum ReportError {
    /// A picked file could not be read.
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    /// The zip (or its temporary file) could not be created or written.
    Write {
        path: PathBuf,
        source: std::io::Error,
    },
    /// The zip library refused an entry or the end of the zip.
    Zip {
        path: PathBuf,
        source: zip::result::ZipError,
    },
}

impl std::fmt::Display for ReportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Read { path, source } => f.write_str(&msg::cant_read(path.display(), source)),
            Self::Write { path, source } => f.write_str(&msg::cant_write(path.display(), source)),
            Self::Zip { path, source } => f.write_str(&msg::cant_write(path.display(), source)),
        }
    }
}

impl std::error::Error for ReportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read { source, .. } | Self::Write { source, .. } => Some(source),
            Self::Zip { source, .. } => Some(source),
        }
    }
}

/// The bytes of `file` that go in: all of it, or for a log over the cap its
/// last `kept_bytes` from the first line start, and how many were left out.
/// Of the console log only its part: never a byte before or after it, so
/// what another game wrote stays out.
fn read_kept(file: &ReportFile) -> std::io::Result<(Vec<u8>, u64)> {
    let mut handle = std::fs::File::open(&file.path)?;
    let size = if file.kind == ReportFileKind::ConsoleLog {
        file.size_bytes
    } else {
        handle.metadata()?.len()
    };
    let keep = file.kept_bytes.filter(|&k| size > k);
    handle.seek(SeekFrom::Start(
        file.from_byte + size - keep.unwrap_or(size),
    ))?;
    let mut tail = Vec::with_capacity(usize::try_from(keep.unwrap_or(size)).unwrap_or(0));
    if file.kind == ReportFileKind::ConsoleLog {
        handle.take(keep.unwrap_or(size)).read_to_end(&mut tail)?;
    } else {
        handle.read_to_end(&mut tail)?;
    }
    let Some(keep) = keep else {
        return Ok((tail, 0));
    };
    // Start on a whole line, so the cut never splits a character or a line.
    let line_start = tail.iter().position(|&b| b == b'\n').map_or(0, |at| at + 1);
    let left_out = size - keep + line_start as u64;
    Ok((tail.split_off(line_start), left_out))
}

/// The report's own text as it goes in: the user name taken out and the
/// PC name and Steam sign-ins masked, as in a crash dump (#2156). Its
/// password-like words and email addresses are left alone: the user wrote it
/// and reads it before saving.
pub(super) fn prepared_report_text(text: &str, identity: &Identity) -> String {
    mask::mask_text(scrub::scrub_text(text, identity), identity)
}

/// The text of a log as it goes in: the user name taken out, a password's
/// value blanked, email addresses, sign-in tokens, the PC name and Steam
/// sign-ins masked (#2156), and a
/// first line saying how much of the start was left out, when any was. The
/// folder paths are cut last: what comes before finds a name by its path.
fn prepared_log(
    kind: ReportFileKind,
    bytes: &[u8],
    left_out: u64,
    identity: &Identity,
    folder_paths: FolderPaths,
) -> Vec<u8> {
    let text = String::from_utf8_lossy(bytes);
    let scrubbed = if kind == ReportFileKind::ConsoleLog {
        scrub::scrub_text(&console_secrets::hide_console_passwords(&text), identity)
    } else {
        scrub::scrub_text(&text, identity)
    };
    let shown = mask::mask_contacts(secrets::hide_secret_values(&scrubbed));
    let masked = mask::mask_text(shown, identity);
    let text = user_name::hide_user_name(&masked, identity, |marked| match folder_paths {
        FolderPaths::Kept => marked,
        FolderPaths::Cut => cut_paths::cut_folder_paths(&marked),
    });
    if left_out == 0 {
        return text.into_bytes();
    }
    let mut out = msg::log_cut_note(left_out, bytes.len() as u64).into_bytes();
    out.extend_from_slice(text.as_bytes());
    out
}

/// `unix_secs` as a zip entry's date, in local time as zip tools read it,
/// or `None` outside the years a zip can hold (1980-2107).
fn zip_date(unix_secs: i64) -> Option<zip::DateTime> {
    let local = chrono::DateTime::from_timestamp(unix_secs, 0)?.with_timezone(&chrono::Local);
    let part = |n: u32| u8::try_from(n).ok();
    zip::DateTime::from_date_and_time(
        u16::try_from(local.year()).ok()?,
        part(local.month())?,
        part(local.day())?,
        part(local.hour())?,
        part(local.minute())?,
        part(local.second())?,
    )
    .ok()
}

/// Writes `bytes` as the entry `name` dated `modified` (the file's own
/// date, so whoever opens the report sees when a log was last written),
/// calling `progress` every [`PROGRESS_CHUNK_BYTES`].
fn add_entry<W: Write + Seek>(
    zip: &mut zip::ZipWriter<W>,
    name: &str,
    modified: Option<zip::DateTime>,
    bytes: &[u8],
    progress: &mut dyn FnMut(u64),
) -> Result<(), std::io::Error> {
    let mut options =
        SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    if let Some(date) = modified {
        options = options.last_modified_time(date);
    }
    zip.start_file(name, options)
        .map_err(std::io::Error::other)?;
    for chunk in bytes.chunks(PROGRESS_CHUNK_BYTES) {
        zip.write_all(chunk)?;
        progress(chunk.len() as u64);
    }
    Ok(())
}

/// The part of `share` bytes that `written` of `len` bytes stand for, in
/// whole numbers: progress counts a file's bytes read, and what is written
/// can be a little longer or shorter (a scrubbed log) or stand for only
/// part of them (a dump, whose masking took the rest). All of `len` is all
/// of `share`, so the last event reaches the total (#1621: a float scale
/// left an odd-sized dump one byte short).
fn scaled_share(written: u64, len: u64, share: u64) -> u64 {
    if len == 0 {
        return share;
    }
    let scaled = u128::from(written.min(len)) * u128::from(share) / u128::from(len);
    u64::try_from(scaled).unwrap_or(share)
}

/// The temporary name the zip is written under, renamed to `dest` only once
/// complete, so a failure never leaves a half-written report.
fn partial_path(dest: &Path) -> PathBuf {
    let mut name = dest.as_os_str().to_owned();
    name.push(".part");
    PathBuf::from(name)
}

/// Writes `bundle` to `dest` as a zip: `report.txt` at the top, the logs
/// under `logs/`, a crash dump under `crash dump/`. Every text file has the
/// user name replaced and every dump its account masked. Calls
/// `progress` as the files are read and compressed. Replaces a file already
/// at `dest` (the save dialog asked). Fails on the first file that can't be
/// read or the zip that can't be written, leaving nothing at `dest`.
pub fn write_report_zip(
    bundle: &ReportBundle<'_>,
    dest: &Path,
    progress: &mut dyn FnMut(BundleProgress),
) -> Result<BundleSummary, ReportError> {
    write_zip(bundle, FolderPaths::Kept, dest, progress)
}

/// [`write_report_zip`] for a zip that Studio sends: every path in its logs
/// is cut to its last name.
pub fn write_sent_zip(
    bundle: &ReportBundle<'_>,
    dest: &Path,
    progress: &mut dyn FnMut(BundleProgress),
) -> Result<BundleSummary, ReportError> {
    write_zip(bundle, FolderPaths::Cut, dest, progress)
}

fn write_zip(
    bundle: &ReportBundle<'_>,
    folder_paths: FolderPaths,
    dest: &Path,
    progress: &mut dyn FnMut(BundleProgress),
) -> Result<BundleSummary, ReportError> {
    let partial = partial_path(dest);
    let result = write_zip_to(bundle, folder_paths, &partial, progress).and_then(|summary| {
        std::fs::rename(&partial, dest).map_err(|source| ReportError::Write {
            path: dest.to_path_buf(),
            source,
        })?;
        Ok(summary)
    });
    if result.is_err() {
        // Our own temporary file: removing it is cleanup.
        let _ = std::fs::remove_file(&partial);
    }
    result
}

fn write_zip_to(
    bundle: &ReportBundle<'_>,
    folder_paths: FolderPaths,
    path: &Path,
    progress: &mut dyn FnMut(BundleProgress),
) -> Result<BundleSummary, ReportError> {
    let write_err = |source| ReportError::Write {
        path: path.to_path_buf(),
        source,
    };
    let file = std::fs::File::create(path).map_err(write_err)?;
    let mut zip = zip::ZipWriter::new(std::io::BufWriter::new(file));

    let total_bytes: u64 = bundle
        .files
        .iter()
        .map(|f| f.kept_bytes.unwrap_or(f.size_bytes))
        .sum();
    let mut done_bytes = 0u64;

    let text = prepared_report_text(bundle.report_text, bundle.identity);
    let now = zip_date(chrono::Local::now().timestamp());
    add_entry(
        &mut zip,
        REPORT_TEXT_NAME,
        now,
        text.as_bytes(),
        &mut |_| {},
    )
    .map_err(write_err)?;

    let mut cut_logs = 0;
    for file in bundle.files {
        progress(BundleProgress {
            done_bytes,
            total_bytes,
            file: file.name.clone(),
        });
        let (mut bytes, left_out) = read_kept(file).map_err(|source| ReportError::Read {
            path: file.path.clone(),
            source,
        })?;
        let read_len = bytes.len() as u64;
        let start = done_bytes;
        // A dump's masking takes about as long as its compression, so it
        // counts as the first half of the dump's share of the bar.
        let prepared_share = if file.kind == ReportFileKind::CrashDump {
            read_len / 2
        } else {
            0
        };
        let contents = if file.kind == ReportFileKind::CrashDump {
            mask::mask_bytes_with_progress(&mut bytes, bundle.identity, &mut |share| {
                progress(BundleProgress {
                    done_bytes: start + (prepared_share as f64 * share) as u64,
                    total_bytes,
                    file: file.name.clone(),
                });
            });
            bytes
        } else {
            if left_out > 0 {
                cut_logs += 1;
            }
            prepared_log(file.kind, &bytes, left_out, bundle.identity, folder_paths)
        };
        let written_share = read_len - prepared_share;
        let contents_len = contents.len() as u64;
        let written_from = start + prepared_share;
        let mut written = 0u64;
        let entry = format!("{}/{}", file.kind.zip_folder(), file.name);
        let modified = i64::try_from(file.modified_unix_secs)
            .ok()
            .and_then(zip_date);
        add_entry(&mut zip, &entry, modified, &contents, &mut |n| {
            written += n;
            progress(BundleProgress {
                done_bytes: written_from + scaled_share(written, contents_len, written_share),
                total_bytes,
                file: file.name.clone(),
            });
        })
        .map_err(write_err)?;
        done_bytes = start + read_len;
    }

    let mut writer = zip.finish().map_err(|source| ReportError::Zip {
        path: path.to_path_buf(),
        source,
    })?;
    writer.flush().map_err(write_err)?;
    drop(writer);
    let zip_bytes = std::fs::metadata(path).map_err(write_err)?.len();
    Ok(BundleSummary {
        zip_bytes,
        files: bundle.files.len(),
        cut_logs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;
    use chrono::TimeZone;

    const PROFILE: &str = r"D:\Users\Name";

    fn report_file(path: PathBuf, kind: ReportFileKind, kept_bytes: Option<u64>) -> ReportFile {
        let modified_unix_secs = std::fs::metadata(&path)
            .unwrap()
            .modified()
            .unwrap()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        ReportFile {
            name: path.file_name().unwrap().to_string_lossy().to_string(),
            from_byte: 0,
            size_bytes: std::fs::metadata(&path).unwrap().len(),
            path,
            kind,
            kept_bytes,
            modified_unix_secs,
        }
    }

    fn entry(zip_path: &Path, name: &str) -> Vec<u8> {
        let mut archive = zip::ZipArchive::new(std::fs::File::open(zip_path).unwrap()).unwrap();
        let mut out = Vec::new();
        archive
            .by_name(name)
            .unwrap()
            .read_to_end(&mut out)
            .unwrap();
        out
    }

    fn entry_names(zip_path: &Path) -> Vec<String> {
        let mut archive = zip::ZipArchive::new(std::fs::File::open(zip_path).unwrap()).unwrap();
        (0..archive.len())
            .map(|i| archive.by_index(i).unwrap().name().unwrap().to_string())
            .collect()
    }

    #[test]
    fn every_text_file_and_the_report_lose_the_user_name() {
        let dir = Scratch::new("report_zip_scrub");
        let log = dir.path().join("activity_20261130.md");
        std::fs::write(&log, r"* [10:00] Saved d:/users/NAME/Videos/a.mp4").unwrap();
        let files = [report_file(log, ReportFileKind::ActivityLog, None)];
        let dest = dir.path().join("report.zip");
        let bundle = ReportBundle {
            report_text: r"It broke in D:\Users\Name\Desktop",
            files: &files,
            identity: &Identity::from_profile(PROFILE),
        };
        let summary = write_report_zip(&bundle, &dest, &mut |_| {}).unwrap();
        assert_eq!(summary.files, 1);
        assert_eq!(
            entry_names(&dest),
            ["report.txt", "logs/activity_20261130.md"]
        );
        assert_eq!(
            String::from_utf8(entry(&dest, "report.txt")).unwrap(),
            r"It broke in %USERPROFILE%\Desktop"
        );
        assert_eq!(
            String::from_utf8(entry(&dest, "logs/activity_20261130.md")).unwrap(),
            "* [10:00] Saved %USERPROFILE%/Videos/a.mp4"
        );
        assert!(!partial_path(&dest).exists());
    }

    #[test]
    fn a_file_named_after_the_user_loses_the_name_in_every_zip() {
        let dir = Scratch::new("report_zip_named_file");
        let log = dir.path().join("hooks.log");
        std::fs::write(
            &log,
            "spray: built Name_star.png: 64x64\nD:\\Pictures\\name\\my name.png and Name\n\
             asked for `name_demos/anzio final/scrim.dem`\n",
        )
        .unwrap();
        let files = [report_file(log, ReportFileKind::HookLog, None)];
        let bundle = ReportBundle {
            report_text: "Name_star.png is missing",
            files: &files,
            identity: &Identity::from_profile(PROFILE),
        };
        let read = |zip: &Path, name| String::from_utf8(entry(zip, name)).unwrap();
        let saved = dir.path().join("saved.zip");
        write_report_zip(&bundle, &saved, &mut |_| {}).unwrap();
        assert_eq!(
            read(&saved, "logs/hooks.log"),
            "spray: built <user>_star.png: 64x64\nD:\\Pictures\\<user>\\my <user>.png and <user>\n\
             asked for `<user>_demos/anzio final/scrim.dem`\n"
        );
        let sent = dir.path().join("sent.zip");
        write_sent_zip(&bundle, &sent, &mut |_| {}).unwrap();
        assert_eq!(
            read(&sent, "logs/hooks.log"),
            "spray: built <user>_star.png: 64x64\nmy <user>.png and <user>\n\
             asked for `scrim.dem`\n"
        );
        // The user's own words go as they wrote them.
        assert_eq!(read(&sent, "report.txt"), "Name_star.png is missing");
    }

    #[test]
    fn only_a_sent_zip_has_its_logs_folder_paths_cut() {
        let dir = Scratch::new("report_zip_sent");
        let log = dir.path().join("activity_20261130.md");
        std::fs::write(&log, r"* Saved D:\Jane clips\a.mp4 and D:\Users\Name\b.mp4").unwrap();
        let files = [report_file(log, ReportFileKind::ActivityLog, None)];
        let bundle = ReportBundle {
            report_text: r"It broke in D:\Jane clips",
            files: &files,
            identity: &Identity::from_profile(PROFILE),
        };
        let read = |zip: &Path, name| String::from_utf8(entry(zip, name)).unwrap();
        let saved = dir.path().join("saved.zip");
        write_report_zip(&bundle, &saved, &mut |_| {}).unwrap();
        assert_eq!(
            read(&saved, "logs/activity_20261130.md"),
            r"* Saved D:\Jane clips\a.mp4 and %USERPROFILE%\b.mp4"
        );
        let sent = dir.path().join("sent.zip");
        write_sent_zip(&bundle, &sent, &mut |_| {}).unwrap();
        assert_eq!(
            read(&sent, "logs/activity_20261130.md"),
            "* Saved a.mp4 and b.mp4"
        );
        // The user's own words go as they wrote them.
        assert_eq!(read(&sent, "report.txt"), r"It broke in D:\Jane clips");
    }

    #[test]
    fn a_log_loses_the_pc_name_the_steam_sign_in_and_a_password_value() {
        let dir = Scratch::new("report_zip_identity");
        let log = dir.path().join("dodstudio_goldsrc_hooks_20261220.log");
        std::fs::write(
            &log,
            "[12:00:00] Opened \\\\GAMINGRIG7\\demos\\match.dem\n\
             [12:00:01] Steam user fragmaster42 signed in\n\
             [12:00:02] remote: Studio ran \"rcon_password hunter2\"\n",
        )
        .unwrap();
        let files = [report_file(log, ReportFileKind::HookLog, None)];
        let dest = dir.path().join("report.zip");
        let identity = Identity {
            computer_name: Some("GAMINGRIG7".to_string()),
            steam_logins: vec!["fragmaster42".to_string()],
            ..Identity::from_profile(PROFILE)
        };
        let bundle = ReportBundle {
            report_text: "Sent from \\\\GAMINGRIG7\\share as user fragmaster42; password abc",
            files: &files,
            identity: &identity,
        };
        write_report_zip(&bundle, &dest, &mut |_| {}).unwrap();
        assert_eq!(
            String::from_utf8(entry(&dest, "logs/dodstudio_goldsrc_hooks_20261220.log")).unwrap(),
            "[12:00:00] Opened \\\\xxxxxxxxxx\\demos\\match.dem\n\
             [12:00:01] Steam user xxxxxxxxxxxx signed in\n\
             [12:00:02] remote: Studio ran \"rcon_password <hidden>\"\n"
        );
        // The user's own words keep a password-like word's value: they
        // read the text before saving it.
        assert_eq!(
            String::from_utf8(entry(&dest, "report.txt")).unwrap(),
            "Sent from \\\\xxxxxxxxxx\\share as user xxxxxxxxxxxx; password abc"
        );
    }

    #[test]
    fn a_log_loses_email_addresses_and_tokens_and_the_users_own_text_keeps_them() {
        let dir = Scratch::new("report_zip_contacts");
        let log = dir.path().join("qconsole.log");
        let token = format!("{}{}", "ghp_", "a1B2c3D4".repeat(5));
        std::fs::write(
            &log,
            format!(
                "Jo: mail me, “jo@mail.example” or иван@почта.example, jo@mail.com.py\n\
                 érable: {token}\nplayed jane@2.dem\n"
            ),
        )
        .unwrap();
        let files = [report_file(log, ReportFileKind::HookLog, None)];
        let dest = dir.path().join("report.zip");
        let bundle = ReportBundle {
            report_text: "Answer me at jo@mail.example",
            files: &files,
            identity: &Identity::from_profile(PROFILE),
        };
        write_report_zip(&bundle, &dest, &mut |_| {}).unwrap();
        assert_eq!(
            String::from_utf8(entry(&dest, "logs/qconsole.log")).unwrap(),
            format!(
                "Jo: mail me, “xxxxxxxxxxxxxxx” or {}, xxxxxxxxxxxxxx\n\
                 érable: {}\nplayed jane@2.dem\n",
                "x".repeat("иван@почта.example".len()),
                "x".repeat(token.len())
            )
        );
        assert_eq!(
            String::from_utf8(entry(&dest, "report.txt")).unwrap(),
            "Answer me at jo@mail.example"
        );
    }

    #[test]
    fn a_log_over_the_cap_keeps_its_end_from_a_line_start_and_says_so() {
        let dir = Scratch::new("report_zip_cut");
        let log = dir.path().join("dodstudio_goldsrc_hooks_20261130.log");
        std::fs::write(&log, "first line\nsecond line\nthird line\n").unwrap();
        // 16 bytes from the end falls inside "second line".
        let files = [report_file(log, ReportFileKind::HookLog, Some(16))];
        let dest = dir.path().join("report.zip");
        let bundle = ReportBundle {
            report_text: "x",
            files: &files,
            identity: &Identity::from_profile(PROFILE),
        };
        let summary = write_report_zip(&bundle, &dest, &mut |_| {}).unwrap();
        assert_eq!(summary.cut_logs, 1);
        let text =
            String::from_utf8(entry(&dest, "logs/dodstudio_goldsrc_hooks_20261130.log")).unwrap();
        assert!(text.ends_with("\nthird line\n"), "{text}");
        assert!(!text.contains("second line"), "{text}");
        assert!(text.starts_with(&msg::log_cut_note(23, 11)), "{text}");
    }

    /// The console log at `dir`: an online game, then `ours`, then another
    /// online game; the report's part is `ours`.
    fn console_log(dir: &Path, ours: &str, kept_bytes: Option<u64>) -> ReportFile {
        let before = "] password online1\nserver chat\n";
        let path = dir.join("qconsole.log");
        std::fs::write(&path, format!("{before}{ours}more server chat\n")).unwrap();
        ReportFile {
            from_byte: before.len() as u64,
            size_bytes: ours.len() as u64,
            ..report_file(path, ReportFileKind::ConsoleLog, kept_bytes)
        }
    }

    #[test]
    fn only_the_last_games_part_of_the_console_log_goes_in_without_passwords() {
        let dir = Scratch::new("report_zip_console");
        let ours = "Playing D:\\Users\\Name\\demos\\a.dem\n] rcon_password hunter2\n\
                    \"rcon_password\" is \"hunter2\"\nJane :  pw is ktp\n";
        let files = [console_log(dir.path(), ours, None)];
        let bundle = ReportBundle {
            report_text: "x",
            files: &files,
            identity: &Identity::from_profile(PROFILE),
        };
        let read = |zip: &Path| String::from_utf8(entry(zip, "logs/qconsole.log")).unwrap();
        let hidden = "] rcon_password <hidden>\n\"rcon_password <hidden>\nJane :  pw <hidden>\n";
        let saved = dir.path().join("saved.zip");
        write_report_zip(&bundle, &saved, &mut |_| {}).unwrap();
        assert_eq!(
            read(&saved),
            format!("Playing %USERPROFILE%\\demos\\a.dem\n{hidden}")
        );
        let sent = dir.path().join("sent.zip");
        write_sent_zip(&bundle, &sent, &mut |_| {}).unwrap();
        assert_eq!(read(&sent), format!("Playing a.dem\n{hidden}"));
    }

    #[test]
    fn a_long_console_log_part_keeps_its_own_end() {
        let dir = Scratch::new("report_zip_console_cut");
        let files = [console_log(
            dir.path(),
            "first line\nsecond line\nthird line\n",
            Some(16),
        )];
        let dest = dir.path().join("report.zip");
        let bundle = ReportBundle {
            report_text: "x",
            files: &files,
            identity: &Identity::from_profile(PROFILE),
        };
        write_report_zip(&bundle, &dest, &mut |_| {}).unwrap();
        assert_eq!(
            String::from_utf8(entry(&dest, "logs/qconsole.log")).unwrap(),
            format!("{}third line\n", msg::log_cut_note(23, 11))
        );
    }

    #[test]
    fn a_crash_dump_goes_in_with_its_user_name_masked_and_its_length_kept() {
        let dir = Scratch::new("report_zip_dump");
        let dump = dir.path().join("hl.exe.5328.dmp");
        std::fs::write(&dump, b"MDMP\x00D:\\Users\\name\\hl.exe\x00").unwrap();
        let files = [report_file(dump, ReportFileKind::CrashDump, None)];
        let dest = dir.path().join("report.zip");
        let bundle = ReportBundle {
            report_text: "x",
            files: &files,
            identity: &Identity::from_profile(PROFILE),
        };
        write_report_zip(&bundle, &dest, &mut |_| {}).unwrap();
        assert_eq!(
            entry(&dest, "crash dump/hl.exe.5328.dmp"),
            b"MDMP\x00D:\\Users\\xxxx\\hl.exe\x00"
        );
    }

    #[test]
    fn progress_reaches_the_total_of_the_bytes_read() {
        let dir = Scratch::new("report_zip_progress");
        let log = dir.path().join("activity_20261130.md");
        std::fs::write(&log, vec![b'a'; 3 * PROGRESS_CHUNK_BYTES + 5]).unwrap();
        let files = [report_file(log, ReportFileKind::ActivityLog, None)];
        let dest = dir.path().join("report.zip");
        let bundle = ReportBundle {
            report_text: "x",
            files: &files,
            identity: &Identity::from_profile(PROFILE),
        };
        let mut seen = Vec::new();
        write_report_zip(&bundle, &dest, &mut |p| seen.push(p)).unwrap();
        let last = seen.last().unwrap();
        assert_eq!(last.total_bytes, 3 * PROGRESS_CHUNK_BYTES as u64 + 5);
        assert_eq!(last.done_bytes, last.total_bytes);
        assert!(seen.len() >= 4);
    }

    #[test]
    fn an_odd_sized_dumps_progress_reaches_its_total() {
        let dir = Scratch::new("report_zip_odd_dump");
        let dump = dir.path().join("hl.exe.1.dmp");
        // 47 bytes: 47 * (24 / 47) is just under 24 in floating point.
        let len = 47;
        std::fs::write(&dump, vec![b'.'; len]).unwrap();
        let files = [report_file(dump, ReportFileKind::CrashDump, None)];
        let dest = dir.path().join("report.zip");
        let bundle = ReportBundle {
            report_text: "x",
            files: &files,
            identity: &Identity::from_profile(PROFILE),
        };
        let mut seen = Vec::new();
        write_report_zip(&bundle, &dest, &mut |p| seen.push(p)).unwrap();
        let last = seen.last().unwrap();
        assert_eq!(last.total_bytes, len as u64);
        assert_eq!(last.done_bytes, last.total_bytes);
        assert!(seen.windows(2).all(|w| w[0].done_bytes <= w[1].done_bytes));
    }

    #[test]
    fn a_share_is_scaled_exactly_and_never_past_its_end() {
        assert_eq!(scaled_share(7, 7, 4), 4);
        assert_eq!(scaled_share(3, 7, 4), 1);
        assert_eq!(scaled_share(9, 7, 4), 4);
        assert_eq!(scaled_share(0, 0, 4), 4);
        assert_eq!(scaled_share(u64::MAX, u64::MAX, u64::MAX), u64::MAX);
    }

    #[test]
    fn a_file_that_vanished_fails_and_leaves_no_zip() {
        let dir = Scratch::new("report_zip_gone");
        let log = dir.path().join("activity_20261130.md");
        std::fs::write(&log, "x").unwrap();
        let files = [report_file(log.clone(), ReportFileKind::ActivityLog, None)];
        std::fs::remove_file(&log).unwrap();
        let dest = dir.path().join("report.zip");
        let bundle = ReportBundle {
            report_text: "x",
            files: &files,
            identity: &Identity::from_profile(PROFILE),
        };
        let err = write_report_zip(&bundle, &dest, &mut |_| {}).unwrap_err();
        assert!(matches!(err, ReportError::Read { .. }));
        assert!(!dest.exists());
        assert!(!partial_path(&dest).exists());
    }

    #[test]
    fn an_entry_carries_its_files_modified_date() {
        let dir = Scratch::new("report_zip_date");
        let log = dir.path().join("activity_20261130.md");
        std::fs::write(&log, "x").unwrap();
        let when = chrono::Local
            .with_ymd_and_hms(2026, 11, 29, 21, 14, 6)
            .unwrap();
        filetime::set_file_mtime(
            &log,
            filetime::FileTime::from_unix_time(when.timestamp(), 0),
        )
        .unwrap();
        let files = [report_file(log, ReportFileKind::ActivityLog, None)];
        let dest = dir.path().join("report.zip");
        let bundle = ReportBundle {
            report_text: "x",
            files: &files,
            identity: &Identity::from_profile(PROFILE),
        };
        write_report_zip(&bundle, &dest, &mut |_| {}).unwrap();
        let mut archive = zip::ZipArchive::new(std::fs::File::open(&dest).unwrap()).unwrap();
        let date = archive
            .by_name("logs/activity_20261130.md")
            .unwrap()
            .last_modified()
            .unwrap();
        assert_eq!(
            (
                date.year(),
                date.month(),
                date.day(),
                date.hour(),
                date.minute(),
                date.second()
            ),
            (2026, 11, 29, 21, 14, 6)
        );
    }

    #[test]
    fn an_existing_zip_at_the_destination_is_replaced() {
        let dir = Scratch::new("report_zip_replace");
        let dest = dir.path().join("report.zip");
        std::fs::write(&dest, "old").unwrap();
        let bundle = ReportBundle {
            report_text: "new",
            files: &[],
            identity: &Identity::from_profile(PROFILE),
        };
        write_report_zip(&bundle, &dest, &mut |_| {}).unwrap();
        assert_eq!(entry(&dest, "report.txt"), b"new");
    }
}
