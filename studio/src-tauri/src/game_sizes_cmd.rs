//! The picture sizes the game can be asked for, for the warning beside Width
//! and Height (`game_size_check.js`).

use native::log_markdown;

/// The primary screen's sizes and the game's own 640x480, or none when they
/// can't be read. On the blocking pool: a display driver answers for each one.
#[tauri::command]
pub async fn game_sizes() -> Result<Vec<(u32, u32)>, String> {
    let sizes = crate::messages::spawn_blocking_result(tokio::task::spawn_blocking(
        native::sys::display_modes::game_sizes,
    ))
    .await?;
    log_markdown(&crate::messages::capture::game_sizes_read(sizes.len()));
    Ok(sizes)
}
