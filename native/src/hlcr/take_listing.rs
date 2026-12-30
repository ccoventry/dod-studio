//! The files a take's block folder holds, listed once for reading the take
//! (`take_evidence`, #1674).
//!
//! The Render tab's scan passes over what it can't list, which is right for a
//! list of takes and wrong for saying what one take holds: a stream folder
//! that can't be opened would look like a stream that isn't there. So this
//! listing is a walk of its own beside `sys::folder_walk`, which drops those
//! errors: one folder in the take that can't be listed, and the whole take is
//! [`BlockFolder::Unreadable`]. Everything after works from this one listing,
//! so a drive that goes away halfway can't make a take look shorter.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::scanner::{self, FIRST_FRAME};
use super::take_frames::{PREVIEW_DIR, is_frame_file};
use super::take_meta;
use super::take_record;

/// How many folders deep a take's own files sit: the block, `take0000`, the
/// stream, and one more for what someone put in it.
const TAKE_DEPTH: usize = 4;

/// What an entry of a folder is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EntryKind {
    Folder,
    /// A file, or a link: a link is never followed, but it is something the
    /// folder holds.
    File,
}

/// The streams HLAE records, by the folder it writes each to; OBS mode writes
/// to `all` too. One of these without a video is a part of the take that is
/// missing. A folder of any other name is a stream only when it holds a video
/// or frames.
const STREAM_NAMES: [&str; 3] = ["all", "hudcolor", "hudalpha"];

/// How a folder is listed and a drive asked: the disk's own answers
/// ([`Disk::real`]), or a test's.
pub(super) struct Disk<'a> {
    pub list: &'a dyn Fn(&Path) -> std::io::Result<Vec<(PathBuf, EntryKind)>>,
    pub drive_answers: &'a dyn Fn(&Path) -> bool,
}

impl Disk<'static> {
    pub fn real() -> Self {
        Self {
            list: &list_folder,
            drive_answers: &|path| {
                crate::sys::file_presence::FilePresence::new().drive_answers(path)
            },
        }
    }
}

pub(super) fn list_folder(folder: &Path) -> std::io::Result<Vec<(PathBuf, EntryKind)>> {
    std::fs::read_dir(folder)?
        .map(|entry| {
            let entry = entry?;
            let kind = if entry.file_type()?.is_dir() {
                EntryKind::Folder
            } else {
                EntryKind::File
            };
            Ok((entry.path(), kind))
        })
        .collect()
}

/// A take's block folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum BlockFolder {
    /// Not there, or nothing in it but Studio's own files and empty folders.
    Empty,
    HoldsFiles(TakeListing),
    DriveGone,
    /// It, or a folder in it, can't be listed, and why.
    Unreadable(String),
}

/// Lists `block`. Studio's own files are left out: the take's record, the OBS
/// state file and the preview pictures.
pub(super) fn look_at(block: &Path, disk: &Disk) -> BlockFolder {
    let mut listing = TakeListing {
        block: block.to_path_buf(),
        files: Vec::new(),
        folders: Vec::new(),
    };
    let listed = (disk.list)(block);
    let block_is_missing = listed
        .as_ref()
        .is_err_and(|e| e.kind() == ErrorKind::NotFound);
    match listed.and_then(|entries| listing.add(entries, TAKE_DEPTH, disk)) {
        Ok(()) if listing.files.is_empty() => BlockFolder::Empty,
        Ok(()) => BlockFolder::HoldsFiles(listing),
        Err(_) if !(disk.drive_answers)(block) => BlockFolder::DriveGone,
        Err(_) if block_is_missing && !is_behind_a_dead_link(block) => BlockFolder::Empty,
        Err(_) if block_is_missing => {
            BlockFolder::Unreadable(crate::messages::take_verdict::DEAD_LINK.to_string())
        }
        Err(e) => BlockFolder::Unreadable(e.to_string()),
    }
}

/// Whether `path`, or a folder above it, is a link that leads nowhere: its
/// drive may be unplugged while the link's own drive answers.
fn is_behind_a_dead_link(path: &Path) -> bool {
    path.ancestors().any(|folder| {
        std::fs::symlink_metadata(folder).is_ok_and(|m| m.file_type().is_symlink())
            && std::fs::metadata(folder).is_err()
    })
}

