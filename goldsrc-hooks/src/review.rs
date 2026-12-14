//! `ds_demo_review`: plays every highlight Studio queued, one after another,
//! and sends what the user makes of each back to Studio (issue #623).
//!
//! ## The flow
//!
//! Studio writes the queue to a file and sends `ds_demo_review start
//! "<file>"` over the game's pipe (#413). For each highlight the review loads
//! its demo with `viewdemo` (unless it is the one already in the player:
//! the one the review loaded, or for the first highlight the demo the player
//! had read when the review started, by the player's own name for it,
//! `demo_player_file`, #1400, or was still loading then, whose load it
//! waits for rather than starting another, #1578),
//! waits for the whole file to be read, seeks to [`LEAD`] seconds before the
//! first kill, and plays at normal speed until [`TAIL`] seconds after the
//! last. There it pauses and waits for an answer: on the game screen, from
//! the answer keys (`review_keys`, #660), or with `ds_ui_review_keys 0` on
//! the DoD Studio window's Review tab, which it opens. The keys answer while
//! the highlight plays too, ending it early (#1141), but not for [`LOCKOUT`]
//! after it starts; X-ray, the speed keys, Stop and E work through it
//! (#1744). Once each seek has landed, `stopsound` ends whatever was
//! still playing from before it ([`hush_once_landed`]).
//!
//! `yes`, `maybe` (#661) or `no` sends the answer -- with the kill range and note from the
//! Review tab's boxes -- to Studio as a `[dod-studio] REVIEW` line on the
//! events pipe (#434), then moves on. `replay` plays the highlight again,
//! `next` and `back` move without answering, `stop` ends the review.
//!
//! The kill range and note can also be set without the menu: E (or `form`)
//! opens a small form over the demo (`review_form`, #1139), whose Enter puts
//! them on the highlight and sends them at once as a `REVIEW_EDIT` line,
//! which sets the row's range and note and leaves its mark. The answer after
//! it carries the same values.
//!
//! ## A slow load (#1994)
//!
//! A demo still loading after [`SLOW_LOAD`] gets a line on the box and the
//! Review tab asking whether it is on a cloud drive (#1993: such a demo
//! loads about 25 times slower in the game). One not read after
//! [`LOAD_TIMEOUT`] ends the review: the load is stopped
//! ([`STOP_LOAD_LINE`]), Studio hears why, and the Review tab says to copy
//! the demo to a local disk. A load that has stopped by itself only fails
//! its highlight, which Next skips.
//!
//! ## The queue file
//!
//! [`QUEUE_HEADER`] on the first line, optionally followed by tab-separated
//! `key=value` options ([`Options`]), then one highlight per line, tab
//! separated: the demo's full path, Studio's key for the row, the player,
//! each kill's time on the demo player's clock (comma separated), the kill
//! range's first and last kill (from 1), the answer already given (`yes`,
//! `maybe`, `no` or `-`), the note, and, for an HLTV demo, the player's
//! number (#822; `-` or missing for a POV demo), and each kill's victim and
//! weapon ([`KILL_SEP`] between kills, [`PART_SEP`] between a kill's two;
//! #1140; missing from an older Studio). The review starts at the
//! first highlight: Studio's Review box decides what the queue holds, so
//! picking up where a review left off is its Unmarked choice. A header's
//! `from=<seconds>` starts it at the first highlight whose first kill is at
//! or after that time instead (#1142's From here); Back still reaches the
//! ones before.
//!
//! ## Starting one from the game
//!
//! With no review running, the Review tab's From the start and From here
//! (`ask start`, `ask here`) ask DoD Studio to review the demo playing
//! (`review_ask`, #1142); Studio sends the queue back as above.
//!
//! ## HLTV demos
//!
//! An HLTV demo's camera follows no one by itself, so a highlight with a
//! player number puts the camera on them in first person (`spec_mode 4` and
//! `ds_spec_target`) once each seek has landed, the way the
//! Highlights tab's Go does: the player may only exist after the seek. For
//! the whole review it holds `ds_spec_lock`'s lock on, so a death
//! before a highlight ends can't move the camera to someone else. The hold
//! adds to the cvar (the lock is on if either asks), never writes it, so a
//! user who keeps the cvar at 1 still has the lock after the review ends.
//! While the hold is on, the viewer's own spectator buttons (a click, jump
//! or duck) do nothing either (`spectator_buttons`, #826), and the demo
//! controls (VCR bar, Load Demo, the Playback / Demos / Highlights tabs) are
//! greyed out (`review_lock`, #826). The console refuses the commands that
//! move the demo or the camera too (#855), all but the review's own lines,
//! which `run` and the seek's follow-up name to the lock first.
//!
//! Commands and [`poll`] both run on the game's main thread.

use lock_recover::lock_or_recover;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use crate::names::console_name;
use crate::review_in_player;
use crate::review_keys::{KeyMode, KillClock, kill_lines};

pub const NAME: &str = console_name!("demo_review");

/// The queue file's first line.
pub(crate) const QUEUE_HEADER: &str = "dodstudio-review 1";

/// Seconds played before a highlight's first kill, and after its last.
pub(crate) const LEAD: f64 = 4.0;
pub(crate) const TAIL: f64 = 2.0;
/// How long a demo may take to load before the review stops the load and
/// ends (#1994). Loads from a local disk take 6-27 s, so this only catches a
/// load that hangs or crawls (a demo on a cloud drive, #1993).
const LOAD_TIMEOUT: Duration = Duration::from_secs(180);
/// How long a load runs before the box and the Review tab say it is slow
/// (#1994), well before [`LOAD_TIMEOUT`] stops it.
const SLOW_LOAD: Duration = Duration::from_secs(60);
/// What the box shows under the header once a load passes [`SLOW_LOAD`]:
/// one line, within the box's 60 characters.
const SLOW_LOAD_STATUS: &str = "Loading slowly: is the demo on a cloud drive?";
/// The `REVIEW_END` reason for a review ended by [`LOAD_TIMEOUT`], followed
/// by the demo's path. Must match `native::review_queue::LOAD_TIMEOUT_REASON`
/// and `studio/src/review_mode.js`'s.
const LOAD_TIMEOUT_REASON: &str = "load_timeout";
/// The idle Review tab's line after [`LOAD_TIMEOUT`] ended a review: one
/// line within the tab's 85 characters.
const LOAD_TIMEOUT_TAB: &str =
    "Review stopped: the demo took over 3 minutes to load. Copy it to a local disk.";
/// Frames after `viewdemo` before the demo player's state counts: until the
/// command runs, the player still holds the previous demo.
const SETTLE_FRAMES: u32 = 30;
/// Frames after which a demo that was never seen loading counts as loaded:
/// a small one can be read between two looks.
const UNSEEN_LOAD_FRAMES: u32 = 300;
/// The longest note sent to Studio, in characters.
const NOTE_MAX: usize = 500;
/// How long the answer keys do nothing once a highlight starts playing
/// (#1141): long enough that a double press on one answer, or a key held a
/// beat long, can't answer the next highlight unseen; short enough that a
/// clip the user already knows is a No can be answered at once.
pub(crate) const LOCKOUT: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    Yes,
    /// Undecided: look again later (#661). Counts as answered, so the next
    /// review passes over it unless Studio queues only Maybe rows.
    Maybe,
    No,
}

