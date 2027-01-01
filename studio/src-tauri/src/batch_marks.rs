// batch_marks.rs
// Whether what a batch captured is marked in its project's file yet.
//
// A batch's end marks its highlights in the open project, which the user saves
// when they like; the check after a batch that ran on without Studio marks
// them in the project's file, which another program may hold at that moment.
// Until the marks are in the file, the batch's manifest says so
// (`marks_unsaved`), and a start that finds such a batch, because Studio
// crashed or the PC lost power or restarted before the save, hands it to the
// page to be marked again, by what the check after the batch found. The page
// says when the marks are saved, or when the user chose not to save them.
//
// The Studio whose page still has to say so keeps the batch in hand
// (`batch_owner`), so a second window leaves it alone.

use crate::batch_catch_up::CaughtUpBatch;
use crate::batch_owner::BatchOwner;
use lock_recover::lock_or_recover;
use native::log_markdown;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// A batch in this Studio's hands until its marks are saved.
struct Held {
    dir: PathBuf,
    session_id: String,
    owner: BatchOwner,
}

static HELD: Mutex<Vec<Held>> = Mutex::new(Vec::new());

/// Takes the batch `session_id` in hand, also one this Studio holds for its
/// unsaved marks. `None` while another Studio has it.
pub(crate) fn claim(dir: &Path, session_id: &str) -> Option<BatchOwner> {
    let mut held = lock_or_recover(&HELD);
    match held
        .iter()
        .position(|h| h.dir == dir && h.session_id == session_id)
    {
        Some(at) => Some(held.swap_remove(at).owner),
        None => crate::batch_owner::claim(dir, session_id),
    }
}

/// Keeps the batch `session_id`, whose manifest is in `dir`, in hand while its
/// marks are to be saved, and lets go of it otherwise.
pub(crate) fn hold_while_unsaved(dir: &Path, session_id: String, owner: BatchOwner) {
    // Taken before the look, as `marks_saved_in` does: a page that answers
    // first has settled the file by then.
    let mut held = lock_or_recover(&HELD);
    if crate::manifest_file::marks_unsaved_in(dir, &session_id) {
        held.push(Held {
            dir: dir.to_path_buf(),
            session_id,
            owner,
        });
    }
}

/// The running batch's place in this Studio's hands: dropped with the thread
/// that watches the batch, it goes on for as long as its marks aren't saved.
pub(crate) struct BatchInHand {
    dir: PathBuf,
    session_id: String,
    owner: Option<BatchOwner>,
}

impl BatchInHand {
    /// Takes the batch `session_id` in hand, for the manifest in `dir`.
    pub(crate) fn claim(dir: PathBuf, session_id: &str) -> Self {
        let owner = crate::batch_owner::claim(&dir, session_id);
        Self {
            dir,
            session_id: session_id.to_string(),
            owner,
        }
    }
}

impl Drop for BatchInHand {
    fn drop(&mut self) {
        if let Some(owner) = self.owner.take() {
            hold_while_unsaved(&self.dir, std::mem::take(&mut self.session_id), owner);
        }
    }
}

/// The batches whose marks never reached their project's file, for the page to
/// mark again, and held until it says how that went; with `project`, just those
/// of the project file it names. One of `found`, which the page gets anyway, is
/// left out, one in another window's hands too, and so is one whose project is on a drive that isn't
/// there: a later start finds it.
pub(crate) fn unsaved_in(
    dir: &Path,
    project: Option<&str>,
    found: &[CaughtUpBatch],
) -> Vec<CaughtUpBatch> {
    crate::manifest_file::read_unsaved_marks_in(dir)
        .into_iter()
        .filter_map(|ended| {
            let session_id = ended.manifest.session_id.clone();
            if found.iter().any(|b| b.session_id == session_id) {
                return None;
            }
            let file = ended
                .manifest
                .project_path
                .clone()
                .map(crate::batch_project::project_file_now);
            if project.is_some() && project != file.as_deref() {
                return None;
            }
            let away = crate::catch_up_drives::out_of_reach(&[], file.as_deref());
            if !away.folders.is_empty() {
                log_markdown(&crate::messages::catch_up::marks_wait_for_project(
                    &session_id,
                    away.folders[0].display(),
                ));
                return None;
            }
            // Held already after a page reload: the new page marks it then.
            let ours = lock_or_recover(&HELD)
                .iter()
                .any(|h| h.dir == dir && h.session_id == session_id);
            if !ours {
                hold_while_unsaved(
                    dir,
                    session_id.clone(),
                    crate::batch_owner::claim(dir, &session_id)?,
                );
                // Saved by the window that had it in hand until now.
                if !crate::manifest_file::marks_unsaved_in(dir, &session_id) {
                    return None;
                }
            }
            log_markdown(&crate::messages::catch_up::marks_never_saved(&session_id));
            Some(CaughtUpBatch::again(ended, file))
        })
        .collect()
}

