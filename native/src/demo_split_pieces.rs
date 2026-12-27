//! The files of a split (`demo_split.rs`) next to its demo: which pieces an
//! earlier split left there whole, which it left cut short, and how a piece is
//! written so that a file under its name is always a whole one (#2368).

use std::path::{Path, PathBuf};

use crate::demo_split::{MapSegment, Written, segments_in, split_name};
use crate::messages::demo_split as messages;

/// A file under a piece's name that an earlier split didn't finish: it does
/// not read as a whole demo, so its map was written again (#2368).
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct CutShort {
    pub path: String,
    /// Why it could not go to the Recycle Bin. It then stays where it is,
    /// and the piece is beside it as `name (2).dem`.
    pub kept: Option<String>,
}

/// What [`already_split`] made of the maps a split is to keep.
pub(crate) struct Pieces {
    /// Those whose piece is there.
    pub already: Vec<Written>,
    /// Those a split still writes.
    pub missing: Vec<usize>,
    /// The files under the names some of `missing` are to take.
    pub in_the_way: Vec<InTheWay>,
}

/// A file under a missing piece's name.
pub(crate) struct InTheWay {
    /// The piece's map ([`MapSegment::index`]).
    pub index: usize,
    pub path: PathBuf,
    /// It doesn't read as a whole demo. Otherwise it couldn't be read now, or
    /// it is another whole demo, and a split leaves it alone.
    pub cut_short: bool,
}

/// Which of the maps of `keep` have their piece in `dir` already, by the
/// names in `found` (one entry per map, as `demo_maps_scan::split_files`
/// answers for the demo `stem`). A file found under a piece's name counts
/// only when it is a whole demo ([`holds_its_directory`]) of that one map:
/// one cut short (an older build's split that failed while writing it) is
/// written again (#2368).
///
/// Only a file under the name a split gives a piece today is in the way.
/// `split_files` also answers the name used before (`<demo>_<map>.dem`),
/// which a player's own recording can have: one that isn't the piece is
/// nothing to do with the split.
pub(crate) fn already_split(
    segs: &[MapSegment],
    keep: Vec<usize>,
    found: &[Option<String>],
    dir: &Path,
    stem: &str,
) -> Pieces {
    let mut pieces = Pieces {
        already: Vec::new(),
        missing: Vec::new(),
        in_the_way: Vec::new(),
    };
    for i in keep {
        let Some((seg, name)) = segs.get(i).zip(found.get(i).and_then(Option::as_deref)) else {
            pieces.missing.push(i);
            continue;
        };
        let path = dir.join(name);
        let bytes = std::fs::read(&path).ok();
        // Its maps, when it is a whole demo.
        let whole = bytes
            .as_deref()
            .filter(|b| holds_its_directory(b))
            .and_then(|b| segments_in(b).ok());
        if let Some([only]) = whole.as_deref()
            && only.map == seg.map
        {
            pieces.already.push(Written {
                index: i,
                size_bytes: bytes.map_or(0, |b| b.len() as u64),
                path: path.to_string_lossy().to_string(),
                map: seg.map.clone(),
                seconds: seg.seconds(),
            });
            continue;
        }
        pieces.missing.push(i);
        if name == format!("{}.dem", split_name(stem, segs, seg)) {
            pieces.in_the_way.push(InTheWay {
                index: i,
                path,
                cut_short: bytes.is_some() && whole.is_none(),
            });
        }
    }
    pieces
}

/// Whether the demo in `bytes` holds its whole directory, the last thing a
/// demo's writer writes. One cut within its last few bytes still reads as
/// its map, as nothing here needs the last entry's length.
fn holds_its_directory(bytes: &[u8]) -> bool {
    let i32_at = |at: usize| usize::try_from(dod::le::i32_at(bytes, at)?).ok();
    let end = i32_at(540).and_then(|directory| {
        let count = i32_at(directory)?;
        directory
            .checked_add(4)?
            .checked_add(count.checked_mul(92)?)
    });
    end.is_some_and(|end| end <= bytes.len())
}

