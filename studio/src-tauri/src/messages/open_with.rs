// messages/open_with.rs
// Errors and the activity-log line of Settings' "Open With for .dem files"
// (`dem_open_with.rs`, #528). Each function returns the text only; the caller
// still writes it to the log.

use native::utils::plural::counted;
use std::fmt::Display;

/// The Open With entries are registry-only, so other platforms have none.
#[cfg(not(windows))]
pub const OPEN_WITH_WINDOWS_ONLY: &str = "Open With for .dem files is Windows-only";

pub fn could_not_find_own_exe(err: impl Display) -> String {
    format!("Could not find DoD Studio's own exe: {err}")
}

pub fn could_not_open_classes_key(err: impl Display) -> String {
    format!("Could not open HKCU\\Software\\Classes: {err}")
}

pub fn could_not_add_open_with(err: impl Display) -> String {
    format!("Could not add DoD Studio to Open With for .dem files: {err}")
}

pub fn could_not_remove_open_with(err: impl Display) -> String {
    format!("Could not remove DoD Studio from Open With for .dem files: {err}")
}

/// The toggle was applied; `exe` is the program the entry points at.
pub fn open_with_changed(enabled: bool, exe: impl Display) -> String {
    format!(
        "📂 **Open With** — DoD Studio {} for .dem files ({exe})",
        if enabled { "listed" } else { "removed" },
    )
}

/// The first request of a burst from other copies arrived, with `files`
/// files: logged at once, so the burst is in the log before the page opens
/// anything, however long it runs (#2079's review).
pub fn files_arriving(files: usize) -> String {
    format!(
        "Open from Explorer: other copies are handing files over, {} in the first request",
        counted(files, "file", "files")
    )
}

/// Other copies handed files to this one: one line per burst, or per stretch
/// of a burst that runs on, with `copies` requests in it (`open_files.rs`,
/// #1989, #2079's review).
pub fn files_handed_over(files: usize, copies: usize) -> String {
    let by = if copies == 1 {
        "another copy".to_string()
    } else {
        format!("{copies} other copies")
    };
    format!(
        "Open from Explorer: {} handed over by {by}",
        counted(files, "file", "files")
    )
}

/// Why a handover failed: every pipe instance stayed busy for `waited_secs`.
pub fn handover_timed_out(waited_secs: f64) -> String {
    format!("the running copy kept the pipe busy for {waited_secs:.1} s")
}

/// Why a handover failed: opening or writing the pipe gave `code`.
pub fn handover_error(code: u32) -> String {
    format!("error {code}")
}

/// Why a handover failed: the running copy had the request but did not say
/// it took the files within `waited_secs` (frozen, #2080).
pub fn handover_unanswered(waited_secs: f64) -> String {
    format!("the running copy did not say it took them within {waited_secs:.1} s")
}

/// Why a handover failed: the running copy let go of the pipe without taking
/// the files (closing, its window not responding, or any other reason, #2080).
pub const HANDOVER_NOT_TAKEN: &str =
    "the running copy let go without taking them (it may be closing or not responding)";

/// Studio has decided to close or restart: files opened from Explorer from now
/// on open in a window of their own (#2080).
pub const STOPPED_TAKING_FILES: &str =
    "Open from Explorer: Studio is closing; files opened from now on open in a new window";

/// The close or the update's install did not go through and Studio stays open:
/// files opened from Explorer open in this window again (#2080, #2012).
pub const TAKING_FILES_AGAIN: &str =
    "Open from Explorer: Studio stayed open; files opened from now on open in this window again";

/// Another copy handed this one `files` files while this one is closing: not
/// taken, so that copy opens them in a window of its own (#2080).
pub fn refused_while_closing(files: usize) -> String {
    format!(
        "Open from Explorer: another copy offered {} while this copy is closing; not taken, so that copy opens them itself",
        file_count(files)
    )
}

/// Another copy handed this one `files` files while this one's window did
/// not answer within `waited_secs` (not responding): not taken, so that copy
/// opens them in a window of its own (#2080).
pub fn refused_while_not_responding(files: usize, waited_secs: f64) -> String {
    format!(
        "Open from Explorer: another copy offered {} while this copy's window did not answer within {waited_secs:.1} s; not taken, so that copy opens them itself",
        file_count(files)
    )
}

/// Another copy stopped waiting before it heard that this one took its
/// `files` files (writing or flushing the answer gave `code`): that copy
/// opens them itself, so this one drops them rather than open them twice
/// (#2080).
pub fn sender_stopped_waiting(files: usize, code: u32) -> String {
    format!(
        "Open from Explorer: another copy stopped waiting before this copy could take its {} (error {code}); that copy opens them itself",
        file_count(files)
    )
}

