//! Errors of splitting a demo into one file per map (`demo_split.rs`,
//! `demo_split_run.rs`).

use std::fmt::Display;

use crate::utils::plural::counted;

/// The demo path has no parent folder to write the parts into.
pub fn demo_has_no_folder() -> String {
    "the demo has no folder".to_string()
}

/// The split was asked for the map at `part` (1-based) and the demo has none.
pub fn demo_has_no_map(part: usize) -> String {
    format!("the demo has no map {part}")
}

/// The map's frames could not be cut out of the demo.
pub fn map_could_not_be_cut_out(part: usize, map: &str) -> String {
    format!("map {part} ({map}) could not be cut out")
}

/// The written part did not parse when read back.
pub fn map_did_not_read_back(part: usize, map: &str, err: impl Display) -> String {
    format!("map {part} ({map}) did not read back: {err}")
}

/// Activity log: a file cut short under a piece's name, once the piece is
/// ready to take its place; `kept` is why the Recycle Bin didn't take it.
pub fn cut_short_piece(file: impl Display, kept: Option<&str>) -> String {
    match kept {
        None => {
            format!(
                "[split] {file} was cut short: sent to the Recycle Bin, so its map can be written again"
            )
        }
        Some(why) => format!(
            "[split] {file} was cut short and could not go to the Recycle Bin ({why}), so its map goes beside it"
        ),
    }
}

/// Activity log: a file that isn't the piece has the piece's name.
pub fn piece_name_taken(file: impl Display) -> String {
    format!(
        "[split] {file} could not be read or is another demo, so it stays: the map with its name goes beside it"
    )
}

/// The written part read back as other than exactly its one map, so it is not
/// saved.
pub fn map_read_back_as_other_maps(part: usize, map: &str, maps: usize) -> String {
    format!(
        "map {part} ({map}) read back as {}; it was not saved",
        counted(maps, "map", "maps")
    )
}

/// The written part has fewer frames than the demo has of that map, or others:
/// a demo joined from several recordings can hold a map in more than one part.
pub fn map_is_incomplete(part: usize, map: &str, has: usize, of: usize) -> String {
    format!(
        "map {part} ({map}) could not be cut out whole ({has} of its {of} frames), so it was not saved; the demo itself is unchanged"
    )
}

/// A demo whose size or date the drive doesn't tell.
pub fn no_file_details() -> String {
    "its size and date could not be read".to_string()
}

/// Activity log: a piece keeps today's date.
pub fn piece_not_dated(file: impl Display, err: impl Display) -> String {
    format!("[split] {file} could not be dated like its recording: {err}")
}

/// Added to a split's error when some maps failed and others were written:
/// `files` are the names of those, which sit next to the demo.
pub fn still_written(files: &[String]) -> String {
    format!(" (still written: {})", files.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_says_what_became_of_a_file_with_a_pieces_name() {
        let file = "E:/demos/a_split1_armory.dem";
        assert_eq!(
            cut_short_piece(file, None),
            "[split] E:/demos/a_split1_armory.dem was cut short: sent to the Recycle Bin, so its map can be written again"
        );
        assert_eq!(
            cut_short_piece(file, Some("in use")),
            "[split] E:/demos/a_split1_armory.dem was cut short and could not go to the Recycle Bin (in use), \
             so its map goes beside it"
        );
        assert!(
            piece_name_taken(file)
                .starts_with("[split] E:/demos/a_split1_armory.dem could not be read")
        );
    }
}
