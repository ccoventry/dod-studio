//! Play on the new look's Clips page: opens a finished video in the program
//! Windows has for it.

use crate::messages::render as say;
use native::hlcr::clip_id::relink::VIDEO_EXTENSIONS;
use native::log_markdown;
use std::path::Path;

/// The path comes from the project file, which anyone may have sent the user,
/// so nothing but a video is ever handed to Windows to open.
fn is_video(path: &Path) -> bool {
    path.extension().is_some_and(|ext| {
        VIDEO_EXTENSIONS
            .iter()
            .any(|video| ext.eq_ignore_ascii_case(video))
    })
}

#[tauri::command(async)]
pub fn play_video(path: String) -> Result<(), String> {
    let played = play(Path::new(&path));
    log_markdown(&match &played {
        Ok(()) => say::video_played(&path),
        Err(err) => say::video_not_played(&path, err),
    });
    played
}

fn play(path: &Path) -> Result<(), String> {
    if !is_video(path) {
        return Err(say::not_a_video(path.display()));
    }
    if !path.is_file() {
        return Err(crate::messages::path_no_longer_exists(
            &path.display().to_string(),
        ));
    }
    tauri_plugin_opener::open_path(path, None::<&str>).map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    #[test]
    fn only_a_video_is_opened() {
        for video in [
            "C:/clips/a.mov",
            "C:/clips/a.MP4",
            "a.avi",
            "a.b.mkv",
            "a.m4v",
        ] {
            assert!(is_video(Path::new(video)), "{video}");
        }
        for other in ["C:/clips/a.exe", "a.mov.bat", "a.lnk", "mov", ""] {
            assert!(!is_video(Path::new(other)), "{other}");
        }
        // Refused before anything is asked of the disk.
        assert_eq!(play(Path::new("a.exe")), Err(say::not_a_video("a.exe")));
    }

    #[test]
    fn a_folder_or_a_missing_video_is_not_opened() {
        let dir = Scratch::new("play_video");
        let folder = dir.path().join("clip.mov");
        std::fs::create_dir(&folder).unwrap();
        assert!(play(&folder).is_err());
        assert!(play(&dir.path().join("gone.mov")).is_err());
    }
}