/// "1 file" or "`files` files".
fn file_count(files: usize) -> String {
    if files == 1 {
        "1 file".to_string()
    } else {
        format!("{files} files")
    }
}

/// A copy started with files could neither hand them to the running copy
/// (`reason`) nor take the pipe (`code` is why the pipe was refused), so it
/// opens them in a window of its own (#2051).
pub fn first_pipe_refused(reason: impl Display, code: u32) -> String {
    format!(
        "Open from Explorer: could not hand the files to the running copy ({reason}) or take the pipe (error {code}); opening them in a new window, which takes the pipe once it is free"
    )
}

/// A copy started with files could not hand them over (`reason`), but the
/// copy holding the pipe had gone, so this one took it (#2051).
pub fn took_pipe_after_failed_handover(reason: impl Display) -> String {
    format!(
        "Open from Explorer: could not hand the files to the running copy ({reason}); it has closed, so this copy took the pipe and opens them"
    )
}

/// A copy that found the pipe taken took it once the other copy closed,
/// `secs` later: files opened from Explorer now come to this window.
pub fn took_pipe_once_free(secs: u64) -> String {
    format!(
        "Open from Explorer: took the pipe after the earlier copy closed, after {secs} s; files opened from Explorer now come to this window"
    )
}

/// A client connected but sent no request within `secs`: dropped, so later
/// copies still get through.
pub fn silent_client_dropped(secs: u64) -> String {
    format!("Open from Explorer: a client connected but sent nothing for {secs} s; dropped it")
}

/// A client sent `bytes` bytes that stop mid-line and then nothing more
/// within `secs`: dropped. Its next write fails, so that copy opens its
/// files itself.
pub fn cut_request_dropped(bytes: usize, secs: u64) -> String {
    format!(
        "Open from Explorer: a client sent part of a request ({bytes} bytes, cut mid-line) and then nothing for {secs} s; dropped it"
    )
}

/// The thread that receives other copies' files could not start: every later
/// copy opens a window of its own.
pub fn server_thread_failed(err: impl Display) -> String {
    format!(
        "Open from Explorer: could not start the thread that receives files from other copies ({err}); files opened later open in windows of their own"
    )
}

/// The thread that logs handed-over files could not start: they still open.
pub fn log_thread_failed(err: impl Display) -> String {
    format!(
        "Open from Explorer: could not start the thread that logs handed-over files ({err}); they still open, unlogged"
    )
}

pub fn pipe_create_failed(code: u32) -> String {
    format!("Open from Explorer: could not make the next pipe instance (error {code}); retrying")
}

pub fn pipe_wait_failed(code: u32) -> String {
    format!("Open from Explorer: waiting for another copy failed (error {code})")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_with_text_matches_its_original_inline_text() {
        assert_eq!(
            could_not_open_classes_key("denied"),
            "Could not open HKCU\\Software\\Classes: denied"
        );
        assert_eq!(
            could_not_add_open_with("x"),
            "Could not add DoD Studio to Open With for .dem files: x"
        );
        assert_eq!(
            open_with_changed(false, "C:/a.exe"),
            "📂 **Open With** — DoD Studio removed for .dem files (C:/a.exe)"
        );
        #[cfg(not(windows))]
        assert_eq!(
            OPEN_WITH_WINDOWS_ONLY,
            "Open With for .dem files is Windows-only"
        );
    }

    #[test]
    fn open_from_explorer_text_names_the_count_and_the_error() {
        assert_eq!(
            files_handed_over(1, 1),
            "Open from Explorer: 1 file handed over by another copy"
        );
        assert_eq!(
            files_handed_over(14, 14),
            "Open from Explorer: 14 files handed over by 14 other copies"
        );
        let refused = first_pipe_refused(handover_timed_out(10.02), 5);
        assert!(refused.contains("busy for 10.0 s"), "{refused}");
        assert!(refused.contains("error 5"), "{refused}");
        assert!(took_pipe_after_failed_handover(handover_error(2)).contains("(error 2)"));
        assert!(took_pipe_once_free(3).contains("after 3 s"));
        assert!(silent_client_dropped(2).contains("nothing for 2 s"));
        let cut = cut_request_dropped(11, 2);
        assert!(cut.contains("part of a request (11 bytes"), "{cut}");
        assert!(files_arriving(3).contains("3 files in the first request"));
        assert!(server_thread_failed("no memory").contains("(no memory)"));
        assert!(log_thread_failed("no memory").contains("(no memory)"));
        assert!(pipe_create_failed(6).contains("error 6"));
        assert!(pipe_wait_failed(7).contains("error 7"));
    }
}
