//! The activity log's lines about the search for moved demos
//! (`moved_demos.rs`).

/// How a search for moved demos ended.
#[derive(Clone, Copy)]
pub enum LocateEnd {
    Finished,
    TimeCap,
    EntryCap,
}

/// One search for moved demos: how many folders it started from, the deepest
/// folder level it read, how long it took, how it ended and what it found.
pub fn locate_search_line(
    folders: usize,
    depth: usize,
    ms: u128,
    end: LocateEnd,
    found: usize,
    looked_for: usize,
) -> String {
    let ended = match end {
        LocateEnd::Finished => "finished",
        LocateEnd::TimeCap => "stopped early: time limit",
        LocateEnd::EntryCap => "stopped early: entry limit",
    };
    format!(
        "[project] searched {folders} folder(s) for {looked_for} moved demo(s), down to level {depth}, in {ms} ms ({ended}): {found} found"
    )
}

/// What was read to tell the files apart, and what was left unread because
/// reading it could have downloaded it.
pub fn locate_reads_line(read: usize, left_unread: usize) -> String {
    format!(
        "[project] read the first 64 KB of {read} file(s) to tell them apart; {left_unread} file(s) in the cloud left unread"
    )
}

/// The demos found at the same place under the folder one was located in.
pub fn same_place_line(found: usize, looked_for: usize, ms: u128) -> String {
    format!(
        "[project] {found} of {looked_for} missing demo(s) are at the same place under the new folder ({ms} ms)"
    )
}

/// The relocated demos whose analyzer cache entry followed them to their new
/// path (#1973); the rest are read again when they are next grouped or scanned.
pub fn cache_followed_line(followed: usize, relocated: usize, ms: u128) -> String {
    format!(
        "[project] analyzer cache: {followed} of {relocated} relocated demo(s) keep their entry at the new path ({ms} ms)"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lines_say_how_the_search_went() {
        assert_eq!(
            locate_search_line(2, 3, 41, LocateEnd::TimeCap, 0, 1),
            "[project] searched 2 folder(s) for 1 moved demo(s), down to level 3, in 41 ms (stopped early: time limit): 0 found"
        );
        assert_eq!(
            locate_reads_line(3, 1),
            "[project] read the first 64 KB of 3 file(s) to tell them apart; 1 file(s) in the cloud left unread"
        );
        assert_eq!(
            cache_followed_line(1, 2, 5),
            "[project] analyzer cache: 1 of 2 relocated demo(s) keep their entry at the new path (5 ms)"
        );
        assert_eq!(
            same_place_line(36, 37, 12),
            "[project] 36 of 37 missing demo(s) are at the same place under the new folder (12 ms)"
        );
    }
}