impl Verdict {
    pub(crate) fn word(self) -> &'static str {
        match self {
            Verdict::Yes => "yes",
            Verdict::Maybe => "maybe",
            Verdict::No => "no",
        }
    }
}

/// One highlight in the queue.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Highlight {
    /// The demo's full path.
    pub demo: String,
    /// Studio's key for the row; handed back as is.
    pub key: String,
    pub player: String,
    /// Each kill's time on the demo player's clock.
    pub kills: Vec<f64>,
    /// The kill range, from 1.
    pub from: usize,
    pub to: usize,
    pub verdict: Option<Verdict>,
    pub note: String,
    /// HLTV: the player the camera goes on, by number (#822).
    pub spectate: Option<i32>,
    /// Each kill's victim and weapon, one per kill, or none from an older
    /// Studio (#1140).
    pub details: Vec<KillDetail>,
}

/// One kill's victim and weapon, as Studio's Highlight Details lists them.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct KillDetail {
    pub victim: String,
    pub weapon: String,
}

/// Between two kills in the queue's details field, and between a kill's
/// victim and weapon: control characters, which Studio keeps out of every
/// name. Must match `native::review_queue::KILL_SEP` and `PART_SEP`.
pub(crate) const KILL_SEP: char = '\u{1f}';
pub(crate) const PART_SEP: char = '\u{1e}';

/// The details field, or none when it is missing or doesn't hold one entry
/// per kill.
fn parse_details(field: Option<&str>, count: usize) -> Vec<KillDetail> {
    let Some(field) = field.filter(|f| !f.trim().is_empty()) else {
        return Vec::new();
    };
    let details: Vec<KillDetail> = field
        .split(KILL_SEP)
        .map(|kill| {
            let (victim, weapon) = kill.split_once(PART_SEP).unwrap_or((kill, ""));
            KillDetail {
                victim: victim.trim().to_string(),
                weapon: weapon.trim().to_string(),
            }
        })
        .collect();
    if details.len() == count {
        details
    } else {
        Vec::new()
    }
}

impl Highlight {
    /// What runs once the seek has landed: the camera onto the player, in
    /// first person, for an HLTV highlight.
    fn camera_line(&self) -> Option<String> {
        self.spectate
            .map(|n| format!("spec_mode 4; {} {n}", crate::spectator_follow::TARGET_NAME))
    }

    /// Where playback starts and stops.
    fn window(&self) -> (f64, f64) {
        let first = self.kills.first().copied().unwrap_or(0.0);
        let last = self.kills.last().copied().unwrap_or(first);
        ((first - LEAD).max(0.0), last + TAIL)
    }
}

/// How the queue asks the review to play (#665).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Options {
    /// A gap between two kills longer than this many seconds is fast-forwarded;
    /// 0 plays every gap at normal speed.
    pub gap: f64,
    /// The speed a gap plays at.
    pub speed: f32,
    /// Start at the first highlight at or after this demo time (#1142).
    pub from: Option<f64>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            gap: 0.0,
            speed: crate::review_speed::FAST_SPEED,
            from: None,
        }
    }
}

/// The header line's `key=value` options. Unknown keys and bad values are
/// ignored, so an older or newer Studio still gets a review.
fn parse_options<'a>(fields: impl Iterator<Item = &'a str>) -> Options {
    let mut options = Options::default();
    for field in fields {
        match field.trim().split_once('=') {
            Some(("gap", v)) => {
                if let Ok(gap) = v.trim().parse::<f64>()
                    && gap.is_finite()
                {
                    options.gap = gap.clamp(0.0, 600.0);
                }
            }
            Some(("speed", v)) => {
                if let Ok(speed) = v.trim().parse::<f32>()
                    && speed.is_finite()
                {
                    options.speed = speed.clamp(1.0, 16.0);
                }
            }
            Some(("from", v)) => {
                options.from = v
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|from| from.is_finite() && *from >= 0.0);
            }
            _ => {}
        }
    }
    options
}

/// Reads a queue file.
pub(crate) fn parse_queue(text: &str) -> Result<(Vec<Highlight>, Options), String> {
    let mut lines = text.lines();
    let mut header = lines.next().unwrap_or("").split('\t');
    if header.next().map(str::trim) != Some(QUEUE_HEADER) {
        return Err(format!("not a review queue (no \"{QUEUE_HEADER}\" line)"));
    }
    let options = parse_options(header);
    let mut queue = Vec::new();
    for (n, line) in lines.enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.len() < 7 {
            return Err(format!(
                "line {} has {} fields, not 8 or 9",
                n + 2,
                fields.len()
            ));
        }
        let kills = fields[3]
            .split(',')
            .filter(|t| !t.trim().is_empty())
            .map(|t| t.trim().parse::<f64>())
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| format!("line {}: kill times {:?}", n + 2, fields[3]))?;
        if kills.is_empty() {
            return Err(format!("line {}: no kill times", n + 2));
        }
        let count = kills.len();
        let from = fields[4]
            .trim()
            .parse::<usize>()
            .unwrap_or(1)
            .clamp(1, count);
        let to = fields[5]
            .trim()
            .parse::<usize>()
            .unwrap_or(count)
            .clamp(from, count);
        let verdict = match fields[6].trim() {
            "yes" => Some(Verdict::Yes),
            "maybe" => Some(Verdict::Maybe),
            "no" => Some(Verdict::No),
            _ => None,
        };
        queue.push(Highlight {
            demo: fields[0].trim().to_string(),
            key: fields[1].trim().to_string(),
            player: fields[2].trim().to_string(),
            kills,
            from,
            to,
            verdict,
            note: fields
                .get(7)
                .map_or(String::new(), |n| n.trim().to_string()),
            spectate: fields
                .get(8)
                .and_then(|n| n.trim().parse::<i32>().ok())
                .filter(|n| (1..=32).contains(n)),
            details: parse_details(fields.get(9).copied(), count),
        });
    }
    if queue.is_empty() {
        return Err("the queue has no highlights".to_string());
    }
    Ok((queue, options))
}

/// A note as one line Studio can split on tabs.
fn clean_note(note: &str) -> String {
    let flat: String = note
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    flat.trim().chars().take(NOTE_MAX).collect()
}

/// A kill number typed in a box, or `None` when it isn't one of `1..=count`.
fn typed_kill(text: &str, count: usize) -> Option<usize> {
    text.trim()
        .parse::<usize>()
        .ok()
        .filter(|&n| (1..=count).contains(&n))
}

