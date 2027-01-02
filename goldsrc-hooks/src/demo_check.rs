//! Whether a demo is still the file Studio handed over (#1978).
//!
//! Studio checks each demo of a review or a capture batch before it hands the
//! list to the game, but the game opens them one at a time, over hours for a
//! long list. A file saved over in between is another demo: its highlights
//! are elsewhere in it, and one over the engine's entity limit closes the
//! game. So Studio writes each file's [`DemoStamp`] with the list, and the
//! review and the batch ask [`not_playable`] just before each `viewdemo`. A
//! file gone from its folder by then is found there too: `viewdemo` only says
//! so in the console, so the load would be waited for until it is out of time.
//!
//! The stamp is the file's size and modified time, not its contents: this
//! runs on the game's main thread, between two demos. A file replaced by one
//! of the same size and time isn't noticed. The size has to match exactly, the
//! time only as far as a drive keeps it ([`same_time`]).

use std::io::ErrorKind;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// Why a changed demo isn't played. Short: the Review tab shows it after the
/// highlight's player and kills.
pub(crate) const CHANGED: &str = "the file changed after Studio checked it";
/// Why a demo that was deleted, moved or renamed isn't played. As short as
/// [`CHANGED`], for the same line.
pub(crate) const GONE: &str = "the file is no longer there";

/// What the batch file's line with a demo's [`DemoStamp`] starts with. Must
/// match `native::patch::handed_demos::BATCH_CHECK`.
pub(crate) const BATCH_LINE: &str = "//check\t";

const SECOND_NS: u128 = 1_000_000_000;
/// The step FAT32 keeps a modified time in, the coarsest of any drive.
const TIME_STEP_NS: u128 = 2 * SECOND_NS;
/// The step the clocks of two time zones, or of summer and winter, differ by.
const ZONE_STEP_NS: u128 = 15 * 60 * SECOND_NS;
/// More than any two time zones differ by.
const ZONE_MOST_NS: u128 = 27 * 60 * 60 * SECOND_NS;

/// A file's size and modified time. Studio writes it as `<size>:<modified>`
/// (`native::patch::handed_demos::stamp_text`, which must match), the time in
/// nanoseconds since 1970 and negative before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DemoStamp {
    size: u64,
    modified_ns: i128,
}

impl DemoStamp {
    /// Reads Studio's text for one; `None` for anything else.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let (size, modified_ns) = text.trim().split_once(':')?;
        Some(Self {
            size: size.parse().ok()?,
            modified_ns: modified_ns.parse().ok()?,
        })
    }

    /// The one of a file Windows described as `file`; `None` when it doesn't
    /// say when the file was modified.
    fn of(file: &std::fs::Metadata) -> Option<Self> {
        Some(Self {
            size: file.len(),
            modified_ns: since_1970_ns(file.modified().ok()?),
        })
    }
}

/// `at` in nanoseconds since 1970, negative before it: some archive tools
/// leave a file dated 1601.
fn since_1970_ns(at: SystemTime) -> i128 {
    match at.duration_since(UNIX_EPOCH) {
        Ok(after) => after.as_nanos() as i128,
        Err(before) => -(before.duration().as_nanos() as i128),
    }
}

/// Whether two modified times of one path can be one file's: a synced drive
/// may round a file's time once the sync is done, and FAT32 keeps local time,
/// so a change of the PC's clock to summer time or another time zone moves
/// the time of every file on it by whole quarter hours.
fn same_time(a: i128, b: i128) -> bool {
    let apart = a.abs_diff(b);
    let past_a_step = apart % ZONE_STEP_NS;
    apart <= ZONE_MOST_NS && past_a_step.min(ZONE_STEP_NS - past_a_step) <= TIME_STEP_NS
}

/// Why no `viewdemo` is sent for `demo`, a full path: [`GONE`], or
/// [`CHANGED`] when its file is another one than `handed`, Studio's stamp.
/// Only a stamp that can be read and differs says that: with none from an
/// older Studio, or a file Windows says nothing about (no access to it, say),
/// the demo is left to `viewdemo`.
///
/// For a demo in `dod`, `viewdemo` would go on to open a file of the same name
/// in `dod_addon`, `dod_downloads` or `valve`. That is no demo Studio checked,
/// so [`GONE`] holds for it too.
pub(crate) fn not_playable(demo: &str, handed: Option<DemoStamp>) -> Option<&'static str> {
    let demo = Path::new(demo);
    let file = match look_for(
        || std::fs::metadata(demo).map_err(|e| e.kind()),
        || can_be_read(demo.parent()),
    ) {
        Look::There(file) => file,
        Look::Gone => return Some(GONE),
        Look::Unknown => return None,
    };
    let (handed, now) = (handed?, DemoStamp::of(&file)?);
    (handed.size != now.size || !same_time(handed.modified_ns, now.modified_ns)).then_some(CHANGED)
}

/// What a look for a file says.
#[derive(Debug, PartialEq)]
enum Look<F> {
    There(F),
    /// Not in its folder, which is there.
    Gone,
    /// Windows doesn't say: no access, or the drive is away.
    Unknown,
}

