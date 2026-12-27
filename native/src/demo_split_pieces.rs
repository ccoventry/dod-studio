//! The files of a split (`demo_split.rs`) next to its demo: which pieces an
//! earlier split left there whole, which it left cut short, and how a piece is
//! written so that a file under its name is always a whole one (#2368).

use crate::demo_split::{MapSegment, Written, segments_in};

/// A file under a piece's name that an earlier split didn't finish: it does
/// not read as a whole demo, so its map is written again, under that name
/// once the file is out of the way (#2368).
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct CutShort {
    /// The map it should have held ([`MapSegment::index`]).
    pub index: usize,
    pub path: String,
    /// Why it could not go to the Recycle Bin. It then stays where it is,
    /// and the piece is written beside it as `name (2).dem`.
    pub kept: Option<String>,
}

/// What [`already_split`] made of the maps a split is to keep.
pub(crate) struct Pieces {
    /// Those whose piece is there.
    pub already: Vec<Written>,
    /// Those a split still writes.
    pub missing: Vec<usize>,
    /// Of `missing`, those with a file cut short under the piece's name.
    pub cut_short: Vec<(usize, std::path::PathBuf)>,
}

/// Which of the maps of `keep` have their piece in `dir` already, by the
/// names in `found` (one entry per map, as `demo_maps_scan::split_files`
/// answers). A file found under a piece's name counts only when it is a
/// whole demo ([`holds_its_directory`]) of that one map: one cut short (an
/// older build's split that failed while writing it) is written again
/// (#2368). So is one that can't be read now, or that is another whole demo,
/// but neither is called cut short: the split leaves such a file alone.
pub(crate) fn already_split(
    segs: &[MapSegment],
    keep: Vec<usize>,
    found: &[Option<String>],
    dir: &std::path::Path,
) -> Pieces {
    let mut pieces = Pieces {
        already: Vec::new(),
        missing: Vec::new(),
        cut_short: Vec::new(),
    };
    for i in keep {
        let there = segs.get(i).zip(found.get(i).and_then(Option::as_deref));
        let read = there.and_then(|(seg, name)| {
            let path = dir.join(name);
            Some((seg, std::fs::read(&path).ok()?, path))
        });
        let Some((seg, bytes, path)) = read else {
            pieces.missing.push(i);
            continue;
        };
        match segments_in(&bytes) {
            Ok(back) if holds_its_directory(&bytes) => {
                if back.len() == 1 && back[0].map == seg.map {
                    pieces.already.push(Written {
                        index: i,
                        size_bytes: bytes.len() as u64,
                        path: path.to_string_lossy().to_string(),
                        map: seg.map.clone(),
                        seconds: seg.seconds(),
                    });
                } else {
                    pieces.missing.push(i);
                }
            }
            _ => {
                pieces.missing.push(i);
                pieces.cut_short.push((i, path));
            }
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

/// Sends the file at `path` to the Recycle Bin, or says why it can't.
pub(crate) fn to_recycle_bin(path: &std::path::Path) -> Result<(), String> {
    let mut outcome = crate::sys::recycle_bin::recycle(vec![path.to_path_buf()], |_| {});
    outcome.pop().flatten().map_or(Ok(()), Err)
}

/// The temporary file [`write_piece`] writes the piece at `target` to.
pub(crate) fn part_path(target: &std::path::Path) -> std::path::PathBuf {
    let mut part = target.as_os_str().to_owned();
    part.push(".part");
    std::path::PathBuf::from(part)
}

/// Writes `out` as the piece at `target` by way of `target` with `.part`
/// added, renamed into place once whole and removed on any error, so a file
/// under a piece's name is always a whole piece, which [`already_split`]
/// can take as it is (#2368).
pub(crate) fn write_piece(target: &std::path::Path, out: &[u8]) -> Result<(), String> {
    let part = part_path(target);
    let written = std::fs::write(&part, out).and_then(|()| std::fs::rename(&part, target));
    written.map_err(|e| {
        // Nothing to keep: the piece is written again on the next split.
        let _ = std::fs::remove_file(&part);
        crate::messages::could_not_write(target.display(), e)
    })
}

/// A path next to `dir/name.dem` that doesn't exist yet: `name.dem`, then
/// `name (2).dem`, and so on.
#[expect(
    clippy::expect_used,
    reason = "an unbounded range always yields a free name"
)]
pub(crate) fn free_path(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    let first = dir.join(format!("{name}.dem"));
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|n| dir.join(format!("{name} ({n}).dem")))
        .find(|p| !p.exists())
        .expect("an unused name")
}