/// The marker Studio reads a kill range and note saved without an answer
/// from (#1139's form): the highlight's mark stays as it is.
fn edit_label(h: &Highlight) -> String {
    format!(
        "REVIEW_EDIT\t{}\t{}\t{}\t{}\t{}",
        h.demo,
        h.key,
        h.from,
        h.to,
        clean_note(&h.note)
    )
}

/// The marker Studio reads an answer from.
fn answer_label(h: &Highlight, verdict: Verdict) -> String {
    format!(
        "REVIEW\t{}\t{}\t{}\t{}\t{}\t{}",
        h.demo,
        h.key,
        verdict.word(),
        h.from,
        h.to,
        clean_note(&h.note)
    )
}

/// The `viewdemo` line for `demo`, a full path, from the game's `dod`
/// folder: `viewdemo` takes a path from there, `..` included. A demo on
/// another drive goes by its full path, `D:/folder/demo.dem`, when
/// `demo_other_drives` can open it (#776, #779).
pub(crate) fn viewdemo_line(dod_dir: &str, demo: &str) -> Result<String, String> {
    viewdemo_line_with(dod_dir, demo, crate::demo_other_drives::ready())
}

/// The longest `viewdemo` argument: the engine copies it into a 256-byte
/// buffer. Studio checks the path without `.dem` against 240
/// (`native::preview_in_place::MAX_DEMO_ARG`); this one has it.
const MAX_DEMO_ARG: usize = 244;

/// [`viewdemo_line`], with `other_drives` whether a full path with a drive
/// letter opens now (`Err` says why not).
fn viewdemo_line_with(
    dod_dir: &str,
    demo: &str,
    other_drives: Result<(), String>,
) -> Result<String, String> {
    let split = |p: &str| -> Vec<String> {
        p.split(['\\', '/'])
            .filter(|s| !s.is_empty() && *s != ".")
            .map(str::to_string)
            .collect()
    };
    let base = split(dod_dir);
    let target = split(demo);
    let same = |a: &String, b: &String| a.eq_ignore_ascii_case(b);
    if base.is_empty() || target.is_empty() {
        return Err(format!("{demo} is not a full path"));
    }
    let path = if same(&base[0], &target[0]) {
        let common = base
            .iter()
            .zip(&target)
            .take_while(|(a, b)| same(a, b))
            .count();
        let mut parts: Vec<String> = vec!["..".to_string(); base.len() - common];
        parts.extend(target[common..].iter().cloned());
        parts.join("/")
    } else {
        let has_letter =
            matches!(target[0].as_bytes(), [letter, b':'] if letter.is_ascii_alphabetic());
        if !has_letter || target.len() < 2 {
            return Err(format!(
                "{demo} is on another drive than the game, and viewdemo opens only demos it can reach from the game's folder or by a drive letter"
            ));
        }
        if let Err(why) = other_drives {
            return Err(format!(
                "{demo} is on another drive than the game, and {why}"
            ));
        }
        target.join("/")
    };
    if path.contains('"') {
        return Err(format!("{demo} has a quote in its path"));
    }
    // `viewdemo` lower-cases the name byte by byte before opening it, which
    // breaks every non-ASCII character (#779, measured on POST).
    if !path.is_ascii() {
        return Err(format!(
            "{demo} has a character viewdemo can't open (letters, digits and punctuation without accents only)"
        ));
    }
    if path.len() > MAX_DEMO_ARG {
        return Err(format!(
            "{demo} has too long a path for viewdemo ({} characters, {MAX_DEMO_ARG} at most)",
            path.len()
        ));
    }
    Ok(format!("viewdemo \"{path}\"\n"))
}

/// The line that stops a `viewdemo` load still reading (#1994): the demo
/// player closes the demo and the game goes back to its menu. A load left
/// running reads on with nothing waiting for it, choppy, until its end.
pub(crate) const STOP_LOAD_LINE: &str = "disconnect\n";

/// What the review is doing.
#[derive(Debug, Clone, PartialEq)]
enum Phase {
    /// `viewdemo` sent; waiting for the demo to be read. `said_slow`: the
    /// console and the log have heard it passed [`SLOW_LOAD`].
    Loading {
        since: Instant,
        frames: u32,
        seen_loading: bool,
        said_slow: bool,
    },
    /// Playing the highlight; pauses at `until` on the world clock. `last` is
    /// the clock a frame ago, to log a jump, and `beat` when the log last
    /// heard where it is. `spans` are the gaps to fast-forward ([`fast_spans`])
    /// and `fast` whether one is playing fast now.
    Playing {
        until: f64,
        last: f64,
        beat: Instant,
        spans: Vec<(f64, f64)>,
        fast: bool,
    },
    /// Paused at the end, for an answer.
    Waiting,
    /// This one could not be played; next and back still work.
    Failed(String),
}

struct Review {
    queue: Vec<Highlight>,
    options: Options,
    at: usize,
    phase: Phase,
    /// The demo in the player, as the review names it: the one it last
    /// loaded, or the one it found read already when it started (#1400).
    loaded: Option<String>,
    /// When the answer keys come on for the highlight playing ([`LOCKOUT`]);
    /// X-ray, the speed keys, Stop and E work before it (#1744).
    keys_from: Instant,
    /// Whether the sound left over from before the highlight's seek has been
    /// stopped ([`hush_once_landed`]).
    hushed: bool,
    /// The speed the speed keys chose for the highlight playing (#1437), which
    /// wins over the fast-forward over gaps until it ends; `None` plays at the
    /// review's own speeds.
    speed: Option<f32>,
    /// Each highlight's demo and place in it (#1583), worked out at the start.
    places: Vec<crate::review_progress::DemoPlace>,
    /// How many highlights have no answer yet: counted at the start and
    /// lowered as answers come, not counted over the queue every frame.
    left: usize,
}

impl Review {
    /// Where the review is now, for the box and the Review tab (#1583).
    fn progress(&self) -> Option<crate::review_progress::Progress> {
        crate::review_progress::Progress::of(&self.places, self.at, self.left)
    }
}

/// How many highlights of `queue` have no answer.
fn unanswered(queue: &[Highlight]) -> usize {
    queue.iter().filter(|h| h.verdict.is_none()).count()
}

static REVIEW: Mutex<Option<Review>> = Mutex::new(None);
/// Bumped whenever the highlight changes or its range or note is set from the
/// console, so the Review tab fills its boxes again.
static GENERATION: AtomicU32 = AtomicU32::new(0);

/// Which highlight the Review tab's boxes belong to. An atomic, not the
/// review itself: the tab is asked for its boxes while an answer holds that.
#[cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "only the 32-bit Review tab calls it")
)]
pub(crate) fn generation() -> u32 {
    GENERATION.load(Ordering::Relaxed)
}

fn lock() -> std::sync::MutexGuard<'static, Option<Review>> {
    lock_or_recover(&REVIEW)
}

/// Whether a review is running.
pub(crate) fn running() -> bool {
    lock().is_some()
}

pub(crate) fn say(line: &str) {
    crate::commands::console_print(&format!("{NAME}: {line}\n"));
    unsafe { crate::debug::report(&format!("review: {line}")) };
}

