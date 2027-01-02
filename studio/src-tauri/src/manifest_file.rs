// manifest_file.rs
// The capture manifest on disk (#19): `%APPDATA%\dod-studio\manifests\<session_id>.json`.
//
// A diagnostic record, and since #545 and #20 the capture batch's recovery
// record too: a separate lockfile would only repeat it. The in-memory
// `CaptureManifest` is what correlates takes to blocks while the app runs;
// once the process is gone nothing of it was left behind, so an unmatched take
// or an ordering bug could not be looked into after the fact.
//
// Written when the batch is planned (`outcome: "planned"`, no verdicts),
// again as `"planned"` each time Render While Capturing sends a clip to
// another capture drive (#1489) or the batch turns out to run on patched
// demos (`patched_route`), and once more when it ends (`"complete"`,
// `"cancelled"`, `"stopped"` (the app stopped it for lack of room, or the user after a
// clip), or `"error"`,
// with each block's verification verdict once the game ran). A batch that
// ends before its game starts rewrites it as `"cancelled"` or `"error"` with
// no verdicts (#1888). One that dies in between leaves the planned file,
// which is itself the useful signal. Since
// #545 it is also how Studio catches up on a batch that ran while it was
// closed (`batch_catch_up`), which rewrites the file as `"unwatched"`, and
// offers to capture the clips it never got to (`batch_resume.js`, #20). A
// batch with clips on a drive that isn't there stays `"planned"` with those
// clips alone (`Waiting`, `catch_up_drives`), until a start finds the drive or
// the user has Studio forget them (`"forgotten"`, `catch_up_forget`). Its
// project's file is kept current while the batch runs (`batch_project`). The
// Studio that has a batch in hand holds the `.lock` file beside its manifest
// (`batch_owner`), and keeps it until the batch's marks are in the project's
// file: `marks_unsaved` says they aren't yet (`batch_marks`).
//
// Best-effort throughout: a failed write is logged and never fails a batch.

use crate::capture_batch_end::PreGameEnd;
use crate::capture_manager::{CaptureManifest, VerifiedBlock};
use lock_recover::lock_or_recover;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Manifests kept; older ones are deleted when a new one is written. One
/// whose clips are still to be checked is kept beside them, however old
/// ([`prune`]).
const KEEP_MANIFESTS: usize = 50;

/// Beside the clips of a batch that a start couldn't look at, because their
/// drive wasn't there: what it knew, for the start that can. That one finds
/// only those clips in the file, so the ones already marked are left as the
/// user has them by then.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Waiting {
    /// The batch's other clips have been checked.
    pub(crate) others_checked: bool,
    /// The clip the game was recording when it closed, by take key: the
    /// console log that says so can be gone by then.
    pub(crate) recording_at_close: Option<String>,
}

/// Held by each write, so a rewrite of a planned file (`rewrite_planned_in`)
/// never lands on the outcome its batch just ended with.
static WRITING: Mutex<()> = Mutex::new(());

#[derive(Serialize)]
struct ManifestFile<'a> {
    session_id: &'a str,
    /// "planned", "complete", "cancelled", "stopped", "error", "unwatched" or
    /// "forgotten".
    outcome: &'a str,
    /// Seconds since the Unix epoch.
    written_at_unix: u64,
    capture_fps: i32,
    capture_mode: &'a str,
    agr_fps: i32,
    blocks: &'a [native::patch::CaptureBlock],
    /// Which highlight each payload index is, so a batch Studio stopped
    /// watching can be caught up on after a restart (#545).
    streak_uids: &'a [String],
    streak_sources: &'a [String],
    one_alone: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    project_path: Option<&'a str>,
    /// What the batch captured with (part of #1085), so a batch caught up
    /// after a restart records the same settings as a watched one.
    #[serde(skip_serializing_if = "Option::is_none")]
    settings: Option<&'a native::hlcr::take_settings::CaptureSettings>,
    /// Present once the batch has ended.
    #[serde(skip_serializing_if = "Option::is_none")]
    verified: Option<&'a [VerifiedBlock]>,
    /// Present while clips wait for their drive; `verified` then holds the
    /// others' verdicts.
    #[serde(skip_serializing_if = "Option::is_none")]
    waiting: Option<&'a Waiting>,
    /// The batch ended, and the marks on what it captured are not in the
    /// project's file yet.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    marks_unsaved: bool,
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn manifests_dir() -> PathBuf {
    native::shared::paths::get_appdata_dir().join("manifests")
}

