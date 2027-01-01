//! The kill times of videos that can't hold them, kept in Studio's app data
//! (part of #2067).
//!
//! A MOV or MP4 Studio renders carries its own (`kill_times`). An AVI keeps no
//! custom metadata key, an MKV's would need a reader of its own in the VEGAS
//! script, and an OBS video nobody re-encoded is not Studio's to rewrite. For
//! those, one small text file per video goes in
//! `%APPDATA%\dod-studio\clip_kills`, named by the video's content hash
//! (`clip_id::fingerprint`), so the VEGAS script that places them finds it
//! after the video is renamed, moved or copied, on the PC Studio runs on. The
//! script works the same hash out itself: a change to one is a change to both.
//!
//! Files stay when their video goes: a few hundred bytes each, and Studio
//! can't tell a deleted video from one on an unplugged drive.

use std::io;
use std::path::{Path, PathBuf};

use super::clip_id::{fingerprint, mov_tags};
use super::kill_times::{self, NoKillTimes};
use super::take_meta::RenderAttempt;
use crate::hlcr::config::RenderCodec;
use crate::patch::CaptureMode;

/// The folder in app data.
const LIST_DIR: &str = "clip_kills";

/// Keeps the kill times of the video `attempt` finished from the take in
/// `take_folder`, by the video's `content_hash`, when the file doesn't carry
/// them itself. Does nothing for one that does, or for a take that has none
/// to give. A list that can't be written is logged: the render stands.
pub fn keep_for_render(take_folder: &Path, attempt: &RenderAttempt, content_hash: &str) {
    let kept = keep_for_render_in(&list_dir(), take_folder, attempt, content_hash);
    log_failure(Path::new(&attempt.output_path), kept);
}

/// [`keep_for_render`] into the folder `list`.
fn keep_for_render_in(
    list: &Path,
    take_folder: &Path,
    attempt: &RenderAttempt,
    content_hash: &str,
) -> io::Result<()> {
    if holds_its_own(Path::new(&attempt.output_path)) {
        return Ok(());
    }
    let custom_args =
        (attempt.codec == RenderCodec::Custom.to_str_id()).then_some(&*attempt.custom_codec_args);
    match kill_times::for_render(take_folder, attempt.fps, custom_args) {
        Ok(text) => save(list, content_hash, &text),
        Err(_) => Ok(()),
    }
}

/// Keeps the kill times of the videos a batch in `capture_mode`
/// (`CaptureMode::to_str_id`) just captured into the block folders `blocks`,
/// when OBS recorded them: such a file can go straight onto a timeline from
/// its take folder, with no render to carry them. Does nothing for the other
/// modes, whose takes are always rendered first. The log says how many got
/// them, and why one didn't. A list that can't be written is logged: the
/// capture stands.
pub fn keep_for_batch<'a>(blocks: impl Iterator<Item = &'a Path>, capture_mode: &str) {
    if capture_mode != CaptureMode::Obs.to_str_id() {
        return;
    }
    let list = list_dir();
    // A take already rendered and removed has no video to list.
    let videos: Vec<ObsVideo> = blocks
        .filter_map(|block| Some((block, obs_video(block)?)))
        .map(|(block, video)| {
            let kept = log_failure(&video, keep_for_obs_take_in(&list, block, &video));
            ObsVideo { video, kept }
        })
        .collect();
    for line in batch_lines(&videos) {
        crate::log_markdown(&line);
    }
}

/// One of an OBS batch's videos, and whether its kill times were kept: `None`
/// when they couldn't be written, which the log has already.
struct ObsVideo {
    video: PathBuf,
    kept: Option<Result<(), NoKillTimes>>,
}

/// What the log says of an OBS batch's videos: a line for each that has no
/// kill times, and the count. When none of several takes has any saved, only
/// the count: that is a patched batch, which said why when it started.
fn batch_lines(videos: &[ObsVideo]) -> Vec<String> {
    use crate::messages::render::{kill_times_kept_for_obs, no_kill_times_for_obs};
    if videos.is_empty() {
        return Vec::new();
    }
    let none_saved = videos.len() > 1
        && videos
            .iter()
            .all(|v| v.kept == Some(Err(NoKillTimes::NotSaved)));
    let mut lines: Vec<String> = videos
        .iter()
        .filter(|_| !none_saved)
        .filter_map(|v| Some(no_kill_times_for_obs(v.video.display(), v.kept?.err()?)))
        .collect();
    let kept = videos.iter().filter(|v| v.kept == Some(Ok(()))).count();
    lines.push(kill_times_kept_for_obs(kept, videos.len()));
    lines
}

