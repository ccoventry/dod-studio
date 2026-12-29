//! Finding a project's rendered videos again (#1264).
//!
//! The project keeps the path each video was rendered to. A video the user
//! moved or renamed into another export folder is found again by its file
//! name in the render export folders (Settings' `render_export_dirs`); one
//! still not found is reported missing.
//!
//! A new render can take an old one's file name once the old video was moved
//! or deleted, so a file with a render's name is only that render's by
//! [`is_own_video`].
//!
//! Cheap by construction: a video in the cloud is never read, and only when
//! something is missing are the export folders walked, once for every missing
//! name together, a few levels deep and with an entry budget, so a folder
//! pointed at a drive root cannot hang the lookup.

use crate::hlcr::clip_id::{ClipTag, is_own_video, relink::tag_on, stream_tag::read_stream_tag};
use crate::hlcr::config::RenderCodec;
use crate::hlcr::take_meta::RenderAttempt;
use crate::sys::cloud_file::CloudCheck;
use crate::sys::folder_walk::{Kind, Step, Walker};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// How deep under an export folder a moved video is looked for: the folder
/// itself and two levels of subfolders (a per-project or per-day folder the
/// user sorted clips into).
pub const SEARCH_DEPTH: usize = 3;

/// Entries read across all export folders before the search gives up.
pub const SEARCH_ENTRY_BUDGET: usize = 50_000;

/// Whether the video `render` made is where it was rendered ([`is_own_video`]).
/// Asked for every take of a scan, so it reads as little as can tell: a
/// `stat` and the stream tag (one small open). The tag inside the file takes
/// a walk through it, so only a video whose size can't tell is read for that:
/// one with another size than recorded, with none recorded, or in DNxHR, whose
/// frames all have one size (so do the uncompressed ones, but an AVI holds no
/// tag). A file in the cloud goes by its size alone, as reading it could
/// download it. `cloud` is the caller's one check for all its files.
pub fn video_in_place(render: &RenderAttempt, cloud: &mut CloudCheck) -> bool {
    let path = Path::new(&render.output_path);
    let Some(len) = file_len(path) else {
        return false;
    };
    let same_size = render.output_size_bytes.is_none_or(|size| size == len);
    if cloud.is_online_only(path) {
        return same_size;
    }
    let size_tells = same_size
        && render.output_size_bytes.is_some()
        && render.codec != RenderCodec::DnxHr.to_str_id();
    let tag = if size_tells {
        read_stream_tag(path).and_then(|text| ClipTag::parse(&text))
    } else {
        tag_on(path).map(|(tag, _)| tag)
    };
    let is_own = |tag: &ClipTag| is_tag_of(tag, render.started_unix_ms, &render.stream);
    is_own_video(tag.as_ref(), is_own, same_size)
}

/// [`video_in_place`] for a caller about to delete the take: the file must have
/// its recorded size too, as one cut short since still carries its own tag.
pub fn own_video_in_place(render: &RenderAttempt, cloud: &mut CloudCheck) -> bool {
    let len = file_len(Path::new(&render.output_path));
    render
        .output_size_bytes
        .is_none_or(|size| len == Some(size))
        && video_in_place(render, cloud)
}

/// The length of the file at `path`; `None` when there is no file.
fn file_len(path: &Path) -> Option<u64> {
    let meta = std::fs::metadata(path).ok()?;
    meta.is_file().then_some(meta.len())
}

/// Whether `tag` is the one of the render that started at `started_unix_ms` of
/// `stream`, the history's own key for an attempt.
fn is_tag_of(tag: &ClipTag, started_unix_ms: u64, stream: &str) -> bool {
    tag.started_unix_ms() == started_unix_ms && tag.stream() == stream
}

/// A rendered video to look for, as the project or its take's history has it.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct RecordedVideo {
    /// Where it was rendered.
    pub path: String,
    /// When its render started and which stream it was; `None` when the caller
    /// doesn't know, and its tag then says nothing.
    #[serde(default)]
    pub started_unix_ms: Option<u64>,
    #[serde(default)]
    pub stream: String,
    /// The size a file with no tag must have; `None` takes any.
    #[serde(default)]
    pub size_bytes: Option<u64>,
    /// A newer render had the same path, so a file with no tag is that one's.
    #[serde(default)]
    pub name_taken: bool,
}

impl RecordedVideo {
    /// Whether the file at `path` is this video ([`is_own_video`]).
    fn is_at(&self, path: &Path, cloud: &mut CloudCheck) -> bool {
        let Some(len) = file_len(path) else {
            return false;
        };
        let untagged_is_own = !self.name_taken && self.size_bytes.is_none_or(|size| size == len);
        let Some(started) = self.started_unix_ms else {
            return untagged_is_own;
        };
        let tag = if cloud.is_online_only(path) {
            None
        } else {
            tag_on(path).map(|(tag, _)| tag)
        };
        let is_own = |tag: &ClipTag| is_tag_of(tag, started, &self.stream);
        is_own_video(tag.as_ref(), is_own, untagged_is_own)
    }
}

