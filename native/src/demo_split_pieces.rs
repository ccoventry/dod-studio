//! The files of a split (`demo_split_run.rs`) next to its demo: which pieces
//! an earlier split left there whole, which it left cut short, and how a piece
//! is written so that a file under its name is always a whole one (#2368).

use std::path::{Path, PathBuf};

use hl_demo_auditor::repair::{holds_demo_header, lost_directory_in};

use crate::demo_split::{MapSegment, segments_in, split_name};
use crate::demo_split_check::{is_piece_length, piece_label};
use crate::demo_split_quick::Stretch;
use crate::demo_split_run::Written;
use crate::messages::demo_split as messages;
use crate::patch::protocol47::new_part_file;
use crate::patch::protocol47_files::recover::sweep_part_files_named;
use crate::patch::protocol47_files::swap::ASIDE_SUFFIX;
use crate::sys::file_in_use::retry_while_in_use;
use crate::sys::file_move::move_no_replace;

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
/// written again (#2368), and so is the map whose piece's name another
/// recording has, told by its length (`length_of` answers a map's), unless
/// the whole piece is beside it under a number ([`numbered_beside`]).
///
/// Only a file under the name a split gives a piece today is in the way.
/// `split_files` also answers the name used before (`<demo>_<map>.dem`),
/// which a player's own recording can have: one that isn't the piece is
/// nothing to do with the split.
pub(crate) fn already_split(
    segs: &[MapSegment],
    length_of: &dyn Fn(usize) -> Option<f32>,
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
        let already = |path: &Path, size_bytes: u64| Written {
            index: i,
            size_bytes,
            path: path.to_string_lossy().to_string(),
            map: seg.map.clone(),
            seconds: seg.seconds(),
        };
        let seconds = length_of(i).unwrap_or(seg.seconds());
        let there = read_as_piece(&path, &seg.map, seconds);
        if let Found::Piece { size_bytes } = there {
            pieces.already.push(already(&path, size_bytes));
            continue;
        }
        let cut_short = matches!(there, Found::CutShort);
        let piece_beside = || {
            numbered_beside(dir, name).find_map(|name| {
                let path = dir.join(name);
                match read_as_piece(&path, &seg.map, seconds) {
                    Found::Piece { size_bytes } => Some(already(&path, size_bytes)),
                    Found::CutShort | Found::Other => None,
                }
            })
        };
        if let Some(piece) = piece_beside() {
            pieces.already.push(piece);
            continue;
        }
        pieces.missing.push(i);
        if name == format!("{}.dem", split_name(stem, segs, seg)) {
            pieces.in_the_way.push(InTheWay {
                index: i,
                path,
                cut_short,
            });
        }
    }
    pieces
}

/// What a file under a piece's name turned out to be ([`read_as_piece`]).
enum Found {
    /// A whole demo of the piece's one map.
    Piece { size_bytes: u64 },
    /// It doesn't read as a whole demo.
    CutShort,
    /// Another whole demo, or one that can't be read now.
    Other,
}

