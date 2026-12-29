//! The Setup page's word on a newer HLAE (#1492): the daily look on GitHub,
//! and what the last one says about the installed HLAE
//! (`native::hlae_release`).

use native::hlae_release as release;

/// Asks GitHub for the newest HLAE unless the last look was less than a day
/// ago, and logs what came back. True when a look found a version. A failed
/// one is false too, not an error: the activity log's line is all the user
/// is told. The frontend calls it only while the setting is on.
#[tauri::command]
pub async fn look_for_newer_hlae() -> Result<bool, String> {
    crate::messages::spawn_blocking_result(tokio::task::spawn_blocking(|| {
        let dir = native::shared::paths::get_appdata_dir();
        let now = std::time::SystemTime::now();
        match release::look_if_due(release::LATEST_RELEASE_URL, &dir, now) {
            Ok(Some(version)) => {
                native::log_markdown(&native::messages::hlae_release::newest(
                    &version,
                    release::TESTED_VERSION,
                ));
                true
            }
            Ok(None) => false,
            Err(e) => {
                native::log_markdown(&native::messages::hlae_release::check_failed(&e));
                false
            }
        }
    }))
    .await
}

/// The newer HLAE the last look found for the one at `hlae_path`, or `None`.
/// Never uses the network.
#[tauri::command]
pub async fn newer_hlae(hlae_path: String) -> Result<Option<release::NewerHlae>, String> {
    crate::messages::spawn_blocking_result(tokio::task::spawn_blocking(move || {
        release::newer_than_installed(
            &native::shared::paths::get_appdata_dir(),
            std::path::Path::new(&hlae_path),
        )
    }))
    .await
}