/// `<session_id>.json`, with anything but ASCII letters, digits, `-` and `_`
/// replaced, since the id comes from the frontend.
fn file_name(session_id: &str) -> String {
    let safe: String = session_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if safe.is_empty() {
        format!("session_{}.json", unix_now())
    } else {
        format!("{safe}.json")
    }
}

/// Where the batch `session_id`'s manifest is in `dir`.
pub(crate) fn path_in(dir: &Path, session_id: &str) -> PathBuf {
    dir.join(file_name(session_id))
}

/// Writes this batch's manifest file as it ends, with each clip's verdict.
/// Logs and returns on error.
pub(crate) fn write_ended(manifest: &CaptureManifest, outcome: &str, verified: &[VerifiedBlock]) {
    write_ended_in(&manifests_dir(), manifest, outcome, verified);
}

pub(crate) fn write_ended_in(
    dir: &Path,
    manifest: &CaptureManifest,
    outcome: &str,
    verified: &[VerifiedBlock],
) -> Option<PathBuf> {
    let marks = has_marks(manifest, verified);
    let _one_write = lock_or_recover(&WRITING);
    write_locked(dir, manifest, outcome, Some(verified), None, marks)
}

/// Whether `verified` marks anything in a project's file. Without a project
/// there is no file for the marks, and the queue that holds them goes with
/// Studio.
fn has_marks(manifest: &CaptureManifest, verified: &[VerifiedBlock]) -> bool {
    manifest.project_path.is_some()
        && can_be_caught_up(manifest)
        && verified.iter().any(|clip| clip.captured)
}

/// Writes (or rewrites) this batch's manifest file. Logs and returns on error.
pub fn write(manifest: &CaptureManifest, outcome: &str, verified: Option<&[VerifiedBlock]>) {
    write_in(&manifests_dir(), manifest, outcome, verified);
}

/// Closes the manifest file of a batch that ended before its game started
/// with `end`'s outcome (#1888), so the next start's catch-up doesn't check
/// it. `written` is the slot holding this batch's manifest, or `None` before
/// it wrote one: the slot then still holds the last batch's, which must stay.
pub(crate) fn close_before_game(
    written: Option<&Mutex<Option<CaptureManifest>>>,
    end: &PreGameEnd,
) {
    close_before_game_in(&manifests_dir(), written, end);
}

fn close_before_game_in(
    dir: &Path,
    written: Option<&Mutex<Option<CaptureManifest>>>,
    end: &PreGameEnd,
) {
    if let Some(slot) = written
        && let Some(manifest) = lock_or_recover(slot).as_ref()
    {
        write_in(dir, manifest, end.outcome(), None);
    }
}

pub(crate) fn write_in(
    dir: &Path,
    manifest: &CaptureManifest,
    outcome: &str,
    verified: Option<&[VerifiedBlock]>,
) -> Option<PathBuf> {
    let _one_write = lock_or_recover(&WRITING);
    write_locked(dir, manifest, outcome, verified, None, false)
}

/// Keeps `manifest`, which holds only the clips still to be looked at, for the
/// start that finds their drive. `verified`: the clips checked now.
pub(crate) fn write_waiting_in(
    dir: &Path,
    manifest: &CaptureManifest,
    waiting: &Waiting,
    verified: &[VerifiedBlock],
) {
    let marks = has_marks(manifest, verified);
    let _one_write = lock_or_recover(&WRITING);
    write_locked(
        dir,
        manifest,
        "planned",
        Some(verified),
        Some(waiting),
        marks,
    );
}

/// Rewrites the file of a batch that hasn't ended with what `manifest` holds
/// now. Returns whether it did: a batch with an outcome keeps its file.
pub(crate) fn rewrite_planned_in(dir: &Path, manifest: &CaptureManifest) -> bool {
    let _one_write = lock_or_recover(&WRITING);
    let planned = std::fs::read(path_in(dir, &manifest.session_id))
        .ok()
        .and_then(|file| serde_json::from_slice::<ManifestRecord>(&file).ok())
        .is_some_and(|record| record.outcome == "planned");
    planned && write_locked(dir, manifest, "planned", None, None, false).is_some()
}