/// The batches whose marks never reached `project_path`, for the page that has
/// just opened it: it may have been out of reach at the start, and what the
/// user does in it next must come after them.
#[tauri::command(async)]
pub fn unsaved_batch_marks(project_path: String) -> Vec<CaughtUpBatch> {
    unsaved_in(
        &crate::manifest_file::manifests_dir(),
        Some(&project_path),
        &[],
    )
}

/// Settles the batches `session_ids`: their marks are in the project's file,
/// or the user chose not to save them. Lets go of each.
#[tauri::command(async)]
pub fn batch_marks_saved(session_ids: Vec<String>) {
    marks_saved_in(&crate::manifest_file::manifests_dir(), &session_ids);
}

fn marks_saved_in(dir: &Path, session_ids: &[String]) {
    let mut held = lock_or_recover(&HELD);
    for session_id in session_ids {
        if let Err(e) = crate::manifest_file::set_marks_saved_in(dir, session_id) {
            log_markdown(&crate::messages::catch_up::marks_saved_not_noted(
                session_id, e,
            ));
        }
    }
    held.retain(|h| h.dir != dir || !session_ids.contains(&h.session_id));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture_manager::{CaptureManifest, VerifiedBlock};
    use crate::test_support::Scratch;

    fn clip(index: usize, captured: bool) -> VerifiedBlock {
        VerifiedBlock {
            take_key: format!("s/chain_01_b{index}"),
            take_folder: format!("caps/s/chain_01_b{index}"),
            source_streak_indices: vec![index],
            captured,
            ..VerifiedBlock::default()
        }
    }

    fn planned_clip(index: usize) -> native::patch::CaptureBlock {
        native::patch::CaptureBlock {
            demo_name: "dodstudio_chain_01".into(),
            block_index: index,
            drive_index: 0,
            take_folder: format!("caps/s/chain_01_b{index}").into(),
            take_key: format!("s/chain_01_b{index}"),
            source_streak_indices: vec![index],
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

    /// A batch of two clips, started from a project in `dir`.
    fn batch(dir: &Path, session_id: &str) -> CaptureManifest {
        CaptureManifest {
            session_id: session_id.into(),
            blocks: vec![planned_clip(0), planned_clip(1)],
            capture_fps: 300,
            capture_mode: "frame_sequence".into(),
            agr_fps: 0,
            streak_uids: vec!["a.dem#1#10#20".into(), "a.dem#1#30#40".into()],
            streak_sources: vec!["a.dem".into(), "a.dem".into()],
            one_alone: false,
            project_path: Some(dir.join("movie.dodstudio").display().to_string()),
            settings: None,
        }
    }

    /// Ends `manifest`'s batch as a watched one does, with this Studio's hold.
    fn end_watched(dir: &Path, manifest: &CaptureManifest, clips: &[VerifiedBlock]) {
        let in_hand = BatchInHand::claim(dir.to_path_buf(), &manifest.session_id);
        crate::manifest_file::write_ended_in(dir, manifest, "complete", clips);
        drop(in_hand);
    }

    /// Lets go of what this Studio holds in `dir`, as its crash does.
    fn crash(dir: &Path) {
        lock_or_recover(&HELD).retain(|h| h.dir != dir);
    }

    #[test]
    fn a_batch_whose_marks_were_never_saved_comes_back_at_the_next_start() {
        let dir = Scratch::new("batch_marks_crash");
        end_watched(&dir, &batch(&dir, "s"), &[clip(0, true), clip(1, false)]);
        crash(&dir);

        let found = unsaved_in(&dir, None, &[]);
        assert_eq!(found.len(), 1);
        assert!(found[0].marks_lost && found[0].watched);
        assert_eq!(found[0].streak_uids.len(), 2);
        let captured: Vec<bool> = found[0].blocks.iter().map(|b| b.captured).collect();
        assert_eq!(captured, [true, false]);

        // Not saved this time either: the start after that finds it again.
        crash(&dir);
        assert_eq!(unsaved_in(&dir, None, &[]).len(), 1);
    }

    #[test]
    fn saved_marks_are_not_made_again() {
        let dir = Scratch::new("batch_marks_saved");
        end_watched(&dir, &batch(&dir, "s"), &[clip(0, true)]);
        marks_saved_in(&dir, &["s".to_string()]);
        assert!(unsaved_in(&dir, None, &[]).is_empty());
        // And nothing holds the batch any more.
        assert!(crate::batch_owner::claim(&dir, "s").is_some());
    }

    #[test]
    fn a_second_window_leaves_the_first_ones_batch_alone() {
        let dir = Scratch::new("batch_marks_second_window");
        end_watched(&dir, &batch(&dir, "s"), &[clip(0, true)]);
        assert!(
            crate::batch_owner::claim(&dir, "s").is_none(),
            "the first window holds it until its project is saved"
        );
        // The first window's own page, loaded again, does get it.
        assert_eq!(unsaved_in(&dir, None, &[]).len(), 1);

        crash(&dir);
        let other = crate::batch_owner::claim(&dir, "s").unwrap();
        assert!(unsaved_in(&dir, None, &[]).is_empty());
        drop(other);
    }

    /// Some of a batch's clips wait for a drive, and the others' marks were
    /// never saved. Once they are, only the waiting clips are left.
    #[test]
    fn the_checked_clips_of_a_batch_that_waits_come_back_until_they_are_saved() {
        let dir = Scratch::new("batch_marks_waiting");
        let mut left = batch(&dir, "s");
        left.blocks.remove(0);
        let waiting = crate::manifest_file::Waiting::default();
        crate::manifest_file::write_waiting_in(&dir, &left, &waiting, &[clip(0, true)]);

        let found = unsaved_in(&dir, None, &[]);
        assert_eq!(found.len(), 1);
        assert!(!found[0].watched);
        assert_eq!(found[0].blocks[0].take_key, "s/chain_01_b0");
        assert_eq!(found[0].blocks.len(), 1);

        marks_saved_in(&dir, &["s".to_string()]);
        assert!(unsaved_in(&dir, None, &[]).is_empty());
        assert!(crate::manifest_file::unsaved_verdicts_in(&dir, "s").is_empty());
        assert_eq!(crate::manifest_file::read_planned_in(&dir).len(), 1);
    }

    #[test]
    fn a_project_that_is_opened_asks_for_its_own() {
        let dir = Scratch::new("batch_marks_project");
        end_watched(&dir, &batch(&dir, "s"), &[clip(0, true)]);
        let own = batch(&dir, "s").project_path.unwrap();
        assert_eq!(unsaved_in(&dir, Some(&own), &[]).len(), 1);
        assert!(unsaved_in(&dir, Some("other.dodstudio"), &[]).is_empty());
    }

    #[test]
    fn a_verdict_of_another_version_costs_only_itself() {
        let dir = Scratch::new("batch_marks_newer");
        end_watched(&dir, &batch(&dir, "s"), &[clip(0, true), clip(1, true)]);
        let path = crate::manifest_file::path_in(&dir, "s");
        let mut file: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        file["verified"][1]["cut_by"] = "a_later_reason".into();
        std::fs::write(&path, file.to_string()).unwrap();
        let found = unsaved_in(&dir, None, &[]);
        assert_eq!(found[0].blocks.len(), 1);
        assert_eq!(found[0].blocks[0].take_key, "s/chain_01_b0");
    }

    /// With nothing captured, no project, or a test's clip there is no mark to
    /// save.
    #[test]
    fn a_batch_with_nothing_to_mark_is_let_go_at_its_end() {
        let dir = Scratch::new("batch_marks_none");
        end_watched(&dir, &batch(&dir, "none"), &[clip(0, false)]);
        let no_project = CaptureManifest {
            project_path: None,
            ..batch(&dir, "no_project")
        };
        end_watched(&dir, &no_project, &[clip(0, true)]);
        let test = batch(&dir, "test_capture_1");
        assert!(crate::test_capture::is_test_session(&test.session_id));
        end_watched(&dir, &test, &[clip(0, true)]);
        assert!(unsaved_in(&dir, None, &[]).is_empty());
        assert!(!lock_or_recover(&HELD).iter().any(|h| h.dir == *dir));
    }
}