/// A clock change between two frames bigger than this is logged as a jump.
const JUMP_SECONDS: f64 = 2.0;
/// How often the log hears where a playing highlight is.
const HEARTBEAT: Duration = Duration::from_secs(10);

/// To the hook's log only, not the console.
pub(crate) fn trace(line: &str) {
    unsafe { crate::debug::report(&format!("review: {line}")) };
}

fn run(line: &str) -> bool {
    // The review's own `viewdemo`: not the user's, so the lock lets it run.
    crate::review_lock::let_through(line);
    std::ffi::CString::new(line).is_ok_and(|l| crate::engine::client_cmd(&l))
}

/// What the Review tab shows.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TabView {
    pub generation: u32,
    pub heading: String,
    pub detail: String,
    pub from: usize,
    pub to: usize,
    pub kills: usize,
    pub note: String,
}

/// Where a review starts: the first highlight whose first kill is at or
/// after `from`, or the first when `from` is none. `Err` with the first when
/// every highlight is before it.
fn start_index(queue: &[Highlight], from: Option<f64>) -> Result<usize, usize> {
    let Some(from) = from else { return Ok(0) };
    queue
        .iter()
        .position(|h| h.kills.first().is_some_and(|&t| t >= from))
        .ok_or(0)
}

/// What the Review tab shows now, or `None` with no review running.
pub(crate) fn tab_view() -> Option<TabView> {
    let guard = lock();
    let review = guard.as_ref()?;
    let h = review.queue.get(review.at)?;
    Some(TabView {
        generation: GENERATION.load(Ordering::Relaxed),
        heading: crate::review_progress::tab_heading(&review.progress()?),
        detail: detail(h, &review.phase),
        from: h.from,
        to: h.to,
        kills: h.kills.len(),
        note: h.note.clone(),
    })
}

/// What the kill range and note form shows for the highlight the review is
/// on (#1139), or `None` with no review running.
#[cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "only the 32-bit Review tab calls it")
)]
pub(crate) fn form_view() -> Option<crate::review_form::FormView> {
    let guard = lock();
    let review = guard.as_ref()?;
    let h = review.queue.get(review.at)?;
    Some(crate::review_form::FormView {
        key: h.key.clone(),
        title: crate::review_form::title(h, &review.progress()?),
        from: h.from,
        to: h.to,
        kills: h.kills.len(),
        note: h.note.clone(),
    })
}

/// Puts what the form saved on its highlight and sends it to Studio, which
/// sets the row's kill range and note and leaves its mark (#1139). The answer
/// after it carries the same values. A save for a highlight the review has
/// left is dropped: the form closes when the highlight changes, so only a
/// save racing that change gets here.
fn apply_saved(saved: crate::review_form::Saved) {
    let mut guard = lock();
    let Some(review) = guard.as_mut() else {
        trace("form: saved with no review running, dropped");
        return;
    };
    let at = review.at;
    let h = &mut review.queue[at];
    if h.key != saved.key {
        trace("form: saved for a highlight the review has left, dropped");
        return;
    }
    h.from = saved.from.clamp(1, h.kills.len());
    h.to = saved.to.clamp(h.from, h.kills.len());
    h.note = clean_note(&saved.note);
    GENERATION.fetch_add(1, Ordering::Relaxed);
    crate::events::send(&edit_label(h));
    say(&format!(
        "highlight {} overall: kills {}-{} and the note saved",
        at + 1,
        h.from,
        h.to
    ));
}

fn detail(h: &Highlight, phase: &Phase) -> String {
    let who = if h.player.is_empty() {
        String::new()
    } else {
        format!("{}, ", h.player)
    };
    let kills = match h.kills.len() {
        1 => "1 kill".to_string(),
        n => format!("{n} kills"),
    };
    let answered = match h.verdict {
        Some(v) => format!(" (answered {})", v.word()),
        None => String::new(),
    };
    let what = match phase {
        Phase::Loading { since, .. } if since.elapsed() >= SLOW_LOAD => {
            "loading the demo slowly: is it on a cloud drive? A local copy loads fast.".to_string()
        }
        Phase::Loading { .. } => "loading the demo...".to_string(),
        Phase::Playing { .. } => "playing...".to_string(),
        Phase::Waiting => "Yes, Maybe or No?".to_string(),
        Phase::Failed(why) => format!("can't play this one: {why}"),
    };
    format!("{who}{kills}{answered} -- {what}")
}

/// Starts playing the current highlight from its start.
fn play(review: &mut Review) {
    let h = &review.queue[review.at];
    let (from, until) = h.window();
    let spans = crate::review_speed::fast_spans(&h.kills, review.options.gap);
    let started = crate::demo_seek::seek_to_seconds_then(from, h.camera_line()).and_then(|seek| {
        crate::demo_seek::set_time_scale(1.0)?;
        crate::demo_seek::set_paused(false)?;
        Ok(seek)
    });
    match started {
        Ok(seek) => {
            let now = crate::demo_seek::clock().map_or(-1.0, |c| c.now);
            trace(&format!(
                "highlight {} of {} overall: playing {from:.1}..{until:.1} s, clock {now:.1} after the seek ({seek}){}",
                review.at + 1,
                review.queue.len(),
                crate::review_speed::describe_spans(&spans, review.options.speed)
            ));
            review.phase = Phase::Playing {
                until,
                last: now,
                beat: Instant::now(),
                spans,
                fast: false,
            };
            review.keys_from = Instant::now() + LOCKOUT;
            review.hushed = false;
            review.speed = None;
            // Out of the way while it plays: the window and the menu.
            crate::studio_panel::close_for_playback();
        }
        Err(why) => fail(review, why),
    }
}

fn fail(review: &mut Review, why: String) {
    say(&format!(
        "highlight {} of {} overall: {why} -- {NAME} next skips it",
        review.at + 1,
        review.queue.len()
    ));
    review.phase = Phase::Failed(why);
    open_tab();
}

fn open_tab() {
    run(&format!("{} review\n", crate::studio_panel::NAME));
}

/// Why a highlight can't play in a demo that ends at `end`, the demo
/// player's last read frame: its last kill is later. A damaged demo, or one
/// whose load stopped at a map restart, ends early.
fn ends_too_soon(end: f64, kills: &[f64]) -> Option<String> {
    let last = kills.last().copied().unwrap_or(0.0);
    (end < last)
        .then(|| format!("the demo ends at {end:.0} s, before the last kill at {last:.0} s"))
}