/// Reads the file at `path` in full as the piece of the map `map`, which is to
/// be `seconds` long.
fn read_as_piece(path: &Path, map: &str, seconds: f32) -> Found {
    let Ok(bytes) = std::fs::read(path) else {
        return Found::Other;
    };
    let whole = Some(&bytes)
        .filter(|b| holds_its_directory(b))
        .and_then(|b| segments_in(b).ok());
    match whole.as_deref() {
        Some([only]) if only.map == map && is_piece_length(only.seconds(), seconds) => {
            Found::Piece {
                size_bytes: bytes.len() as u64,
            }
        }
        Some(_) => Found::Other,
        None => Found::CutShort,
    }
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
/// [`write_piece`] writes when the Recycle Bin can't take it. One whose header
/// names another map than `map` is no piece of it. `None` when none is left.
pub(crate) fn whole_piece(dir: &Path, name: String, map: &str) -> Option<String> {
    let is_piece = |name: &String| {
        let path = dir.join(name);
        !is_cut_short(&path) && piece_label(&path).is_none_or(|label| label.is_of(map))
    };
    std::iter::once(name.clone())
        .chain(numbered_beside(dir, &name))
        .find(is_piece)
}

/// [`whole_piece`], of the map `seg` that takes `stretch` of its demo: not
/// another recording of the map that has the piece's name, or a piece split
/// off before the demo was whole, both told by their length and size
/// ([`PieceLabel`](crate::demo_split_check::PieceLabel)).
pub(crate) fn whole_piece_of(
    dir: &Path,
    name: String,
    seg: &MapSegment,
    stretch: Stretch,
) -> Option<String> {
    let is_piece = |name: &String| {
        let path = dir.join(name);
        !is_cut_short(&path)
            && piece_label(&path)
                .is_none_or(|label| label.is_of(&seg.map) && label.is_as_long(stretch, seg.index))
    };
    std::iter::once(name.clone())
        .chain(numbered_beside(dir, &name))
        .find(is_piece)
}

/// The names of the files in `dir` numbered after the piece `name`: `<name>
/// (2).dem` and on, up to the first number not there.
fn numbered_beside(dir: &Path, name: &str) -> impl Iterator<Item = String> {
    let stem = name.strip_suffix(".dem").unwrap_or(name);
    (2..)
        .map(move |n| numbered_name(stem, n))
        .take_while(move |name| dir.join(name).is_file())
}

/// Whether the file at `path` is one a split didn't finish: it stops inside
/// its header, has no demo's header (one a power cut left as zeros), or lacks
/// its whole directory ([`lost_directory_in`]).
/// Reads a few hundred bytes, so it can be asked each time a demo is shown,
/// where [`already_split`] reads the whole piece. A file that can't be read
/// now is not called cut short, as there.
fn is_cut_short(path: &Path) -> bool {
    holds_demo_header(path).is_ok_and(|whole| !whole || lost_directory_in(path).unwrap_or(false))
}

/// Sends the file at `path` to the Recycle Bin, or says why it can't.
pub(crate) fn to_recycle_bin(path: &Path) -> Result<(), String> {
    let mut outcome = crate::sys::recycle_bin::recycle(vec![path.to_path_buf()], |_| {});
    outcome.pop().flatten().map_or(Ok(()), Err)
}

/// Saves `out` as the piece `name` in `dir`, by way of a part file
/// ([`write_part`]) that takes the name once it is whole ([`place_part`]), so
/// a file under a piece's name is always a whole piece, which
/// [`already_split`] can take as it is (#2368), and a Studio closed midway
/// leaves no cut-off demo there. The part is removed on any error.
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
    let part = write_part(&dir.join(format!("{name}.dem")), out)?;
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
    Ok((place_part(&part, dir, name)?, cut_short))
}

/// Writes `bytes` to a part file of its own beside `target` and returns its
/// path. Named by [`new_part_file`], so two splits of one demo never share
/// one; one a closed Studio left is cleared by [`sweep_left_parts`]. A failed
/// one is removed.
pub(crate) fn write_part(target: &Path, bytes: &[u8]) -> Result<PathBuf, String> {
    use std::io::Write as _;
    let failed = |e| crate::messages::could_not_write(target.display(), e);
    let (part, mut file) = new_part_file(target).map_err(failed)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    if let Err(e) = written {
        let _ = std::fs::remove_file(&part);
        return Err(failed(e));
    }
    Ok(part)
}

/// Moves `part` to `dir/name.dem`, or to the first of `name (2).dem` and so
/// on that is free. The move itself claims the name, so two maps saved at
/// once can never take the same one. When it can't be moved, it is removed.
pub(crate) fn place_part(part: &Path, dir: &Path, name: &str) -> Result<PathBuf, String> {
    for n in 1.. {
        let path = if n == 1 {
            dir.join(format!("{name}.dem"))
        } else {
            dir.join(numbered_name(name, n))
        };
        // A virus scan can hold the file just written for a moment (#2013).
        match retry_while_in_use(|| move_no_replace(part, &path)) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                let _ = std::fs::remove_file(part);
                return Err(crate::messages::could_not_write(path.display(), e));
            }
        }
    }
    unreachable!("an unused name")
}

/// The file name of the `n`th piece `name`, counting from 2, beside a first
/// `name.dem` that was taken.
fn numbered_name(name: &str, n: usize) -> String {
    format!("{name} ({n}).dem")
}

/// Whether `name`, a part file's, is of a map a split writes: the name it was
/// for has `_split<N>_` in it ([`split_name`]). Undo's moved-aside demos
/// (`.undo.part`) are not.
fn is_split_part(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let Some((stem, rest)) = lower.rsplit_once(".dem.") else {
        return false;
    };
    let is_split_name = stem.match_indices("_split").any(|(at, tag)| {
        let after = &stem[at + tag.len()..];
        after
            .split_once('_')
            .is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
    });
    is_split_name && !rest.ends_with(ASIDE_SUFFIX)
}

/// Removes, in the folder of `demo`, the part files that splits cut off (a
/// closed Studio, a crash) left: before a new split writes there, since each
/// can be as large as a map's demo. Only by the rules of
/// `protocol47_files::recover::sweep_part_files`: Studio's own part naming,
/// its process gone, not written just now, in no program and not in `named`
/// (the ones a convert record names). Returns the removed ones.
pub fn sweep_left_parts(
    demo: &Path,
    named: &std::collections::HashSet<String>,
    now: std::time::SystemTime,
) -> Vec<PathBuf> {
    sweep_part_files_named(demo.parent(), &is_split_part, named, now).removed
}

#[cfg(test)]
#[path = "demo_split_pieces_tests.rs"]
mod tests;