/// Gives the batch `session_id` an outcome if it has none yet, and leaves the
/// rest of its file as it is. Returns how many clips were still to be looked
/// at: 0 when the batch has an outcome by now, or no file.
pub(crate) fn end_planned_in(
    dir: &Path,
    session_id: &str,
    outcome: &str,
) -> std::io::Result<usize> {
    let _one_write = lock_or_recover(&WRITING);
    let file = match std::fs::read(path_in(dir, session_id)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        read => read?,
    };
    let mut record: serde_json::Value = serde_json::from_slice(&file)?;
    if record["outcome"] != "planned" {
        return Ok(0);
    }
    let clips = record["blocks"].as_array().map_or(0, Vec::len);
    record["outcome"] = outcome.into();
    record["written_at_unix"] = unix_now().into();
    replace(dir, session_id, &record)?;
    Ok(clips)
}

/// [`write_in`], for a caller that holds [`WRITING`].
fn write_locked(
    dir: &Path,
    manifest: &CaptureManifest,
    outcome: &str,
    verified: Option<&[VerifiedBlock]>,
    waiting: Option<&Waiting>,
    marks_unsaved: bool,
) -> Option<PathBuf> {
    let body = ManifestFile {
        session_id: &manifest.session_id,
        outcome,
        written_at_unix: unix_now(),
        capture_fps: manifest.capture_fps,
        capture_mode: &manifest.capture_mode,
        agr_fps: manifest.agr_fps,
        blocks: &manifest.blocks,
        streak_uids: &manifest.streak_uids,
        streak_sources: &manifest.streak_sources,
        one_alone: manifest.one_alone,
        project_path: manifest.project_path.as_deref(),
        settings: manifest.settings.as_ref(),
        verified,
        waiting,
        marks_unsaved,
    };
    replace(dir, &manifest.session_id, &body)
        .inspect_err(|e| {
            native::log_markdown(&crate::messages::batch::manifest_not_written(
                dir.display(),
                e,
            ));
        })
        .ok()
}

/// Notes that the marks of the batch `session_id` are in its project's file,
/// or not wanted there. A batch with no file, or none to save, is left alone.
pub(crate) fn set_marks_saved_in(dir: &Path, session_id: &str) -> std::io::Result<()> {
    let _one_write = lock_or_recover(&WRITING);
    let file = match std::fs::read(path_in(dir, session_id)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        read => read?,
    };
    let mut record: serde_json::Value = serde_json::from_slice(&file)?;
    let noted = record
        .as_object_mut()
        .and_then(|r| r.remove("marks_unsaved"));
    if noted.is_some() {
        replace(dir, session_id, &record)?;
    }
    Ok(())
}

/// Whether the marks of the batch `session_id` are still to be saved.
pub(crate) fn marks_unsaved_in(dir: &Path, session_id: &str) -> bool {
    unsaved_record_in(dir, session_id).is_some()
}

/// What an earlier start found of the batch `session_id`, whose other clips
/// waited for a drive, when those marks are still to be saved.
pub(crate) fn unsaved_verdicts_in(dir: &Path, session_id: &str) -> Vec<VerifiedBlock> {
    unsaved_record_in(dir, session_id)
        .map(|record| record.verdicts())
        .unwrap_or_default()
}

fn unsaved_record_in(dir: &Path, session_id: &str) -> Option<ManifestRecord> {
    let _one_write = lock_or_recover(&WRITING);
    let file = std::fs::read(path_in(dir, session_id)).ok()?;
    serde_json::from_slice::<ManifestRecord>(&file)
        .ok()
        .filter(|record| record.marks_unsaved)
}

/// Puts `body` in place of the batch `session_id`'s file, whole or not at all,
/// and clears away what the folder no longer needs.
fn replace(dir: &Path, session_id: &str, body: &impl Serialize) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = path_in(dir, session_id);
    crate::file_replace::replace(&path, &serde_json::to_string_pretty(body)?)?;
    prune(dir, KEEP_MANIFESTS);
    crate::batch_owner::sweep(dir);
    Ok(path)
}

/// A manifest file read back: its outcome and the batch it planned.
#[derive(Deserialize)]
struct ManifestRecord {
    outcome: String,
    #[serde(default)]
    waiting: Option<Waiting>,
    #[serde(default)]
    marks_unsaved: bool,
    /// Read into their own type one by one, so a verdict from another version
    /// never costs the others or the rest of the file.
    #[serde(default)]
    verified: Option<Vec<serde_json::Value>>,
    #[serde(flatten)]
    manifest: CaptureManifest,
}