/// Moves to highlight `at` and starts it: loads its demo, or plays it at
/// once when that demo is the one in the player.
fn go_to(review: &mut Review, at: usize) {
    review.at = at;
    GENERATION.fetch_add(1, Ordering::Relaxed);
    let demo = review.queue[at].demo.clone();
    let read = crate::demo_seek::clock().filter(|c| c.active && !c.loading);
    if review.loaded.as_deref() == Some(demo.as_str())
        && let Some(clock) = read
    {
        match ends_too_soon(clock.end, &review.queue[at].kills) {
            Some(why) => fail(review, why),
            None => play(review),
        }
        return;
    }
    let dod = crate::texture_hires::game_dir();
    match viewdemo_line(&dod.to_string_lossy(), &demo) {
        Ok(line) if run(&line) => {
            review.loaded = Some(demo);
            review.phase = Phase::Loading {
                since: Instant::now(),
                frames: 0,
                seen_loading: false,
                said_slow: false,
            };
        }
        Ok(_) => fail(
            review,
            "the engine's command buffer is not available".into(),
        ),
        Err(why) => fail(review, why),
    }
}

/// Whether a playing highlight is at another speed than normal: in a
/// fast-forwarded gap (#665) or at the speed keys' speed (#1437).
fn sped(review: &Review) -> bool {
    matches!(review.phase, Phase::Playing { fast: true, .. }) || review.speed.is_some()
}

/// Moves on from the current highlight, or ends the review after the last.
fn advance(guard: &mut Option<Review>) {
    let Some(review) = guard.as_mut() else { return };
    if review.at + 1 < review.queue.len() {
        let next = review.at + 1;
        go_to(review, next);
    } else {
        let answered = review.queue.iter().filter(|h| h.verdict.is_some()).count();
        let total = review.queue.len();
        say(&format!(
            "that was the last highlight -- {answered} of {total} answered"
        ));
        // Answered mid-highlight (#1141): the demo plays on at normal speed.
        if sped(review) {
            let _ = crate::demo_seek::set_time_scale(1.0);
        }
        crate::events::send("REVIEW_END\tdone");
        *guard = None;
        crate::spectator_follow::hold_for_review(false);
        GENERATION.fetch_add(1, Ordering::Relaxed);
        open_tab();
    }
}

/// Runs every frame: an answer key pressed since the last frame, the
/// review's own step, then what the on-screen panel shows (#660).
pub fn poll() {
    // A key let go while the menu or a load had the keyboard (#1320).
    crate::review_keys::forget_released();
    if let Some(action) = crate::review_keys::take_pending() {
        key_action(action);
    }
    if let Some(saved) = crate::review_form::take_saved() {
        apply_saved(saved);
    }
    crate::review_ask::poll_waiting_ask();
    let mut guard = lock();
    step(&mut guard);
    let (panel, mode) = match guard.as_ref() {
        Some(review) => {
            let clock = crate::demo_seek::clock().filter(|c| c.active);
            panel_view(
                review,
                Instant::now(),
                clock.map(|c| c.now),
                clock.map_or(1.0, |c| c.time_scale),
            )
        }
        None => (None, KeyMode::Off),
    };
    drop(guard);
    crate::review_keys::publish(panel, mode);
    watch_menu(mode);
}

/// What the answer keys do in the review as it stands at `now`, with
/// `ds_ui_review_keys` at `keys_on`: taken from the moment a highlight loads,
/// X-ray, speed, Stop and E acting once it plays (#1744) and the rest once
/// [`LOCKOUT`] has passed since it started playing (#1141).
fn key_mode(review: &Review, keys_on: bool, now: Instant) -> KeyMode {
    if !keys_on {
        return KeyMode::Off;
    }
    match review.phase {
        Phase::Loading { .. } => KeyMode::Locked,
        Phase::Playing { .. } | Phase::Waiting if now < review.keys_from => KeyMode::Lockout,
        Phase::Playing { .. } | Phase::Waiting => KeyMode::Live,
        // The Review tab is open for why this one failed.
        Phase::Failed(_) => KeyMode::Off,
    }
}

/// The keys while the kill range and note form shows (#1139): taken but
/// doing nothing, should one reach the game past the form's boxes, which
/// keep every key they're typed in.
fn under_form(mode: KeyMode, form_shown: bool) -> KeyMode {
    if form_shown && matches!(mode, KeyMode::Live | KeyMode::Lockout) {
        KeyMode::Locked
    } else {
        mode
    }
}

/// What the on-screen panel shows for the review as it stands at `now`,
/// with the demo player's clock at `clock` and its speed at `speed`, and
/// what the answer keys do.
fn panel_view(
    review: &Review,
    now: Instant,
    clock: Option<f64>,
    speed: f32,
) -> (Option<crate::review_keys::Panel>, KeyMode) {
    let keys = crate::review_keys::KEYS.on();
    let info = crate::review_keys::INFO.on();
    let Some(_) = review.queue.get(review.at) else {
        return (None, KeyMode::Off);
    };
    let mode = under_form(key_mode(review, keys, now), crate::review_form::is_shown());
    let h = &review.queue[review.at];
    // The clock beside the kills' times, so the next kill's says how soon;
    // none while the demo loads.
    let panel = |clock: Option<f64>, status: &str| crate::review_keys::Panel {
        header: review
            .progress()
            .map(|p| crate::review_header::header(h, &p, clock, speed))
            .unwrap_or_default(),
        status: status.to_string(),
        keys,
        mode,
        can_go_back: review.at > 0,
        kills: Vec::new(),
        xray: crate::spec_xray::XRAY.on(),
        playing: matches!(review.phase, Phase::Playing { .. }),
    };
    let shown = match review.phase {
        // With the keys off, the Review tab is open for the answer.
        Phase::Waiting => keys.then(|| crate::review_keys::Panel {
            kills: kill_lines(h, KillClock::Ended),
            ..panel(clock, "")
        }),
        // The Review tab is open for why this one failed.
        Phase::Failed(_) => None,
        Phase::Loading { since, .. } if now.saturating_duration_since(since) >= SLOW_LOAD => {
            info.then(|| panel(None, SLOW_LOAD_STATUS))
        }
        Phase::Loading { .. } => info.then(|| panel(None, "Loading the demo...")),
        Phase::Playing { .. } => info.then(|| crate::review_keys::Panel {
            kills: kill_lines(h, clock.map_or(KillClock::Unknown, KillClock::At)),
            ..panel(clock, "")
        }),
    };
    (shown, mode)
}

/// Whether a key's `action` still acts in `review` at `now`: the key may have
/// come in after the Review tab's buttons moved the review on, or be an
/// answer key pressed in the lockout after the next highlight started
/// (#1744).
fn key_acts(
    review: Option<&Review>,
    keys_on: bool,
    form_shown: bool,
    now: Instant,
    action: crate::review_keys::Action,
) -> bool {
    review.is_some_and(|r| under_form(key_mode(r, keys_on, now), form_shown).acts(action))
}