fn log_failure<T>(video: &Path, kept: io::Result<T>) -> Option<T> {
    kept.map_err(|e| {
        crate::log_markdown(&crate::messages::render::kill_times_not_kept(
            video.display(),
            e,
        ));
    })
    .ok()
}

/// Keeps the kill times of `video`, the OBS video under `block`, in the folder
/// `list`, or says why it gets none. A Skip copy of it is found by the same
/// file (the same bytes, the same hash).
fn keep_for_obs_take_in(
    list: &Path,
    block: &Path,
    video: &Path,
) -> io::Result<Result<(), NoKillTimes>> {
    match kill_times::for_take(block, None) {
        Ok(text) => save(list, &fingerprint::content_hash(video)?, &text).map(Ok),
        Err(why) => Ok(Err(why)),
    }
}

/// The video under `block`, where OBS mode folds each recording into
/// (`obs::session`).
fn obs_video(block: &Path) -> Option<PathBuf> {
    super::take_length::take_folders(block)
        .iter()
        .find_map(|take| super::scanner::stream_video_path(&take.join("all")))
}

/// Whether the file at `video` carries its kill times inside, read from the
/// file: a Skip copy is an MP4 no render wrote to.
fn holds_its_own(video: &Path) -> bool {
    mov_tags::read_mov_tag(video, kill_times::METADATA_KEY).is_some()
}

/// Where the lists are: app data, or a temp folder in a test build, which
/// must not write to the user's own (`redirects_by_build`).
pub fn list_dir() -> PathBuf {
    if crate::redirects_by_build() {
        return std::env::temp_dir().join("dod_studio_test_clip_kills");
    }
    crate::shared::paths::get_appdata_dir().join(LIST_DIR)
}