impl ManifestRecord {
    /// The verdicts this version can read; the log counts any other.
    fn verdicts(&self) -> Vec<VerifiedBlock> {
        let all = self.verified.as_deref().unwrap_or_default();
        let read: Vec<VerifiedBlock> = all
            .iter()
            .filter_map(|clip| serde_json::from_value(clip.clone()).ok())
            .collect();
        if read.len() < all.len() {
            native::log_markdown(&crate::messages::catch_up::verdicts_not_read(
                &self.manifest.session_id,
                all.len() - read.len(),
            ));
        }
        read
    }
}

/// A batch that ended, with what the check of its takes found. Clips that
/// still wait for a drive aren't in it.
pub(crate) struct EndedBatch {
    pub(crate) manifest: CaptureManifest,
    /// Whether Studio watched it to its end, rather than caught up on it.
    pub(crate) watched: bool,
    pub(crate) verified: Vec<VerifiedBlock>,
}

/// The batches in `dir` whose marks are still to be saved, oldest first.
pub(crate) fn read_unsaved_marks_in(dir: &Path) -> Vec<EndedBatch> {
    let mut ended: Vec<EndedBatch> = records_in(dir)
        .filter(|r| r.marks_unsaved)
        .map(|r| EndedBatch {
            // Only a batch caught up on has clips that wait, or given up.
            watched: ![
                crate::batch_catch_up::OUTCOME_UNWATCHED,
                crate::catch_up_forget::OUTCOME_FORGOTTEN,
                "planned",
            ]
            .contains(&r.outcome.as_str()),
            verified: r.verdicts(),
            manifest: r.manifest,
        })
        .filter(|batch| !batch.verified.is_empty())
        .collect();
    ended.sort_by(|a, b| a.manifest.session_id.cmp(&b.manifest.session_id));
    ended
}

/// Every manifest in `dir` that can be read. One that can't is skipped: these
/// are best-effort records.
fn records_in(dir: &Path) -> impl Iterator<Item = ManifestRecord> {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    entries
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .filter_map(|p| serde_json::from_slice(&std::fs::read(p).ok()?).ok())
}

/// Every manifest in `dir` whose batch never reached an outcome: still
/// "planned", so Studio stopped watching it before it ended (#545). A file
/// that does not parse is skipped; these are best-effort records.
pub fn read_planned_in(dir: &Path) -> Vec<CaptureManifest> {
    let planned = read_planned_and_waiting_in(dir);
    planned.into_iter().map(|(manifest, _)| manifest).collect()
}

/// [`read_planned_in`], with what is kept of a batch whose clips wait for
/// their drive.
pub(crate) fn read_planned_and_waiting_in(dir: &Path) -> Vec<(CaptureManifest, Option<Waiting>)> {
    let mut planned: Vec<(CaptureManifest, Option<Waiting>)> = records_in(dir)
        .filter(|r| r.outcome == "planned")
        .map(|r| (r.manifest, r.waiting))
        .collect();
    planned.sort_by(|(a, _), (b, _)| a.session_id.cmp(&b.session_id));
    planned
}

/// Whether a start can check the clips of a batch that never reached an
/// outcome. One written before the highlight ids existed can't be mapped back
/// to highlights; a Test Capture's never marks a highlight or feeds its take
/// back (#2113).
pub(crate) fn can_be_caught_up(manifest: &CaptureManifest) -> bool {
    !manifest.streak_uids.is_empty()
        && !manifest.blocks.is_empty()
        && !crate::test_capture::is_test_session(&manifest.session_id)
}

/// Whether the manifest file `read` may hold clips still to be checked, now or
/// once their drive is back, or marks still to be saved. A file that can't be
/// read just now may; one that does not parse holds none a start could read
/// either.
fn may_wait(read: std::io::Result<Vec<u8>>) -> bool {
    let Ok(file) = read else { return true };
    serde_json::from_slice::<ManifestRecord>(&file).is_ok_and(|record| {
        record.marks_unsaved || record.outcome == "planned" && can_be_caught_up(&record.manifest)
    })
}