/// Every file and folder of a take but Studio's own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TakeListing {
    block: PathBuf,
    files: Vec<PathBuf>,
    folders: Vec<PathBuf>,
}

/// One stream folder of a take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Stream {
    /// The folder's name: `all`, `hudcolor`, ...
    pub name: String,
    pub holds: StreamHolds,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum StreamHolds {
    Video(PathBuf),
    /// A frame sequence of this many frames, its first one there.
    Frames(u64),
    /// No video or sequence Studio can read: frames without their first one,
    /// or, in a folder with a stream's name, nothing or any other file.
    NoVideo,
    /// None, and nothing says it is a stream.
    NotAStream,
}

impl TakeListing {
    fn add(
        &mut self,
        entries: Vec<(PathBuf, EntryKind)>,
        depth: usize,
        disk: &Disk,
    ) -> std::io::Result<()> {
        for (path, kind) in entries {
            let name = path.file_name().unwrap_or_default();
            match kind {
                EntryKind::File if take_meta::is_metadata(name) => {}
                EntryKind::File => self.files.push(path),
                EntryKind::Folder if name.eq_ignore_ascii_case(PREVIEW_DIR) => {}
                EntryKind::Folder => {
                    if depth > 1 {
                        let inside = (disk.list)(&path)?;
                        self.add(inside, depth - 1, disk)?;
                    }
                    self.folders.push(path);
                }
            }
        }
        Ok(())
    }

    /// HLAE's newest numbered `take*` folder that holds any file, or the block
    /// itself when none does. A folder with more to its name than the number
    /// (`take0000 - Copy`) is the take only when no other is.
    pub fn newest_take(&self) -> &Path {
        self.folders_in(&self.block)
            .filter(|folder| is_numbered_take(folder) && self.files_under(folder).next().is_some())
            .max_by_key(|folder| {
                let name = name_of(folder);
                (is_hlaes_number(&name), take_order(&name))
            })
            .unwrap_or(&self.block)
    }

    /// Whether a render saved under `render_take` (`RenderAttempt::take`) is
    /// of [`TakeListing::newest_take`]. One saved under none is when the
    /// folder has no other take it could be of.
    pub fn is_newest_take(&self, render_take: Option<&str>) -> bool {
        let newest = self.newest_take();
        match render_take {
            Some(name) => newest != self.block && name_of(newest).eq_ignore_ascii_case(name),
            None => !self
                .folders_in(&self.block)
                .any(|folder| folder != newest && is_numbered_take(folder)),
        }
    }

    /// Whether the numbered take folder called `name` came after
    /// [`TakeListing::newest_take`], so holds nothing any more. `false` when
    /// that is the block itself, and when either has more to its name than
    /// HLAE's number: a copy (`take0000 - Copy`) says nothing of what came
    /// first.
    pub fn is_gone_newer_take(&self, name: &str) -> bool {
        let newest = self.newest_take();
        newest != self.block
            && is_hlaes_number(name)
            && is_hlaes_number(&name_of(newest))
            && take_order(name) > take_order(&name_of(newest))
    }

    /// The stream folders of the take in `take`, by name. A link in place of a
    /// stream's folder is one without a video: nothing here follows it.
    pub fn streams(&self, take: &Path) -> Vec<Stream> {
        let mut streams: Vec<Stream> = self
            .folders_in(take)
            .filter(|folder| !(take == self.block && is_numbered_take(folder)))
            .map(|folder| Stream {
                name: name_of(folder),
                holds: self.stream_holds(folder),
            })
            .collect();
        let links = self.files_in(take).filter(|file| has_a_streams_name(file));
        streams.extend(links.map(|link| Stream {
            name: name_of(link),
            holds: StreamHolds::NoVideo,
        }));
        streams.sort_by_key(|stream| stream.name.to_lowercase());
        streams
    }

