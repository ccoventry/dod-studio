//! Which file each demo was when Studio handed it to the game (#1978).
//!
//! `settled_demo` asks whether the demos are still the files Studio checked,
//! for the last time as their list goes to the game. The game opens them one
//! at a time after that, hours later for a long review or batch, and a file
//! saved over meanwhile is another demo: its highlights are elsewhere in it,
//! and one over the engine's entity limit closes the game. So the list itself
//! says what each file was, its size and modified time, and the hook DLL
//! (goldsrc-hooks `demo_check.rs`) looks again just before it opens each one:
//! a capture batch skips a changed demo and goes on, a review says why it
//! can't play it.
//!
//! A trimmed or converted copy gets no stamp. Only Studio writes in the
//! folders those are kept in, each named after the demo it is of, and one
//! made again there is the same recording with a new time.
//!
//! A hook DLL older than this plays both files as it always did: it skips
//! the batch file's line as a comment, and the queue's option as one it
//! doesn't know.

use std::path::{Path, PathBuf};

use crate::patch::entity_counts::since_1970_ns;

/// What a batch file's line with the demo's stamp starts with, right after
/// the `demo` line (goldsrc-hooks `demo_check::BATCH_LINE`).
const BATCH_CHECK: &str = "//check\t";

/// The review queue's header option with one demo's stamp and path
/// (goldsrc-hooks `review_queue_file::CHECK_KEY`).
const REVIEW_CHECK: &str = "check";

/// `demo`'s file as it is now, `<size>:<modified>`: the time in nanoseconds
/// since 1970, negative before it (goldsrc-hooks `demo_check::DemoStamp`).
/// `None` when Windows doesn't say, and the demo then plays unchecked.
fn stamp_text(demo: &Path) -> Option<String> {
    let file = std::fs::metadata(demo).ok()?;
    let modified_ns = since_1970_ns(file.modified().ok()?);
    Some(format!("{}:{modified_ns}", file.len()))
}

/// The folders Studio keeps trimmed and converted copies in
/// ([`crate::patch::copy_cache`]).
fn kept_copies() -> [PathBuf; 2] {
    [
        crate::patch::trimmed_copies::copies_root(),
        crate::patch::protocol48_copies::copies_root(),
    ]
}

/// A check of each demo for [`batch_with`] and [`review_with`]: its
/// [`stamp_text`], none for a copy in one of `kept`.
fn stamp_outside(kept: [PathBuf; 2]) -> impl Fn(&Path) -> Option<String> {
    move |demo| {
        if kept.iter().any(|root| demo.starts_with(root)) {
            return None;
        }
        stamp_text(demo)
    }
}

/// The batch file `text` (`runtime_batch`) with each demo's file as it is
/// now. Call it once the copies the batch plays from are made.
pub fn batch_with_checks(text: &str) -> String {
    batch_with(text, stamp_outside(kept_copies()))
}

/// [`batch_with_checks`], asking `stamp` about each demo.
fn batch_with(text: &str, stamp: impl Fn(&Path) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        out.push_str(line);
        out.push('\n');
        if let Some(demo) = line.strip_prefix("demo\t")
            && let Some(stamp) = stamp(Path::new(demo))
        {
            out.push_str(&format!("{BATCH_CHECK}{stamp}\n"));
        }
    }
    out
}

/// The review queue `text` (`review_queue::format_queue`) with each demo's
/// file as it is now on its header line.
pub fn review_with_checks(text: &str) -> String {
    review_with(text, stamp_outside(kept_copies()))
}