/// What an answer key asks for, if it still acts ([`key_acts`]).
fn key_action(action: crate::review_keys::Action) {
    use crate::review_keys::Action;
    let acts = key_acts(
        lock().as_ref(),
        crate::review_keys::KEYS.on(),
        crate::review_form::is_shown(),
        Instant::now(),
        action,
    );
    if !acts {
        return;
    }
    trace(&format!("key: {action:?}"));
    match action {
        Action::Form => crate::review_form::request_open(),
        Action::Yes => answer(Verdict::Yes),
        Action::Maybe => answer(Verdict::Maybe),
        Action::No => answer(Verdict::No),
        Action::Replay => replay(),
        Action::Back => back(),
        Action::Next => next(),
        Action::Stop => stop(),
        Action::Xray => {
            if !crate::spec_xray::toggle() {
                trace("X-ray: the engine's command buffer is not available");
            }
        }
        // Greyed on the box at a highlight's end: a press then goes only to
        // the log, not the console.
        Action::Faster => change_speed(true, trace),
        Action::Slower => change_speed(false, trace),
    }
}

/// Up or Down (#1437), or `faster` / `slower`: plays the highlight one step
/// faster or slower (`review_speed`), from the speed it plays at now, until
/// it ends. Only while it plays: at its end it is paused, and the next one
/// starts at normal speed. `refuse` tells why it does nothing: the console
/// for a typed command, only the log for a key.
fn change_speed(faster: bool, refuse: fn(&str)) {
    let mut guard = lock();
    let Some(review) = guard.as_mut() else {
        refuse("no review running");
        return;
    };
    let playing = matches!(review.phase, Phase::Playing { .. });
    match crate::review_speed::change(faster, playing, &mut review.speed) {
        Ok(line) => trace(&format!("highlight {} overall: {line}", review.at + 1)),
        Err(why) => refuse(&why),
    }
}

/// Whether the menu was up last frame, for [`menu_opens_tab`].
static MENU_WAS_UP: AtomicBool = AtomicBool::new(false);

/// Whether the menu just came up by itself, ESC's doing: up now and not a
/// frame ago, with neither our window nor the console window in it.
fn menu_opens_tab(was_up: bool, (menu, window, console): (bool, bool, bool)) -> bool {
    menu && !was_up && !window && !console
}

/// While the answer keys are the review's, ESC's menu comes up with the
/// Review tab in it, for the kill range and the note (#660): the box says
/// so whenever it lists the keys, while a highlight plays too (#1141).
fn watch_menu(mode: KeyMode) {
    let Some(state) = crate::studio_panel::menu_state() else {
        return;
    };
    let was_up = MENU_WAS_UP.swap(state.0, Ordering::Relaxed);
    // The form's Esc brings the menu up too; the form puts it away (#1139).
    if mode != KeyMode::Off
        && menu_opens_tab(was_up, state)
        && !crate::review_form::menu_is_from_esc()
    {
        trace("the menu came up during a highlight: opening the Review tab");
        open_tab();
    }
}

/// Stops every sound once a highlight's seek has landed: a sound from before
/// the seek (the last round's win music, a stepped seek's gunfire) would
/// otherwise play on over the clip. Once per highlight played, so the clip's
/// own sounds are left alone. `stopsound` also ends the map's looping
/// ambience until the next demo load, which a review can do without.
fn hush_once_landed(review: &mut Review) {
    if review.hushed
        || !matches!(review.phase, Phase::Playing { .. })
        || crate::demo_seek::seeking()
    {
        return;
    }
    review.hushed = true;
    if !run("stopsound\n") {
        trace("stopsound: the engine's command buffer is not available");
    }
}

/// Where a load the review waits for is, `frames` after it began.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LoadNow {
    Waiting,
    /// Read to its end: the highlight can play.
    Read,
    /// Seen loading, and now neither loading nor holding a demo: the load
    /// stopped (a map that failed to load, a `disconnect`).
    Stopped,
    /// Not read after [`LOAD_TIMEOUT`], however far it got: the review stops
    /// it and ends (#1994).
    TimedOut,
}

/// [`LoadNow`] from the demo player's `clock`, `waited` after the load began,
/// after [`SETTLE_FRAMES`]: before that the player may still show the
/// previous demo.
fn load_now(
    frames: u32,
    seen_loading: bool,
    waited: Duration,
    clock: Option<&crate::demo_seek::Clock>,
) -> LoadNow {
    let now = if frames < SETTLE_FRAMES {
        LoadNow::Waiting
    } else {
        match clock {
            Some(c) if c.loading => LoadNow::Waiting,
            Some(c) if c.active && (seen_loading || frames >= UNSEEN_LOAD_FRAMES) => LoadNow::Read,
            Some(c) if c.active => LoadNow::Waiting,
            _ if seen_loading => LoadNow::Stopped,
            _ => LoadNow::Waiting,
        }
    };
    // A load that has ended, read or stopped, is that; only one still going
    // runs out of time.
    if now == LoadNow::Waiting && waited > LOAD_TIMEOUT {
        LoadNow::TimedOut
    } else {
        now
    }
}

/// The review's step for a frame while its demo loads: plays the highlight
/// once the demo is read, fails it when the load stopped, and stops the
/// load and the review when it has run out of time (#1994).
fn step_loading(guard: &mut Option<Review>) {
    let Some(review) = guard.as_mut() else { return };
    let Phase::Loading {
        since,
        frames,
        seen_loading,
        said_slow,
    } = review.phase
    else {
        return;
    };
    let frames = frames + 1;
    let clock = crate::demo_seek::clock();
    let seen_loading = seen_loading || clock.is_some_and(|c| c.loading);
    let waited = since.elapsed();
    match load_now(frames, seen_loading, waited, clock.as_ref()) {
        LoadNow::Read => {}
        LoadNow::Waiting => {
            let said_slow = said_slow || say_slow_load(review, waited);
            review.phase = Phase::Loading {
                since,
                frames,
                seen_loading,
                said_slow,
            };
            return;
        }
        // As the in-game ask does (`review_ask::wait_step`): no
        // three-minute wait for a load that has ended (#1578).
        LoadNow::Stopped => {
            fail(review, "the demo stopped loading".into());
            return;
        }
        LoadNow::TimedOut => {
            stop_slow_load(guard);
            return;
        }
    }
    let end = clock.map_or(0.0, |c| c.end);
    if let Some(why) = ends_too_soon(end, &review.queue[review.at].kills) {
        fail(review, why);
        return;
    }
    play(review);
}

/// Says once, to the console and the log, that the review's load has passed
/// [`SLOW_LOAD`]; the box and the Review tab say it while it lasts. Whether
/// it said it.
fn say_slow_load(review: &Review, waited: Duration) -> bool {
    if waited < SLOW_LOAD {
        return false;
    }
    say(&format!(
        "highlight {} of {} overall: {} has been loading for over a minute; a demo on a cloud drive loads slowly in the game, a local copy fast",
        review.at + 1,
        review.queue.len(),
        review.queue[review.at].demo
    ));
    true
}