/// Writes `text` as `<dir>/<content_hash>.txt`, making `dir`. Written beside
/// and renamed over, so the script never reads half a list.
fn save(dir: &Path, content_hash: &str, text: &str) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(format!("{content_hash}.txt"));
    let partial = path.with_extension("partial");
    std::fs::write(&partial, text)?;
    std::fs::rename(&partial, &path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hlcr::take_meta::{self, RenderOutcome, SessionMeta};
    use crate::hlcr::take_plan::{PlannedKill, TakePlan};
    use crate::obs::take_state::{self, ObsTakeState};
    use crate::test_support::Scratch;

    #[test]
    fn a_list_is_saved_under_the_videos_hash_and_replaced_whole() {
        let dir = Scratch::new("kill_list_save");
        let list = dir.path().join("clip_kills");
        save(&list, "abc123", "v1//1.000,hs,Garand/2.000,,").unwrap();
        save(&list, "abc123", "v1//1.000,,").unwrap();
        assert_eq!(
            std::fs::read_to_string(list.join("abc123.txt")).unwrap(),
            "v1//1.000,,"
        );
        assert_eq!(std::fs::read_dir(&list).unwrap().count(), 1);
    }

    /// A block folder holding `take0000/all/video.mp4` and a take file with
    /// one kill 2 s in, a second of lead-in ahead of it.
    fn obs_take(block: &Path) -> PathBuf {
        let stream = block.join("take0000").join("all");
        std::fs::create_dir_all(&stream).unwrap();
        let video = stream.join("video.mp4");
        std::fs::write(&video, b"what OBS wrote").unwrap();
        let mut meta = SessionMeta::new("s", 120);
        meta.plan = Some(TakePlan {
            length_secs: 10.0,
            kill_offsets_secs: vec![2.0],
            sped_up: Vec::new(),
            lead_secs: Some(1.0),
            kills: vec![PlannedKill {
                at_secs: 2.0,
                headshot: true,
                weapon: "K98".to_string(),
            }],
        });
        take_meta::write(block, &meta).unwrap();
        video
    }

    fn finished(output: &Path) -> RenderAttempt {
        RenderAttempt {
            started_unix_ms: 1,
            stream: "all".to_string(),
            codec: "source_copy".to_string(),
            custom_codec_args: String::new(),
            fps: 120,
            outcome: RenderOutcome::Finished,
            output_path: output.display().to_string(),
            output_size_bytes: None,
            stops_short: None,
            may_stop_short: false,
            error: None,
            take: None,
            take_recorded_unix_ms: None,
        }
    }

    /// The one list in `list`, by its name and text.
    fn only_list(list: &Path) -> (String, String) {
        let mut files = std::fs::read_dir(list).unwrap();
        let path = files.next().unwrap().unwrap().path();
        assert!(files.next().is_none(), "one list");
        (
            path.file_name().unwrap().to_string_lossy().into_owned(),
            std::fs::read_to_string(&path).unwrap(),
        )
    }

    #[test]
    fn an_obs_video_is_listed_where_it_was_recorded_and_its_copy_finds_the_same_list() {
        let dir = Scratch::new("kill_list_obs");
        let (block, list) = (dir.path().join("block"), dir.path().join("list"));
        let video = obs_take(&block);
        let expected = (
            format!("{}.txt", fingerprint::content_hash(&video).unwrap()),
            "v1//3.000,hs,K98".to_string(),
        );
        assert_eq!(obs_video(&block).as_ref(), Some(&video));
        assert_eq!(keep_for_obs_take_in(&list, &block, &video).unwrap(), Ok(()));
        assert_eq!(only_list(&list), expected);

        let copy = dir.path().join("copy.mp4");
        std::fs::copy(&video, &copy).unwrap();
        let hash = fingerprint::content_hash(&copy).unwrap();
        keep_for_render_in(&list, &block.join("take0000"), &finished(&copy), &hash).unwrap();
        assert_eq!(only_list(&list), expected);
    }

    #[test]
    fn a_custom_render_that_cuts_the_video_makes_no_list() {
        let dir = Scratch::new("kill_list_custom");
        let (block, list) = (dir.path().join("block"), dir.path().join("list"));
        obs_take(&block);
        let video = dir.path().join("cut.mkv");
        std::fs::write(&video, b"what FFmpeg wrote").unwrap();
        let mut render = finished(&video);
        render.codec = "custom".to_string();
        render.custom_codec_args = "-ss 2 -c:v ffv1".to_string();
        keep_for_render_in(&list, &block, &render, "abc").unwrap();
        assert!(!list.exists());
        render.custom_codec_args = "-c:v ffv1".to_string();
        keep_for_render_in(&list, &block, &render, "abc").unwrap();
        assert_eq!(only_list(&list).0, "abc.txt");
    }

    #[test]
    fn an_obs_batch_says_which_videos_have_none_and_why() {
        let lines = |kept: &[Option<Result<(), NoKillTimes>>]| {
            let videos: Vec<ObsVideo> = kept
                .iter()
                .enumerate()
                .map(|(i, &kept)| ObsVideo {
                    video: PathBuf::from(format!("b{i}.mp4")),
                    kept,
                })
                .collect();
            batch_lines(&videos)
        };
        let (late, short) = (
            Some(Err(NoKillTimes::LeadOff)),
            Some(Err(NoKillTimes::NotSaved)),
        );
        let said = lines(&[Some(Ok(())), late, short, None]);
        assert_eq!(said.len(), 3, "{said:?}");
        assert!(said[0].contains("b1.mp4: OBS may have started"), "{said:?}");
        assert!(said[1].contains("b2.mp4: the take has none"), "{said:?}");
        assert!(said[2].contains("4 videos, 1 with"), "{said:?}");
        assert_eq!(lines(&[short, short]).len(), 1, "a patched batch");
        assert_eq!(lines(&[short]).len(), 2, "one clip, cut short");
        assert!(lines(&[]).is_empty());
    }

    #[test]
    fn a_take_with_no_kill_times_makes_no_list_and_says_why() {
        let dir = Scratch::new("kill_list_nothing");
        let (block, list) = (dir.path().join("block"), dir.path().join("list"));
        let video = obs_take(&block);
        let late = ObsTakeState {
            started_late_ms: Some(300),
            ..ObsTakeState::default()
        };
        take_state::save(&block, late);
        assert_eq!(
            keep_for_obs_take_in(&list, &block, &video).unwrap(),
            Err(NoKillTimes::LeadOff)
        );
        take_state::save(&block, ObsTakeState::default());
        take_state::note_frozen(&block, std::time::Duration::from_secs(25));
        assert_eq!(
            keep_for_obs_take_in(&list, &block, &video).unwrap(),
            Err(NoKillTimes::GameFroze)
        );
        std::fs::remove_file(block.join(take_meta::TAKE_FILE)).unwrap();
        assert_eq!(
            keep_for_obs_take_in(&list, &block, &video).unwrap(),
            Err(NoKillTimes::NotSaved)
        );
        assert!(!list.exists());
        std::fs::remove_file(&video).unwrap();
        assert_eq!(obs_video(&block), None);
    }
}