/// [`review_with_checks`], asking `stamp` about each demo once.
fn review_with(text: &str, stamp: impl Fn(&Path) -> Option<String>) -> String {
    let Some((header, rows)) = text.split_once('\n') else {
        return text.to_string();
    };
    let mut demos: Vec<&str> = rows.lines().filter_map(|r| r.split('\t').next()).collect();
    demos.sort_unstable();
    demos.dedup();
    let checks: String = demos
        .into_iter()
        .filter_map(|demo| {
            let stamp = stamp(Path::new(demo))?;
            Some(format!("\t{REVIEW_CHECK}={stamp}:{demo}"))
        })
        .collect();
    format!("{header}{checks}\n{rows}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    /// `a.dem` and `b.dem` have a stamp, nothing else does.
    fn stamps(demo: &Path) -> Option<String> {
        match demo.to_str()? {
            "C:/a.dem" => Some("10:-5".to_string()),
            "C:/b.dem" => Some("20:7".to_string()),
            _ => None,
        }
    }

    #[test]
    fn each_demo_of_a_batch_is_followed_by_its_file() {
        let batch = "dodstudio-batch 1\ndemo\tC:/a.dem\ninit\tx\nnext\t5\ndemo\tC:/gone.dem\nnext\t6\ndemo\tC:/b.dem\nend\tdone\n";
        assert_eq!(
            batch_with(batch, stamps),
            "dodstudio-batch 1\ndemo\tC:/a.dem\n//check\t10:-5\ninit\tx\nnext\t5\ndemo\tC:/gone.dem\nnext\t6\ndemo\tC:/b.dem\n//check\t20:7\nend\tdone\n"
        );
    }

    #[test]
    fn a_reviews_header_names_each_demos_file_once() {
        let queue = "dodstudio-review 1\tgap=8\nC:/b.dem\t1\tp\nC:/a.dem\t2\tp\nC:/b.dem\t3\tp\nC:/gone.dem\t4\tp\n";
        let rows = queue.split_once('\n').unwrap().1;
        assert_eq!(
            review_with(queue, stamps),
            format!("dodstudio-review 1\tgap=8\tcheck=10:-5:C:/a.dem\tcheck=20:7:C:/b.dem\n{rows}")
        );
        assert_eq!(review_with("no rows", stamps), "no rows");
    }

    #[test]
    fn a_stamp_changes_with_the_files_size_or_modified_time() {
        let dir = Scratch::new("handed_demo_stamp");
        let demo = dir.join("a.dem");
        std::fs::write(&demo, b"HLDEMO").unwrap();
        let write_time = |seconds: u64| {
            let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(seconds);
            std::fs::File::options()
                .write(true)
                .open(&demo)
                .and_then(|f| f.set_modified(at))
                .unwrap();
        };
        write_time(100);
        assert_eq!(stamp_text(&demo).as_deref(), Some("6:100000000000"));
        write_time(200);
        assert_eq!(stamp_text(&demo).as_deref(), Some("6:200000000000"));
        std::fs::write(&demo, b"HLDEMO, another").unwrap();
        write_time(200);
        assert_eq!(stamp_text(&demo).as_deref(), Some("15:200000000000"));
        assert_eq!(stamp_text(&dir.join("gone.dem")), None);
    }

    #[test]
    fn a_copy_studio_keeps_gets_no_stamp() {
        let dir = Scratch::new("handed_demo_kept");
        let kept = ["trimmed", "converted"].map(|name| dir.join(name));
        let stamp = stamp_outside(kept.clone());
        let write = |folder: &Path| {
            std::fs::create_dir_all(folder.join("key")).unwrap();
            let demo = folder.join("key").join("a.dem");
            std::fs::write(&demo, b"HLDEMO").unwrap();
            demo
        };
        for root in &kept {
            assert_eq!(stamp(&write(root)), None);
        }
        assert!(stamp(&write(&dir.join("demos"))).is_some());
    }

    /// Each side writes or reads these on its own (the hook DLL shares no
    /// crate with Studio).
    #[test]
    fn the_hook_reads_the_same_lines() {
        let source = |file: &str| {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../goldsrc-hooks/src")
                .join(file);
            std::fs::read_to_string(path).unwrap()
        };
        assert!(source("demo_check.rs").contains(&format!(
            "const BATCH_LINE: &str = \"{}\";",
            BATCH_CHECK.escape_default()
        )));
        assert!(
            source("review_queue_file.rs")
                .contains(&format!("const CHECK_KEY: &str = \"{REVIEW_CHECK}\";"))
        );
    }
}