/// Ends the review whose demo has not loaded in [`LOAD_TIMEOUT`] (#1994):
/// stops the load, which would otherwise read on, choppy, with nothing
/// waiting for it; tells Studio (`REVIEW_END`, [`LOAD_TIMEOUT_REASON`] and
/// the demo); and opens the Review tab, which says why and what helps.
/// Answers given so far are in Studio already.
fn stop_slow_load(guard: &mut Option<Review>) {
    let Some(review) = guard.take() else { return };
    let demo = &review.queue[review.at].demo;
    say(&format!(
        "highlight {} of {} overall: {demo} did not load in three minutes -- stopped loading it and ended the review. Copy the demo to a local disk and review again.",
        review.at + 1,
        review.queue.len()
    ));
    if !run(STOP_LOAD_LINE) {
        trace("disconnect: the engine's command buffer is not available");
    }
    crate::events::send(&format!("REVIEW_END\t{LOAD_TIMEOUT_REASON}\t{demo}"));
    crate::spectator_follow::hold_for_review(false);
    GENERATION.fetch_add(1, Ordering::Relaxed);
    crate::review_ask::review_ended(LOAD_TIMEOUT_TAB);
    open_tab();
}

/// The review's step for this frame.
fn step(guard: &mut Option<Review>) {
    let Some(review) = guard.as_mut() else { return };
    // A stepped seek still landing: the clip hasn't started for the eye, so
    // neither has the lockout (#1141).
    if matches!(review.phase, Phase::Playing { .. }) && crate::demo_seek::seeking() {
        review.keys_from = Instant::now() + LOCKOUT;
    }
    hush_once_landed(review);
    match review.phase.clone() {
        Phase::Loading { .. } => step_loading(guard),
        Phase::Playing {
            until,
            last,
            beat,
            spans,
            fast,
        } => match crate::demo_seek::clock() {
            Some(c) if c.active && c.now < until => {
                // Into or out of a gap between kills (#665), unless the speed
                // keys chose a speed for this highlight (#1437).
                let want_fast = spans.iter().any(|&(s, e)| c.now >= s && c.now < e);
                let fast = if review.speed.is_none() && want_fast != fast {
                    let speed = if want_fast { review.options.speed } else { 1.0 };
                    match crate::demo_seek::set_time_scale(speed) {
                        Ok(()) => {
                            trace(&format!(
                                "highlight {} overall: clock {:.1}, speed {speed}",
                                review.at + 1,
                                c.now
                            ));
                            want_fast
                        }
                        Err(why) => {
                            trace(&format!(
                                "highlight {} overall: speed {speed}: {why}",
                                review.at + 1
                            ));
                            fast
                        }
                    }
                } else {
                    fast
                };
                // A jump the review didn't make (#663's first ESC).
                if (c.now - last).abs() > JUMP_SECONDS {
                    trace(&format!(
                        "highlight {} overall: the clock jumped from {last:.1} to {:.1} s (playing until {until:.1})",
                        review.at + 1,
                        c.now
                    ));
                }
                // Where a long highlight is, so a stop that never comes shows.
                let beat = if beat.elapsed() >= HEARTBEAT {
                    trace(&format!(
                        "highlight {} overall: clock {:.1}, playing until {until:.1}{}",
                        review.at + 1,
                        c.now,
                        if c.paused { ", paused" } else { "" }
                    ));
                    Instant::now()
                } else {
                    beat
                };
                review.phase = Phase::Playing {
                    until,
                    last: c.now,
                    beat,
                    spans,
                    fast,
                };
            }
            Some(c) if c.active => {
                trace(&format!(
                    "highlight {} overall: clock {:.1} reached {until:.1} s, waiting for an answer",
                    review.at + 1,
                    c.now
                ));
                if fast || review.speed.is_some() {
                    let _ = crate::demo_seek::set_time_scale(1.0);
                }
                review.speed = None;
                let _ = crate::demo_seek::set_paused(true);
                review.phase = Phase::Waiting;
                // With the answer keys on, the panel on screen asks instead
                // (#660); ESC still opens the tab.
                if !crate::review_keys::KEYS.on() {
                    open_tab();
                }
            }
            _ => fail(review, "the demo stopped".into()),
        },
        Phase::Waiting | Phase::Failed(_) => {}
    }
}

/// The kill range and note to answer with: the Review tab's boxes when it
/// has them, else what the highlight holds.
fn take_inputs(h: &mut Highlight) {
    let Some((from, to, note)) = crate::studio_panel::review_inputs() else {
        return;
    };
    let count = h.kills.len();
    let from = typed_kill(&from, count).unwrap_or(h.from);
    let to = typed_kill(&to, count).unwrap_or(h.to);
    (h.from, h.to) = (from.min(to), from.max(to));
    h.note = clean_note(&note);
}

/// Puts `verdict` on the current highlight, keeping the count left to
/// answer right: a second answer to one highlight doesn't lower it again.
fn set_verdict(review: &mut Review, verdict: Verdict) {
    let h = &mut review.queue[review.at];
    if h.verdict.is_none() {
        review.left = review.left.saturating_sub(1);
    }
    h.verdict = Some(verdict);
}

fn answer(verdict: Verdict) {
    let mut guard = lock();
    let Some(review) = guard.as_mut() else {
        say("no review running");
        return;
    };
    let at = review.at;
    take_inputs(&mut review.queue[at]);
    set_verdict(review, verdict);
    let h = &review.queue[at];
    let label = answer_label(h, verdict);
    say(&format!(
        "highlight {} overall {}: kills {}-{}",
        at + 1,
        verdict.word(),
        h.from,
        h.to
    ));
    crate::events::send(&label);
    advance(&mut guard);
}

/// Everything after the subcommand, joined.
fn rest_of_line(from: i32) -> String {
    let Some(engfuncs) = crate::engine::engfuncs() else {
        return String::new();
    };
    let mut words = Vec::new();
    // Safety: the engine's own argument accessors, during a command.
    unsafe {
        for i in from..(engfuncs.cmd_argc)() {
            let raw = (engfuncs.cmd_argv)(i);
            if !raw.is_null() {
                words.push(
                    std::ffi::CStr::from_ptr(raw as *const std::ffi::c_char)
                        .to_string_lossy()
                        .into_owned(),
                );
            }
        }
    }
    words.join(" ")
}

fn replay() {
    let mut guard = lock();
    match guard.as_mut() {
        Some(review) if review.loaded.is_some() => {
            let at = review.at;
            if matches!(review.phase, Phase::Loading { .. }) {
                say("still loading the demo");
            } else {
                go_to(review, at);
            }
        }
        Some(_) => say("nothing to replay yet"),
        None => say("no review running"),
    }
}

fn back() {
    let mut guard = lock();
    match guard.as_mut() {
        Some(review) if review.at > 0 => {
            let at = review.at - 1;
            go_to(review, at);
        }
        Some(_) => say("this is the first highlight"),
        None => say("no review running"),
    }
}

/// The next highlight without answering this one.
fn next() {
    let mut guard = lock();
    if guard.is_none() {
        say("no review running");
    }
    advance(&mut guard);
}