    fn stream_holds(&self, stream: &Path) -> StreamHolds {
        let files: Vec<&Path> = self.files_in(stream).collect();
        if let Some(video) = stream_video(&files) {
            return StreamHolds::Video(video.to_path_buf());
        }
        let is_first = |file: &&Path| name_of(file).eq_ignore_ascii_case(FIRST_FRAME);
        if files.iter().any(is_first) {
            let numbers = files
                .iter()
                .filter_map(|file| scanner::bmp_frame_number(file));
            StreamHolds::Frames(numbers.count() as u64)
        } else if has_a_streams_name(stream) || files.iter().any(|file| is_frame_file(file)) {
            StreamHolds::NoVideo
        } else {
            StreamHolds::NotAStream
        }
    }

    /// The sound in `folder` itself: the first wav by name, as the render
    /// picks it (`scanner::take_wav`).
    pub fn wav_in(&self, folder: &Path) -> Option<&Path> {
        self.files_in(folder)
            .filter(|file| has_extension(file, "wav"))
            .min_by_key(|file| name_of(file).to_lowercase())
    }

    /// Whether the take in `take` holds sound files beside its streams and
    /// nothing else.
    pub fn holds_only_sound(&self, take: &Path) -> bool {
        self.wav_in(take).is_some()
            && self
                .files_under(take)
                .all(|file| file.parent() == Some(take) && has_extension(file, "wav"))
    }

    /// The `.agr` files in the block folder.
    pub fn agr_files(&self) -> impl Iterator<Item = &Path> {
        self.files_in(&self.block)
            .filter(|file| has_extension(file, "agr"))
    }

    /// The folder an AGR take's sound is in: the newest `take*` one with a
    /// wav, or the block once `agr_take::place_take_sound` moved it there. In
    /// that order, as a wav still in a `take*` folder replaces a placed one.
    pub fn agr_sound_folder(&self) -> Option<&Path> {
        let take = self.newest_take();
        [take, &self.block]
            .into_iter()
            .find(|folder| self.wav_in(folder).is_some())
    }

    fn files_in<'a>(&'a self, folder: &Path) -> impl Iterator<Item = &'a Path> {
        entries_in(&self.files, folder)
    }

    fn folders_in<'a>(&'a self, folder: &Path) -> impl Iterator<Item = &'a Path> {
        entries_in(&self.folders, folder)
    }

    fn files_under<'a>(&'a self, folder: &Path) -> impl Iterator<Item = &'a Path> {
        self.files
            .iter()
            .map(PathBuf::as_path)
            .filter(move |file| file.starts_with(folder))
    }
}

/// The video among a stream folder's files, as `scanner::stream_video_path`
/// picks it, but from the listing, so one that has gone since isn't passed
/// over.
fn stream_video<'a>(files: &[&'a Path]) -> Option<&'a Path> {
    scanner::VIDEO_EXTENSIONS.iter().find_map(|ext| {
        let video = format!("video.{ext}");
        let named = |file: &&&Path| name_of(file).eq_ignore_ascii_case(&video);
        files.iter().find(named).copied()
    })
}

fn has_a_streams_name(path: &Path) -> bool {
    let name = name_of(path);
    STREAM_NAMES
        .iter()
        .any(|stream| name.eq_ignore_ascii_case(stream))
}

fn entries_in<'a>(paths: &'a [PathBuf], folder: &Path) -> impl Iterator<Item = &'a Path> {
    paths
        .iter()
        .map(PathBuf::as_path)
        .filter(move |path| path.parent() == Some(folder))
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// Whether a folder's name is `take` and digits, and nothing more.
fn is_hlaes_number(name: &str) -> bool {
    take_meta::is_take_number(&name.to_lowercase())
}

/// Sorts numbered take folders as HLAE made them: `take10000` comes after
/// `take9999`.
fn take_order(name: &str) -> (usize, String) {
    (name.len(), name.to_lowercase())
}

fn is_numbered_take(folder: &Path) -> bool {
    folder
        .file_name()
        .is_some_and(take_record::is_take_number_folder)
}

pub(super) fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case(extension))
}

#[cfg(test)]
#[path = "take_listing_tests.rs"]
mod tests;