/// The whole piece in `dir` for the one found there as `name`: that file, or
/// when it is cut short the first whole `name (2).dem` and on, which
/// [`write_piece`] writes when the Recycle Bin can't take it. `None` when all
/// of them are cut short.
pub(crate) fn whole_piece(dir: &Path, name: String) -> Option<String> {
    if !is_cut_short(&dir.join(&name)) {
        return Some(name);
    }
    let stem = name.strip_suffix(".dem")?;
    (2..)
        .map(|n| numbered_name(stem, n))
        .take_while(|name| dir.join(name).is_file())
        .find(|name| !is_cut_short(&dir.join(name)))
}

/// Whether the file at `path` stops before the end a split writes it: inside
/// its header, or without its whole directory
/// ([`hl_demo_auditor::repair::lost_directory_in`]). Reads a few hundred
/// bytes, so it can be asked each time a demo is shown, where
/// [`already_split`] reads the whole piece. A file that can't be read now is
/// not called cut short, as there.
fn is_cut_short(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|file| {
        file.len() < crate::patch::DEMO_HEADER_SIZE as u64
            || hl_demo_auditor::repair::lost_directory_in(path).unwrap_or(false)
    })
}

/// Sends the file at `path` to the Recycle Bin, or says why it can't.
pub(crate) fn to_recycle_bin(path: &Path) -> Result<(), String> {
    let mut outcome = crate::sys::recycle_bin::recycle(vec![path.to_path_buf()], |_| {});
    outcome.pop().flatten().map_or(Ok(()), Err)
}

/// The temporary file a piece named `name` is written to.
pub(crate) fn part_path(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.dem.part"))
}

/// Writes `out` as the piece `name` in `dir` by way of [`part_path`], renamed
/// into place once whole and removed on any error, so a file under a piece's
/// name is always a whole piece, which [`already_split`] can take as it is
/// (#2368). One an unfinished split left is written over.
///
/// `there`, the file under the piece's name now, goes to `recycle` when it is
/// cut short, and only once the new piece is on the disk; anything else stays
/// and the piece goes beside it. The activity log says which as it happens,
/// so a split that fails after it has still said so.
///
/// Returns the piece's path, and what became of a cut-short file.
pub(crate) fn write_piece(
    dir: &Path,
    name: &str,
    out: &[u8],
    there: Option<&InTheWay>,
    recycle: &dyn Fn(&Path) -> Result<(), String>,
) -> Result<(PathBuf, Option<CutShort>), String> {
    let part = part_path(dir, name);
    let failed = |target: &Path, e: std::io::Error| {
        // Nothing to keep: the piece is written again on the next split.
        let _ = std::fs::remove_file(&part);
        crate::messages::could_not_write(target.display(), e)
    };
    std::fs::write(&part, out).map_err(|e| failed(&dir.join(format!("{name}.dem")), e))?;
    let cut_short = match there {
        Some(file) if file.cut_short => {
            let kept = recycle(&file.path).err();
            crate::log_markdown(&messages::cut_short_piece(
                file.path.display(),
                kept.as_deref(),
            ));
            Some(CutShort {
                path: file.path.to_string_lossy().to_string(),
                kept,
            })
        }
        Some(file) => {
            crate::log_markdown(&messages::piece_name_taken(file.path.display()));
            None
        }
        None => None,
    };
    let target = free_path(dir, name);
    std::fs::rename(&part, &target).map_err(|e| failed(&target, e))?;
    Ok((target, cut_short))
}

/// A path next to `dir/name.dem` that doesn't exist yet: `name.dem`, then
/// `name (2).dem`, and so on.
#[expect(
    clippy::expect_used,
    reason = "an unbounded range always yields a free name"
)]
pub(crate) fn free_path(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(format!("{name}.dem"));
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|n| dir.join(numbered_name(name, n)))
        .find(|p| !p.exists())
        .expect("an unused name")
}

/// The file name of the `n`th piece `name`, counting from 2, beside a first
/// `name.dem` that was taken.
fn numbered_name(name: &str, n: usize) -> String {
    format!("{name} ({n}).dem")
}