/// Ends the review; every answer so far is already in Studio.
fn stop() {
    if let Some(review) = lock().take() {
        // Stopped inside a gap or at a chosen speed: the demo plays on at
        // normal speed.
        if sped(&review) {
            let _ = crate::demo_seek::set_time_scale(1.0);
        }
        crate::events::send("REVIEW_END\tstopped");
        crate::spectator_follow::hold_for_review(false);
        GENERATION.fetch_add(1, Ordering::Relaxed);
        // S works while the highlight's seek still lands (#1744). It lands
        // (cut half way, the clock sits between frames with the keys the
        // steps pressed still down), but `stopsound` replaces its camera
        // line, as the review's own hush would have run after it.
        let landing = matches!(review.phase, Phase::Playing { .. })
            && crate::demo_seek::replace_follow_up("stopsound");
        say(&stopped_line(landing.then_some(review.at + 1)));
    } else {
        say("no review running");
    }
}

/// The console's line for a stop, with the highlight whose seek still
/// lands, if one does.
fn stopped_line(landing: Option<usize>) -> String {
    match landing {
        Some(n) => format!("stopped; the jump to highlight {n} still lands, without its camera"),
        None => "stopped".into(),
    }
}

const USAGE: &str = "start \"<queue file>\" | ask start | ask here | yes | maybe | no | replay | next | back | form | faster | slower | range <from> <to> | note <text> | stop";

/// `form`: the kill range and note form, as E opens it (#1139), for a bind
/// or a test that can't press keys.
fn open_form() {
    if lock().is_some() {
        crate::review_form::request_open();
    } else {
        say("no review running");
    }
}

/// `ds_demo_review <what>`.
pub unsafe extern "C" fn command() {
    let sub = rest_of_line(1);
    let mut words = sub.split_whitespace();
    let what = words.next().unwrap_or("").to_ascii_lowercase();
    match what.as_str() {
        "" => {
            let line = match tab_view() {
                Some(v) => format!("{} -- {}", v.heading, v.detail),
                None => format!("{} {NAME} {USAGE}", crate::review_ask::IDLE_HEADING),
            };
            say(&line);
        }
        "start" => start(rest_of_line(2).trim().trim_matches('"')),
        "ask" => crate::review_ask::ask_command(&words.next().unwrap_or("").to_ascii_lowercase()),
        "yes" => answer(Verdict::Yes),
        "maybe" => answer(Verdict::Maybe),
        "no" => answer(Verdict::No),
        "replay" => replay(),
        "next" => next(),
        "back" => back(),
        "form" => open_form(),
        "faster" => change_speed(true, say),
        "slower" => change_speed(false, say),
        "range" => {
            let mut guard = lock();
            let Some(review) = guard.as_mut() else {
                say("no review running");
                return;
            };
            let at = review.at;
            let h = &mut review.queue[at];
            let count = h.kills.len();
            let from = words.next().and_then(|w| typed_kill(w, count));
            let to = words.next().and_then(|w| typed_kill(w, count));
            match (from, to) {
                (Some(a), Some(b)) => {
                    (h.from, h.to) = (a.min(b), a.max(b));
                    GENERATION.fetch_add(1, Ordering::Relaxed);
                    say(&format!("kills {}-{} of {count}", h.from, h.to));
                }
                _ => say(&format!(
                    "usage: {NAME} range <from> <to>, each 1 to {count}"
                )),
            }
        }
        "note" => {
            let mut guard = lock();
            let Some(review) = guard.as_mut() else {
                say("no review running");
                return;
            };
            let at = review.at;
            review.queue[at].note = clean_note(&rest_of_line(2));
            GENERATION.fetch_add(1, Ordering::Relaxed);
        }
        "stop" => stop(),
        other => say(&format!("unknown \"{other}\" -- {NAME} {USAGE}")),
    }
}

fn start(path: &str) {
    if path.is_empty() {
        say(&format!("usage: {NAME} start \"<queue file>\""));
        return;
    }
    // A request from the Review tab ends here, started or not: a queue that
    // fails to read must not leave the tab waiting for it (#1142).
    crate::review_ask::review_started();
    let queue = match std::fs::read_to_string(path)
        .map_err(|e| format!("could not read {path}: {e}"))
        .and_then(|text| parse_queue(&text))
    {
        Ok(parsed) => parsed,
        Err(why) => {
            say(&why);
            crate::events::send(&format!("REVIEW_END\tfailed: {}", clean_note(&why)));
            return;
        }
    };
    let (queue, options) = queue;
    let at = match start_index(&queue, options.from) {
        Ok(at) => at,
        Err(first) => {
            say("no highlight after where the demo was: starting from the first");
            first
        }
    };
    say(&format!("{} highlight(s)", queue.len()));
    crate::events::send(&format!("REVIEW_START\t{}", queue.len()));
    // Held for the whole review: it only matters on an HLTV highlight, and
    // it adds to the cvar rather than changing it (see the module docs).
    crate::spectator_follow::hold_for_review(true);
    // The demo the game has read already is played from where it is, not
    // loaded again (#1400): From the start seeks back, From here forward.
    // One it is still loading is waited for, then seeked in (#1578).
    let demo = queue[at].demo.clone();
    let held = review_in_player::demo_in_player()
        .and_then(|in_player| review_in_player::reuse_demo(&demo, in_player));
    trace(&match &held {
        Ok(review_in_player::InPlayer::Read(_)) => {
            format!("{demo} is in the player already: seeking, not loading it again")
        }
        Ok(review_in_player::InPlayer::Loading(_)) => format!(
            "{demo} is loading in the player already: waiting for that load, not starting another"
        ),
        Err(why) => format!("loading {demo}: {why}"),
    });
    let mut guard = lock();
    let places = crate::review_progress::demo_places(&queue);
    let review = guard.insert(Review {
        places,
        left: unanswered(&queue),
        queue,
        options,
        at,
        phase: Phase::Waiting,
        loaded: held.is_ok().then_some(demo),
        keys_from: Instant::now(),
        hushed: false,
        speed: None,
    });
    match held {
        Ok(review_in_player::InPlayer::Loading(_)) => wait_for_load_in_progress(review),
        _ => go_to(review, at),
    }
}

/// Why a seek waiting for the demo's load is dropped when a review takes
/// that load over.
const TOOK_OVER_LOAD: &str = "a review took over the demo's load";

/// Starts the review's current highlight on the load already running in
/// the player (#1578): the Loading phase as if the review had sent that
/// `viewdemo`, past the frames a fresh one needs to reach the player.
fn wait_for_load_in_progress(review: &mut Review) {
    GENERATION.fetch_add(1, Ordering::Relaxed);
    // A seek queued with the user's `viewdemo` would fire on the review's
    // demo when the load ends; the review's own `viewdemo` used to drop it.
    crate::demo_seek::cancel_queued(TOOK_OVER_LOAD);
    review.phase = Phase::Loading {
        since: Instant::now(),
        frames: SETTLE_FRAMES,
        seen_loading: true,
        said_slow: false,
    };
}

#[cfg(test)]
#[path = "review_tests.rs"]
mod tests;