/// Where each of `videos` is now, in order: its own path while its video is
/// there, else the file of the same name (in any case) found under
/// `export_dirs`, else `None`. A file that is another render's is passed over
/// in both.
///
/// A name is only trusted when it is unambiguous: two missing videos with the
/// same file name (rendered into different folders) would both land on one
/// file, and a file that is another video's own path in this list is that
/// video's, so both stay missing rather than point at the wrong clip. When
/// one name exists in several export folders, the nearest wins (the walk is
/// breadth first, export folders in their listed order).
pub fn locate_videos(videos: &[RecordedVideo], export_dirs: &[String]) -> Vec<Option<PathBuf>> {
    let mut cloud = CloudCheck::new();
    let mut located: Vec<Option<PathBuf>> = videos
        .iter()
        .map(|v| Some(PathBuf::from(&v.path)).filter(|path| v.is_at(path, &mut cloud)))
        .collect();
    let mut missing_by_name: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, video) in videos.iter().enumerate() {
        if located[i].is_none()
            && let Some(name) = name_key(Path::new(&video.path))
        {
            missing_by_name.entry(name).or_default().push(i);
        }
    }
    // A name two different missing paths share cannot say which is which. One
    // that only its tag can find is no part of that.
    missing_by_name.retain(|_, of| {
        let by_name = of.iter().map(|&i| &videos[i]).filter(|v| !v.name_taken);
        let paths: HashSet<String> = by_name.map(|v| v.path.to_lowercase()).collect();
        paths.len() <= 1
    });
    find_by_name(
        videos,
        missing_by_name,
        export_dirs,
        &mut located,
        &mut cloud,
    );
    located
}

/// A file name as the search compares it: Windows names are case-blind.
fn name_key(path: &Path) -> Option<String> {
    path.file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .filter(|n| !n.is_empty())
}