/// Looks for a file with `look`. Windows says `NotFound` for a drive or a
/// share that is away as well, which may be back in a moment: waiting for one
/// demo's load then costs that demo, where skipping would cost every demo left
/// on the drive. So the folder is read too, and the file looked for once more
/// after it: the drive can have come back between the two.
fn look_for<F>(
    look: impl Fn() -> Result<F, ErrorKind>,
    folder_can_be_read: impl FnOnce() -> bool,
) -> Look<F> {
    match look() {
        Ok(file) => Look::There(file),
        Err(ErrorKind::NotFound) if folder_can_be_read() => match look() {
            Ok(file) => Look::There(file),
            Err(ErrorKind::NotFound) => Look::Gone,
            Err(_) => Look::Unknown,
        },
        Err(_) => Look::Unknown,
    }
}

fn can_be_read(folder: Option<&Path>) -> bool {
    folder.is_some_and(|f| std::fs::read_dir(f).is_ok())
}

/// Whether `why` is about the demo's file ([`not_playable`]), so nothing in
/// that demo can play.
pub(crate) fn is_about_the_file(why: &str) -> bool {
    [CHANGED, GONE].contains(&why)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stamp_reads_studios_text_and_nothing_else() {
        assert_eq!(
            DemoStamp::parse("52428800:1766620800123456700"),
            Some(DemoStamp {
                size: 52_428_800,
                modified_ns: 1_766_620_800_123_456_700,
            })
        );
        // A file dated 1601.
        let old = DemoStamp::parse("1:-11644473600000000000").unwrap();
        assert_eq!(old.modified_ns, -11_644_473_600_000_000_000);
        for bad in ["", "5", "5:", ":5", "-5:5", "a:b", "5:5:C:/a.dem"] {
            assert_eq!(DemoStamp::parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn only_a_file_that_differs_from_its_stamp_is_a_changed_one() {
        // A file that is there while the test runs, and never written by it.
        let demo = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
        let now = DemoStamp::of(&std::fs::metadata(demo).unwrap()).unwrap();
        assert_eq!(not_playable(demo, Some(now)), None);
        let (another_size, another_time) = (
            DemoStamp {
                size: now.size + 1,
                ..now
            },
            DemoStamp {
                modified_ns: now.modified_ns - 10 * SECOND_NS as i128,
                ..now
            },
        );
        assert_eq!(not_playable(demo, Some(another_size)), Some(CHANGED));
        assert_eq!(not_playable(demo, Some(another_time)), Some(CHANGED));
        // An older Studio's file.
        assert_eq!(not_playable(demo, None), None);
    }

    /// Whether or not Studio said what it was. With its folder away (a drive's
    /// letter gone reads the same) it may only be out of reach for now.
    #[test]
    fn a_file_is_gone_only_when_its_folder_is_there_without_it() {
        for (demo, why) in [
            ("no such demo.dem", Some(GONE)),
            ("no such folder/x.dem", None),
        ] {
            let demo = format!("{}/{demo}", env!("CARGO_MANIFEST_DIR"));
            for handed in [None, DemoStamp::parse("1:1")] {
                assert_eq!(not_playable(&demo, handed), why, "{demo}");
            }
        }
        // Windows says nothing about the file: `viewdemo` may still open it.
        for look in [ErrorKind::PermissionDenied, ErrorKind::TimedOut] {
            assert_eq!(look_for(|| Err::<(), _>(look), || true), Look::Unknown);
        }
        assert!(is_about_the_file(GONE) && is_about_the_file(CHANGED));
        assert!(!is_about_the_file("the demo stopped"));
    }

    /// The drive was away for the first look and is back for the folder's.
    #[test]
    fn a_file_whose_drive_came_back_meanwhile_is_there() {
        let back = std::cell::Cell::new(false);
        let look = || back.get().then_some("file").ok_or(ErrorKind::NotFound);
        let folder = || {
            back.set(true);
            true
        };
        assert_eq!(look_for(look, folder), Look::There("file"));
    }

    #[test]
    fn a_time_the_drive_rounded_or_a_clock_change_moved_is_the_same_files() {
        let second = SECOND_NS as i128;
        let at = 1_766_620_801 * second + 123_456_700;
        let same = [
            at,
            // Cut to milliseconds, to seconds, and to FAT32's two seconds.
            at - 456_700,
            at - 123_456_700,
            at - 123_456_700 - second,
            // Summer time, a half-hour zone, and FAT32's rounding on top.
            at + 3600 * second,
            at - 3600 * second,
            at + 1800 * second - 123_456_700,
        ];
        for time in same {
            assert!(same_time(at, time) && same_time(time, at), "{}", time - at);
        }
        for seconds in [3, -10, 37 * 60, 3600 + 5, 7 * 24 * 3600] {
            assert!(!same_time(at, at + seconds * second), "{seconds} s");
        }
        // A file dated 1601 against one from now.
        assert!(!same_time(-11_644_473_600 * second, at));
    }
}
