//! What a take folder holds besides its capture (part of #2273): a render made
//! into the take itself, or a file the user keeps there. Automatic take
//! cleanup deletes the folder whole, and no render covers such a file, so the
//! take stays; Delete Take says that the file goes too.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use super::scanner::{
    bmp_frame_number, chosen_wav, collect_image_folders, collect_wav_files, stream_video_path,
};
use super::take_frames::PREVIEW_DIR;
use super::take_meta;

/// Files Windows makes by itself in a folder somebody looked at.
const MADE_BY_WINDOWS: [&str; 3] = ["Thumbs.db", "ehthumbs.db", "desktop.ini"];

fn is_made_by_windows(name: &OsStr) -> bool {
    MADE_BY_WINDOWS
        .iter()
        .any(|made| name.eq_ignore_ascii_case(made))
}

/// The first file in `take_folder` that neither the capture, Studio nor
/// Windows put there, or what can't be read there; `None` when there is none.
/// The capture's are each stream's numbered frames or its video, and the sound
/// it renders with. A link counts as a file and isn't followed.
pub fn other_file_in(take_folder: &Path) -> Option<PathBuf> {
    let Ok(entries) = std::fs::read_dir(take_folder) else {
        return Some(take_folder.to_path_buf());
    };
    let streams = collect_image_folders(take_folder);
    let sound = chosen_wav(&collect_wav_files(take_folder));
    let mut folders = Vec::new();
    for entry in entries {
        let Ok(entry) = entry else {
            return Some(take_folder.to_path_buf());
        };
        let name = entry.file_name();
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            if !name.eq_ignore_ascii_case(PREVIEW_DIR) {
                folders.push(entry.path());
            }
        } else if !is_made_by_windows(&name)
            && !take_meta::is_metadata(&name)
            && !sound
                .as_deref()
                .is_some_and(|sound| name.eq_ignore_ascii_case(sound))
        {
            return Some(entry.path());
        }
    }
    // Last, as a stream can hold thousands of frames.
    folders
        .iter()
        .find_map(|folder| other_file_in_folder(folder, streams.contains(folder)))
}

/// [`other_file_in`] for one folder inside a take, at any depth.
fn other_file_in_folder(folder: &Path, is_stream: bool) -> Option<PathBuf> {
    let video = stream_video_path(folder).filter(|_| is_stream);
    let is_captured = |path: &Path| {
        is_stream
            && path.parent() == Some(folder)
            && (bmp_frame_number(path).is_some() || video.as_deref() == Some(path))
    };
    walkdir::WalkDir::new(folder)
        .into_iter()
        .find_map(|entry| match entry {
            Ok(entry) => {
                let is_other = !entry.file_type().is_dir()
                    && !is_made_by_windows(entry.file_name())
                    && !is_captured(entry.path());
                is_other.then(|| entry.into_path())
            }
            Err(_) => Some(folder.to_path_buf()),
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    fn put(take: &Path, file: &str) -> PathBuf {
        let file = take.join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, b"x").unwrap();
        file
    }

    #[test]
    fn a_takes_own_files_are_none_of_the_users() {
        let take = Scratch::new("take_contents_own");
        for file in [
            "all/00000.bmp",
            "all/100000.BMP",
            "hudcolor/video.avi",
            "all/Thumbs.db",
            "SOUND.wav",
            "dodstudio_take.json",
            "dodstudio_obs_take.json",
            "dodstudio_preview/all/checks.json",
        ] {
            put(take.path(), file);
        }
        std::fs::create_dir_all(take.join("hudalpha")).unwrap();
        assert_eq!(other_file_in(take.path()), None);
    }

    /// A take put together by hand may name its sound otherwise; only one
    /// sound is rendered.
    #[test]
    fn only_the_sound_a_take_renders_with_is_its_own() {
        let take = Scratch::new("take_contents_sound");
        put(take.path(), "all/video.mp4");
        put(take.path(), "clip.wav");
        assert_eq!(other_file_in(take.path()), None);
        put(take.path(), "sound.wav");
        assert_eq!(other_file_in(take.path()), Some(take.join("clip.wav")));
    }

    #[test]
    fn what_a_user_put_there_is_named() {
        for file in [
            "edit.veg",
            "all/clip.mp4",
            "all/00000 - Copy.bmp",
            "all/old/00000.bmp",
            "video.mp4",
            "mine/a/b.txt",
        ] {
            let take = Scratch::new("take_contents_users");
            put(take.path(), "all/00000.bmp");
            put(take.path(), "sound.wav");
            let users = put(take.path(), file);
            assert_eq!(other_file_in(take.path()), Some(users), "{file}");
        }
    }
}