/// Fills `located` with the first file under `export_dirs` that is each of
/// `missing` (`videos` indices by file name); the walk stops as soon as every
/// one is found.
fn find_by_name(
    videos: &[RecordedVideo],
    mut missing: HashMap<String, Vec<usize>>,
    export_dirs: &[String],
    located: &mut [Option<PathBuf>],
    cloud: &mut CloudCheck,
) {
    let roots: Vec<&Path> = export_dirs
        .iter()
        .map(|d| d.trim())
        .filter(|d| !d.is_empty())
        .map(Path::new)
        .collect();
    if roots.is_empty() || missing.is_empty() {
        return;
    }
    let in_place: HashSet<String> = located
        .iter()
        .flatten()
        .map(|p| p.to_string_lossy().to_lowercase())
        .collect();
    Walker::new()
        .breadth_first()
        .skip_system_folders()
        .max_depth(SEARCH_DEPTH)
        .max_entries(SEARCH_ENTRY_BUDGET)
        .walk_roots(&roots, &mut |entry| {
            if entry.kind == Kind::File
                && let Some(name) = name_key(&entry.path)
                && let Some(wanted) = missing.get_mut(&name)
                && !in_place.contains(&entry.path.to_string_lossy().to_lowercase())
            {
                wanted.retain(|&i| {
                    let found = videos[i].is_at(&entry.path, cloud);
                    if found {
                        located[i] = Some(entry.path.clone());
                    }
                    !found
                });
                if wanted.is_empty() {
                    missing.remove(&name);
                }
                if missing.is_empty() {
                    return Step::Stop;
                }
            }
            Step::Enter
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hlcr::clip_id::mov_tags::tests::mov_with_tags;
    use crate::hlcr::clip_id::stream_tag::write_stream_tag;
    use crate::test_support::Scratch;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dod_render_locate_{name}"));
        let _ = std::fs::remove_dir_all(&dir); // a leftover from an aborted run
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn s(p: &Path) -> String {
        p.to_string_lossy().into_owned()
    }

    #[test]
    fn a_video_still_where_it_was_rendered_is_its_own_path() {
        let dir = temp_dir("in_place");
        let video = dir.join("clip.mov");
        std::fs::write(&video, b"x").unwrap();
        let located = locate(&[s(&video)], &[]);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(located, vec![Some(video)]);
    }

    /// Finds `paths` by name alone, as videos with no render known.
    fn locate(paths: &[String], export_dirs: &[String]) -> Vec<Option<PathBuf>> {
        let videos: Vec<RecordedVideo> = paths
            .iter()
            .map(|path| RecordedVideo {
                path: path.clone(),
                ..RecordedVideo::default()
            })
            .collect();
        locate_videos(&videos, export_dirs)
    }

    /// The video at `path` of the render of stream `all` that started at `started`.
    fn video_of(path: &Path, started: u64) -> RecordedVideo {
        RecordedVideo {
            path: s(path),
            started_unix_ms: Some(started),
            stream: "all".into(),
            ..RecordedVideo::default()
        }
    }

    fn tag(video: &Path, started: u64) {
        let tag = ClipTag::new("s/t", started, "all").to_string();
        write_stream_tag(video, &tag).unwrap();
    }

    fn render_to(video: &Path, size: Option<u64>) -> RenderAttempt {
        serde_json::from_value(serde_json::json!({
            "started_unix_ms": 1, "stream": "all", "codec": "prores", "fps": 300,
            "outcome": "finished", "output_path": s(video), "output_size_bytes": size,
        }))
        .unwrap()
    }

    fn in_place(render: &RenderAttempt) -> bool {
        video_in_place(render, &mut CloudCheck::new())
    }

    fn own_in_place(render: &RenderAttempt) -> bool {
        own_video_in_place(render, &mut CloudCheck::new())
    }

    #[test]
    fn a_video_with_no_tag_is_in_place_only_at_the_size_it_was_recorded_with() {
        let dir = Scratch::new("render_locate_own_size");
        let video = dir.path().join("clip.mov");
        std::fs::write(&video, b"video").unwrap();
        let at = |path: &Path, size| in_place(&render_to(path, size));
        assert!(at(&video, Some(5)));
        assert!(at(&video, None), "no size recorded");
        assert!(!at(&video, Some(6)), "another video");
        assert!(!at(dir.path(), None), "a folder");
        assert!(!at(&dir.path().join("gone.mov"), None));
        assert!(!at(Path::new(""), None));
    }

    #[test]
    fn a_video_edited_in_place_that_keeps_its_tag_is_still_in_place() {
        let dir = Scratch::new("render_locate_edited");
        let video = dir.path().join("clip.mov");
        std::fs::write(&video, b"video with a title").unwrap();
        tag(&video, 1);
        let render = render_to(&video, Some(5));
        assert!(in_place(&render));
        assert!(!own_in_place(&render), "it may be cut short");
        std::fs::write(&video, b"video").unwrap();
        assert!(own_in_place(&render));
    }

    #[test]
    fn a_video_of_the_same_size_with_another_renders_tag_is_not_in_place() {
        let dir = Scratch::new("render_locate_same_size");
        let video = dir.path().join("clip.avi");
        std::fs::write(&video, b"video").unwrap();
        tag(&video, 2);
        assert!(!in_place(&render_to(&video, Some(5))));
        assert!(!own_in_place(&render_to(&video, Some(5))));
        // The HUD pass of the same moment is another render too.
        write_stream_tag(&video, "v1/s/t/1/hud:hud").unwrap();
        assert!(!in_place(&render_to(&video, Some(5))));
    }

    #[test]
    fn another_renders_tag_inside_a_dnxhr_video_of_the_same_size_tells_them_apart() {
        let dir = Scratch::new("render_locate_dnxhr");
        let video = dir.path().join("clip.mov");
        std::fs::write(
            &video,
            mov_with_tags(&[("dodstudio_clip", "v1/s/t/2/all")], false),
        )
        .unwrap();
        let mut render = render_to(&video, Some(std::fs::metadata(&video).unwrap().len()));
        assert!(
            in_place(&render),
            "ProRes: the size tells, the file isn't read"
        );
        render.codec = "dnxhr".into();
        assert!(!in_place(&render));
        render.output_size_bytes = None;
        render.codec = "prores".into();
        assert!(!in_place(&render), "no size recorded");
    }

    /// A video in the cloud, here on a drive that marks its files offline.
    #[cfg(windows)]
    #[test]
    fn a_video_in_the_cloud_goes_by_its_size_unread() {
        let dir = Scratch::new("render_locate_cloud");
        let video = dir.path().join("clip.avi");
        std::fs::write(&video, b"video").unwrap();
        tag(&video, 2);
        let status = std::process::Command::new("attrib")
            .arg("+O")
            .arg(&video)
            .status()
            .unwrap();
        assert!(status.success());
        assert!(in_place(&render_to(&video, Some(5))));
        assert!(!in_place(&render_to(&video, Some(6))));
        let located = locate_videos(&[video_of(&video, 1)], &[]);
        assert_eq!(located, vec![Some(video)]);
    }

    #[test]
    fn a_file_tagged_as_another_render_is_not_the_video_looked_for() {
        let dir = Scratch::new("render_locate_tagged");
        let exports = dir.path().join("exports");
        let sorted = exports.join("sorted");
        std::fs::create_dir_all(&sorted).unwrap();
        let path = exports.join("clip.mov");
        std::fs::write(&path, b"new video").unwrap();
        tag(&path, 2);
        let old = video_of(&path, 1);
        let find =
            |video: &RecordedVideo| locate_videos(std::slice::from_ref(video), &[s(&exports)]);
        assert_eq!(find(&old), vec![None]);
        assert_eq!(find(&video_of(&path, 2)), vec![Some(path.clone())]);
        // A file of the name in another folder isn't it by its name either.
        let elsewhere = video_of(&dir.path().join("gone").join("clip.mov"), 1);
        assert_eq!(find(&elsewhere), vec![None]);
        // Its own, moved into a subfolder, is found past the one with its name.
        let moved = sorted.join("clip.mov");
        std::fs::write(&moved, b"old").unwrap();
        tag(&moved, 1);
        assert_eq!(find(&old), vec![Some(moved.clone())]);
        assert_eq!(find(&elsewhere), vec![Some(moved)]);
    }

    #[test]
    fn a_file_with_no_tag_goes_by_the_size_asked_for_and_to_the_newest_render() {
        let dir = Scratch::new("render_locate_untagged");
        let path = dir.path().join("clip.mov");
        std::fs::write(&path, b"video").unwrap();
        let of_size = |size_bytes| RecordedVideo {
            size_bytes,
            ..video_of(&path, 1)
        };
        let older = RecordedVideo {
            name_taken: true,
            ..video_of(&path, 1)
        };
        let there = Some(path.clone());
        assert_eq!(
            locate_videos(
                &[
                    of_size(Some(5)),
                    of_size(Some(6)),
                    of_size(None),
                    older.clone()
                ],
                &[]
            ),
            vec![there.clone(), None, there.clone(), None]
        );
        // Another missing video of the name is still found by it.
        let exports = dir.path().join("exports");
        std::fs::create_dir_all(&exports).unwrap();
        let moved = exports.join("clip.mov");
        std::fs::write(&moved, b"another").unwrap();
        let other = video_of(&dir.path().join("gone").join("clip.mov"), 3);
        assert_eq!(
            locate_videos(&[older.clone(), other], &[s(&exports)]),
            vec![None, Some(moved)]
        );
        // The newer video deleted and the older one moved back: its tag says so.
        tag(&path, 1);
        assert_eq!(
            locate_videos(&[older, video_of(&path, 2)], &[]),
            vec![there, None]
        );
    }

    #[test]
    fn a_moved_video_is_found_by_name_in_an_export_folder_subfolder() {
        let dir = temp_dir("moved");
        let sorted = dir.join("exports").join("monday");
        std::fs::create_dir_all(&sorted).unwrap();
        std::fs::write(sorted.join("Clip.MOV"), b"x").unwrap();
        let old = s(&dir.join("gone").join("clip.mov"));
        let located = locate(&[old], &[s(&dir.join("exports"))]);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(located, vec![Some(sorted.join("Clip.MOV"))]);
    }

    #[test]
    fn a_video_not_in_any_export_folder_is_missing() {
        let dir = temp_dir("missing");
        std::fs::write(dir.join("other.mov"), b"x").unwrap();
        let located = locate(
            &[s(&dir.join("old").join("clip.mov")), String::new()],
            &[s(&dir), "  ".into()],
        );
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(located, vec![None, None]);
    }

    #[test]
    fn two_missing_videos_with_one_name_are_not_given_the_same_file() {
        let dir = temp_dir("same_name");
        let exports = dir.join("exports");
        std::fs::create_dir_all(&exports).unwrap();
        std::fs::write(exports.join("clip.mov"), b"x").unwrap();
        let located = locate(
            &[
                s(&dir.join("a").join("clip.mov")),
                s(&dir.join("b").join("clip.mov")),
                s(&dir.join("c").join("other.mov")),
            ],
            &[s(&exports)],
        );
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(located, vec![None, None, None]);
    }

    #[test]
    fn a_file_that_is_another_videos_own_path_is_not_its_replacement() {
        let dir = temp_dir("claimed");
        let exports = dir.join("exports");
        std::fs::create_dir_all(&exports).unwrap();
        let here = exports.join("clip.mov");
        std::fs::write(&here, b"x").unwrap();
        let located = locate(
            &[s(&here), s(&dir.join("gone").join("CLIP.mov"))],
            &[s(&exports)],
        );
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(located, vec![Some(here), None]);
    }

    #[test]
    fn a_video_deeper_than_the_search_depth_is_not_found() {
        let dir = temp_dir("deep");
        let deep = dir.join("a").join("b").join("c");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(deep.join("clip.mov"), b"x").unwrap();
        let located = locate(&["C:/made-up/clip.mov".into()], &[s(&dir)]);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(located, vec![None]);
    }
}
