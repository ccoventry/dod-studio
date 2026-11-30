//! Configuration › Paths' install list (#931): `native::sys::installs`, for
//! the Half-Life Executable dropdown and Setup's one-install fill.

/// Every Half-Life install on this PC with its engine build. `game_path` is
/// the hl.exe set now, so the library it is in is searched even when
/// Steam's own list misses it. Reads each `hw.dll`, so off the main thread.
#[tauri::command]
pub async fn find_installs(
    game_path: String,
) -> Result<Vec<native::sys::installs::FoundInstall>, String> {
    let hint = (!game_path.trim().is_empty()).then(|| std::path::PathBuf::from(game_path.trim()));
    crate::messages::spawn_blocking_result(tokio::task::spawn_blocking(move || {
        native::sys::installs::find(hint.as_deref())
    }))
    .await
}

/// Whether the engine of the install holding `game_path` (hl.exe) is a
/// build the hook DLL was checked against, for the warning under the Half-Life
/// Executable and the one at launch (`native::sys::engine_build`). Reads the
/// install's DLLs (read only), so off the main thread; logs the result.
#[tauri::command]
pub async fn check_engine_build(
    game_path: String,
) -> Result<native::sys::engine_build::EngineCheck, String> {
    crate::messages::spawn_blocking_result(tokio::task::spawn_blocking(move || {
        let started = std::time::Instant::now();
        let exe = std::path::PathBuf::from(game_path.trim());
        let found = native::sys::engine_build::check(&exe);
        native::log_markdown(&native::messages::engine_build::checked(
            exe.display(),
            &found,
            started.elapsed().as_millis(),
        ));
        found
    }))
    .await
}