/// Deletes all but the `keep` most recently modified `.json` files in `dir`.
/// A batch whose clips are still to be checked stays: it isn't rewritten while
/// they wait for a drive, so it grows old, and nothing else knows of them.
fn prune(dir: &Path, keep: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    if files.len() <= keep {
        return;
    }
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    let old = files.into_iter().skip(keep).map(|(_, path)| path);
    for path in old.filter(|path| !may_wait(std::fs::read(path))) {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    fn manifest(session_id: &str) -> CaptureManifest {
        CaptureManifest {
            session_id: session_id.to_string(),
            blocks: Vec::new(),
            capture_fps: 300,
            capture_mode: String::new(),
            agr_fps: 0,
            streak_uids: Vec::new(),
            streak_sources: Vec::new(),
            one_alone: false,
            project_path: None,
            settings: None,
        }
    }

    fn block() -> native::patch::types::CaptureBlock {
        native::patch::types::CaptureBlock {
            demo_name: "a".into(),
            block_index: 0,
            drive_index: 0,
            take_folder: "a_b0".into(),
            take_key: "s/a_b0".into(),
            source_streak_indices: vec![0],
            start_tick: 0,
            end_tick: 0,
            record_start_tick: 0,
            record_stop_tick: 0,
            ramped_gaps: 0,
            plan: None,
            planned_bytes: None,
            route_link: None,
        }
    }

    #[test]
    fn only_planned_manifests_are_read_back_with_what_they_recorded() {
        let dir = Scratch::new("manifest_file_read_planned");
        let mut open = manifest("session_open");
        open.streak_uids = vec!["a.dem#1#10#20".to_string()];
        open.streak_sources = vec!["a.dem".to_string()];
        open.one_alone = true;
        open.project_path = Some("p.json".to_string());
        open.capture_mode = "agr".to_string();
        open.agr_fps = 60;
        write_in(&dir, &open, "planned", None).expect("written");
        write_in(&dir, &manifest("session_done"), "complete", Some(&[])).expect("written");
        std::fs::write(dir.path().join("broken.json"), "{ not json").unwrap();

        let planned = read_planned_in(&dir);
        assert_eq!(planned.len(), 1);
        let m = &planned[0];
        assert_eq!(m.session_id, "session_open");
        assert_eq!(m.streak_uids, open.streak_uids);
        assert_eq!(m.streak_sources, open.streak_sources);
        assert!(m.one_alone);
        assert_eq!(m.project_path.as_deref(), Some("p.json"));
        assert_eq!(
            (m.capture_mode.as_str(), m.agr_fps, m.capture_fps),
            ("agr", 60, 300)
        );
    }

    /// #1888: a batch that ended before its game started closes the
    /// manifest it wrote with the end's outcome, and the next start's
    /// catch-up no longer reads it back.
    #[test]
    fn a_manifest_closed_before_the_game_is_not_read_back() {
        for end in [
            PreGameEnd::Cancelled("Cancelled".into()),
            PreGameEnd::Failed("no room".into()),
        ] {
            let dir = Scratch::new("manifest_file_closed_before_game");
            let m = manifest("session_early_end");
            write_in(&dir, &m, "planned", None).expect("written");
            assert_eq!(read_planned_in(&dir).len(), 1);
            let slot = Mutex::new(Some(m));
            close_before_game_in(&dir, Some(&slot), &end);
            let file = std::fs::read_to_string(dir.path().join("session_early_end.json")).unwrap();
            assert!(file.contains(&format!("\"{}\"", end.outcome())), "{file}");
            assert!(read_planned_in(&dir).is_empty(), "{end:?}");
        }
    }

    /// #1888: before this batch wrote its manifest the slot holds the last
    /// batch's, and an end then leaves every file as it was.
    #[test]
    fn an_end_before_the_manifest_is_written_leaves_the_last_batchs_file() {
        let dir = Scratch::new("manifest_file_end_before_written");
        let last = manifest("session_last");
        let path = write_in(&dir, &last, "complete", Some(&[])).expect("written");
        let before = std::fs::read(&path).unwrap();
        let _slot = Mutex::new(Some(last));
        close_before_game_in(&dir, None, &PreGameEnd::Cancelled("Cancelled".into()));
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }

    #[test]
    fn a_planned_manifest_reads_back_the_settings_it_captured_with() {
        let dir = Scratch::new("manifest_file_settings");
        let mut open = manifest("session_settings");
        open.streak_uids = vec!["a.dem#1#10#20".to_string()];
        let settings = native::hlcr::take_settings::CaptureSettings {
            width: 2560,
            lines: vec!["mirv_fov 105".to_string()],
            hash: "v1-0123456789abcdef".to_string(),
            ..Default::default()
        };
        open.settings = Some(settings.clone());
        write_in(&dir, &open, "planned", None).expect("written");
        let planned = read_planned_in(&dir);
        assert_eq!(planned[0].settings, Some(settings));
    }

    #[test]
    fn a_manifest_from_before_the_highlight_ids_still_reads() {
        let dir = Scratch::new("manifest_file_read_old");
        std::fs::write(
            dir.path().join("session_old.json"),
            r#"{"session_id":"session_old","outcome":"planned","written_at_unix":1,"capture_fps":300,"blocks":[]}"#,
        )
        .unwrap();
        let planned = read_planned_in(&dir);
        assert_eq!(planned.len(), 1);
        assert!(planned[0].streak_uids.is_empty());
        assert!(planned[0].project_path.is_none());
        assert!(planned[0].settings.is_none());
    }

    #[test]
    fn the_session_id_becomes_a_safe_file_name() {
        assert_eq!(
            file_name("session_20260928_010203"),
            "session_20260928_010203.json"
        );
        assert_eq!(file_name("../evil id"), "___evil_id.json");
        assert!(file_name("").starts_with("session_"));
    }

    #[test]
    fn a_manifest_is_written_then_rewritten_with_its_outcome() {
        let dir = Scratch::new("manifest_file_write");
        let m = manifest("session_a");

        let path = write_in(&dir, &m, "planned", None).expect("written");
        let planned: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(planned["outcome"], "planned");
        assert_eq!(planned["capture_fps"], 300);
        assert!(planned.get("verified").is_none());

        write_in(&dir, &m, "complete", Some(&[])).expect("rewritten");
        let done: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(done["outcome"], "complete");
        assert!(done["verified"].is_array());
    }

    #[test]
    fn only_the_newest_manifests_are_kept() {
        let dir = Scratch::new("manifest_file_prune");
        for i in 0..4 {
            std::fs::write(dir.path().join(format!("s{i}.json")), "{}").unwrap();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        std::fs::write(dir.path().join("notes.txt"), "kept").unwrap();
        prune(&dir, 2);

        let mut left: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, vec!["notes.txt", "s2.json", "s3.json"]);
    }

    /// A batch whose clips wait for an unplugged drive isn't rewritten, so 50
    /// newer batches make it the oldest: its clips were then never checked.
    #[test]
    fn a_batch_whose_clips_wait_is_kept_however_old() {
        let dir = Scratch::new("manifest_file_prune_planned");
        let with_a_clip = |session_id: &str| CaptureManifest {
            blocks: vec![block()],
            streak_uids: vec!["a.dem#1#10#20".into()],
            ..manifest(session_id)
        };
        let waiting = with_a_clip("s0_waiting");
        write_waiting_in(&dir, &waiting, &Waiting::default(), &[]);
        std::fs::write(dir.join("s1_broken.json"), b"{").unwrap();
        // What no start ever settles would stay for good.
        let test = with_a_clip("test_capture_1");
        assert!(crate::test_capture::is_test_session(&test.session_id));
        write_in(&dir, &test, "planned", None);
        let no_clips = CaptureManifest {
            blocks: Vec::new(),
            ..with_a_clip("s1_no_clips")
        };
        write_in(&dir, &no_clips, "planned", None);
        let no_ids = CaptureManifest {
            streak_uids: Vec::new(),
            ..with_a_clip("s1_no_ids")
        };
        write_in(&dir, &no_ids, "planned", None);
        for name in ["s2", "s3", "s4"] {
            std::thread::sleep(std::time::Duration::from_millis(20));
            write_in(&dir, &manifest(name), "complete", None);
        }

        prune(&dir, 2);

        let mut left: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["s0_waiting.json", "s3.json", "s4.json"]);
    }

    #[test]
    fn a_manifest_that_cannot_be_read_just_now_may_hold_waiting_clips() {
        assert!(may_wait(Err(std::io::ErrorKind::PermissionDenied.into())));
        assert!(!may_wait(Ok(b"{".to_vec())));
    }
}
