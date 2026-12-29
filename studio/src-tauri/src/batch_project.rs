// batch_project.rs
// The project file a running batch's highlights are saved in.
//
// The batch's manifest names the project file it was started from, and a batch
// that ends without Studio is marked in that file at the next start
// (`batch_catch_up`). The project can get another file after that: a new
// project's first save, often the one the close itself asks for, or a copy
// saved. No other project can be opened while the batch runs
// (`batch_guard.js`), so whatever is saved then holds the batch's highlights.

use crate::capture_manager::CaptureManager;
use lock_recover::lock_or_recover;
use native::log_markdown;
use std::path::Path;

/// Told by `project_session.js` when a save makes `path` the project's file.
/// Does nothing while no batch runs.
#[tauri::command(async)]
pub fn set_batch_project(state: tauri::State<'_, CaptureManager>, path: String) {
    if state.is_running() {
        project_saved_in(&crate::manifest_file::manifests_dir(), &state, path);
    }
}

/// Records `path` for the running batch: in its manifest, or for the manifest
/// it is about to write.
fn project_saved_in(manifests: &Path, manager: &CaptureManager, path: String) {
    let session = lock_or_recover(&manager.last_config)
        .as_ref()
        .map(|config| config.session_id.clone());
    let mut slot = lock_or_recover(&manager.last_manifest);
    // Until this batch has its manifest, the slot holds the last batch's.
    let Some(manifest) = slot
        .as_mut()
        .filter(|m| session.as_ref() == Some(&m.session_id))
    else {
        *lock_or_recover(&manager.saved_project) = Some(path);
        return;
    };
    manifest.project_path = Some(path.clone());
    if crate::manifest_file::rewrite_planned_in(manifests, manifest) {
        log_markdown(&crate::messages::batch::batch_project_saved(
            &manifest.session_id,
            Path::new(&path).display(),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture_manager::CaptureManifest;
    use crate::test_support::Scratch;
    use native::patch::PatcherConfig;

    fn manifest(session_id: &str) -> CaptureManifest {
        CaptureManifest {
            session_id: session_id.to_string(),
            blocks: Vec::new(),
            capture_fps: 0,
            capture_mode: String::new(),
            agr_fps: 0,
            streak_uids: vec!["u0".to_string()],
            streak_sources: vec!["a.dem".to_string()],
            one_alone: false,
            project_path: None,
            settings: None,
        }
    }

    /// A manager whose batch is `running`, the slot holding `slot`'s manifest.
    fn manager(running: &str, slot: &str) -> CaptureManager {
        let manager = CaptureManager::new();
        *lock_or_recover(&manager.last_config) = Some(PatcherConfig {
            session_id: running.to_string(),
            ..Default::default()
        });
        *lock_or_recover(&manager.last_manifest) = Some(manifest(slot));
        manager
    }

    fn planned_project(dir: &Path) -> Option<String> {
        let planned = crate::manifest_file::read_planned_in(dir);
        planned.into_iter().next().and_then(|m| m.project_path)
    }

    #[test]
    fn a_project_first_saved_during_its_batch_is_named_in_the_manifest() {
        let dir = Scratch::new("batch_project_saved");
        let manager = manager("session_a", "session_a");
        crate::manifest_file::write_in(&dir, &manifest("session_a"), "planned", None).unwrap();
        project_saved_in(&dir, &manager, "D:/p/new.dodstudio".to_string());
        assert_eq!(planned_project(&dir).as_deref(), Some("D:/p/new.dodstudio"));
        // A later rewrite of the planned file goes by the slot.
        let slot = lock_or_recover(&manager.last_manifest);
        assert_eq!(
            slot.as_ref().unwrap().project_path.as_deref(),
            Some("D:/p/new.dodstudio")
        );
    }

    #[test]
    fn a_save_before_the_batch_has_its_manifest_waits_for_it() {
        let dir = Scratch::new("batch_project_early");
        let manager = manager("session_b", "session_a");
        crate::manifest_file::write_in(&dir, &manifest("session_a"), "planned", None).unwrap();
        project_saved_in(&dir, &manager, "D:/p/new.dodstudio".to_string());
        assert_eq!(planned_project(&dir), None, "the last batch's stays");
        assert_eq!(
            lock_or_recover(&manager.saved_project).as_deref(),
            Some("D:/p/new.dodstudio")
        );
    }

    #[test]
    fn a_batch_that_has_ended_keeps_its_outcome() {
        let dir = Scratch::new("batch_project_ended");
        let manager = manager("session_a", "session_a");
        crate::manifest_file::write_in(&dir, &manifest("session_a"), "complete", None).unwrap();
        project_saved_in(&dir, &manager, "D:/p/new.dodstudio".to_string());
        assert!(crate::manifest_file::read_planned_in(&dir).is_empty());
    }
}
