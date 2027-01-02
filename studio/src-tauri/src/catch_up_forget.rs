// catch_up_forget.rs
// Giving up the clips of a batch that wait for a drive (`catch_up_drives`).
//
// They wait for as long as the drive is away, and each start says so. For a
// drive that never comes back the user can end that: the batch's manifest gets
// the outcome "forgotten", which no start reads back. No other file changes:
// the manifest keeps the clips, and their takes stay where they are.
//
// What the user gives up is what the check would have done once the drive is
// back (`batch_catch_up`): mark the highlights Captured or Rendered and untick
// them, note each take in the project and its capture settings beside it, put
// an AGR take's sound beside its `.agr`, tell a clip cut off as the game
// closed from a whole one, and offer to capture the missing ones. So the page
// looks for the drive once more before it asks (`catch_up_forget.js`).

use crate::messages::catch_up as msg;
use native::log_markdown;
use std::path::Path;

/// The outcome of a batch whose waiting clips the user gave up.
pub(crate) const OUTCOME_FORGOTTEN: &str = "forgotten";

/// Gives up the clips of the batch `session_id` that wait for a drive.
/// Returns how many did: 0 when another window, or a start that found the
/// drive, has settled them since the message about them.
#[tauri::command(async)]
pub fn forget_waiting_clips(session_id: String) -> Result<usize, String> {
    let forgotten = forget_in(&crate::manifest_file::manifests_dir(), &session_id);
    log_markdown(&match &forgotten {
        Ok(clips) => msg::clips_forgotten(&session_id, *clips),
        Err(e) => msg::clips_not_forgotten(&session_id, e),
    });
    forgotten
}

fn forget_in(dir: &Path, session_id: &str) -> Result<usize, String> {
    // A window that is checking them writes what it finds once it is done.
    let Some(owner) = crate::batch_marks::claim(dir, session_id) else {
        return Err(msg::ANOTHER_STUDIO_CHECKS_THEM.to_string());
    };
    let forgotten = crate::manifest_file::end_planned_in(dir, session_id, OUTCOME_FORGOTTEN);
    crate::batch_marks::hold_while_unsaved(dir, session_id.to_string(), owner);
    forgotten.map_err(|e| {
        let path = crate::manifest_file::path_in(dir, session_id);
        msg::batch_file_not_updated(path.display(), e)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture_manager::CaptureManifest;
    use crate::manifest_file::{Waiting, path_in, read_planned_in, write_in, write_waiting_in};
    use crate::test_support::Scratch;
    use native::patch::CaptureBlock;
    use serde_json::Value;

    /// The batch `session_id` with `clips` clips on a drive that isn't there.
    fn waiting(dir: &Path, session_id: &str, clips: usize) {
        let block = |index: usize| CaptureBlock {
            demo_name: "dodstudio_chain_01".to_string(),
            block_index: index,
            drive_index: 0,
            take_folder: format!("E:/caps/{session_id}/b{index}").into(),
            take_key: format!("{session_id}/chain_01_b{index}"),
            source_streak_indices: vec![index],
            start_tick: 0,
            end_tick: 100,
            record_start_tick: 0,
            record_stop_tick: 100,
            ramped_gaps: 0,
            plan: None,
            planned_bytes: None,
            route_link: None,
        };
        let manifest = CaptureManifest {
            session_id: session_id.to_string(),
            blocks: (0..clips).map(block).collect(),
            capture_fps: 300,
            capture_mode: String::new(),
            agr_fps: 0,
            streak_uids: vec!["u0".to_string(), "u1".to_string()],
            streak_sources: vec!["a.dem".to_string(), "a.dem".to_string()],
            one_alone: false,
            project_path: None,
            settings: None,
        };
        let kept = Waiting {
            others_checked: true,
            recording_at_close: None,
        };
        write_waiting_in(dir, &manifest, &kept, &[]);
    }

    fn file_of(dir: &Path, session_id: &str) -> Value {
        serde_json::from_slice(&std::fs::read(path_in(dir, session_id)).unwrap()).unwrap()
    }

    #[test]
    fn a_forgotten_batch_is_not_read_back_and_the_others_still_wait() {
        let dir = Scratch::new("catch_up_forget");
        waiting(&dir, "session_a", 2);
        waiting(&dir, "session_b", 1);

        assert_eq!(forget_in(&dir, "session_a"), Ok(2));
        let still: Vec<String> = read_planned_in(&dir)
            .into_iter()
            .map(|m| m.session_id)
            .collect();
        assert_eq!(still, ["session_b"]);
    }

    /// The manifest is the only record of which take is which highlight.
    #[test]
    fn the_manifest_keeps_all_but_its_outcome() {
        let dir = Scratch::new("catch_up_forget_kept");
        waiting(&dir, "session_a", 2);
        let mut before = file_of(&dir, "session_a");
        forget_in(&dir, "session_a").unwrap();
        let mut after = file_of(&dir, "session_a");
        assert_eq!(after["outcome"], "forgotten");
        for file in [&mut before, &mut after] {
            file["outcome"] = Value::Null;
            file["written_at_unix"] = Value::Null;
        }
        assert_eq!(before, after);
    }

    /// Another window found the drive, or forgot them first.
    #[test]
    fn a_batch_settled_since_the_message_keeps_its_outcome() {
        let dir = Scratch::new("catch_up_forget_settled");
        waiting(&dir, "session_a", 2);
        let manifest = read_planned_in(&dir).pop().unwrap();
        write_in(&dir, &manifest, "unwatched", Some(&[])).unwrap();
        assert_eq!(forget_in(&dir, "session_a"), Ok(0));
        assert_eq!(file_of(&dir, "session_a")["outcome"], "unwatched");
        assert_eq!(forget_in(&dir, "session_gone"), Ok(0));
    }

    #[test]
    fn clips_another_window_is_checking_still_wait() {
        let dir = Scratch::new("catch_up_forget_other_window");
        waiting(&dir, "session_a", 2);
        let other = crate::batch_owner::claim(&dir, "session_a").unwrap();
        assert!(forget_in(&dir, "session_a").is_err());
        assert_eq!(read_planned_in(&dir).len(), 1);
        drop(other);
        assert_eq!(forget_in(&dir, "session_a"), Ok(2));
    }

    #[test]
    fn clips_still_wait_when_the_file_cannot_be_written() {
        let dir = Scratch::new("catch_up_forget_not_written");
        waiting(&dir, "session_a", 2);
        let file = path_in(&dir, "session_a");
        let writable = std::fs::metadata(&file).unwrap().permissions();
        let mut read_only = writable.clone();
        read_only.set_readonly(true);
        std::fs::set_permissions(&file, read_only).unwrap();
        assert!(forget_in(&dir, "session_a").is_err());
        assert_eq!(read_planned_in(&dir).len(), 1);
        // So the test's folder can be removed.
        std::fs::set_permissions(&file, writable).unwrap();
    }
}
