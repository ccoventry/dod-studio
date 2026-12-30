//! Look-ahead (issue #1154): what the watched player is about to do, read
//! out of the demo file before playback gets there.
//!
//! An HLTV demo shows some changes late against the player's own view. The
//! clearest is a crouch: POV eases the camera down over 0.4 s from the key,
//! and the server flips the hull, the first thing an HLTV demo shows, only
//! when that ease ends. The game holds nothing newer than the snapshot it
//! last read (it draws 0.1 s behind that, `ex_interp`, but the hull flip is
//! already in the newest snapshot when it arrives), so the only way to start
//! the camera's ease with POV's is to know the flip is coming. The other
//! user is the sprint let-go in a fall off an edge (#704): the body leaving
//! `sprint_*` says the key was let go, and the file says it first. The third
//! is a prone player's pitch while he moves (#1892): the server sends it as
//! 0 until he stops, and the file says what it will be then.
//!
//! So when an HLTV demo plays with `ds_spec_match_pov` on, a thread of its
//! own at below-normal priority reads the `.dem` at each play of it
//! ([`timeline::read`], about 1 s for a 40 MB half, holding about 1 MB of the
//! file at a time) and publishes a [`Timeline`] of 111-192 KB. A POV demo
//! played with `ds_view_hide_screen_shake` on is read the same way, for the
//! recorder's own views ([`recorded`], `crate::stair_smoothing`, #1745):
//! 0.24-0.64 s and about 4-6 MB a demo (38 demos, measured in a 64-bit build;
//! the game's 32-bit thread is slower). `anim_fix` asks who made the demo
//! playing as HLTV ([`recording`], #1755): a POV demo forced to HLTV keeps its
//! recorder's own weapon animations. Until it answers, and for any demo it
//! can't read, everything works as without it. The engine thread only ever
//! looks the answer up: [`timeline`] costs an atomic load a frame, a
//! non-blocking `try_read` the one frame a new timeline lands, and a read of
//! the demo player's clock every [`OFFSET_SECONDS`] (about 1 µs a frame in
//! all, measured on PRE and POST).
//!
//! ## Two clocks
//!
//! The timeline is on `svc_time`, the server clock the file carries and the
//! demo player's world clock (what `ds_demo_seek_to` takes). The game's own
//! clock, `ref_params_s::time`, and with it every entity state's `msg_time`,
//! is not: under `viewdemo` it runs on from the load and a seek doesn't move
//! it (measured on PRE: `msg_time` 49.93 against a world clock near 1064).
//! So the lookup goes through the difference between the two, read off the
//! demo player ([`crate::demo_seek::clock`]) every [`OFFSET_SECONDS`]: a seek
//! leaves it stale for at most that long, and the crouch ease lets go of a
//! looked-ahead flip the file stops promising (`spectator_eye::crouch`).

pub(crate) mod frames;
pub mod timeline;

use lock_recover::write_or_recover;
use std::cell::RefCell;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

pub use timeline::{Recording, Timeline};

/// Bumped each time a timeline is published.
static GENERATION: AtomicU64 = AtomicU64::new(0);
/// The newest timeline and the read it came from. Written by the reading
/// thread; read by the engine thread with `try_read` only.
static PUBLISHED: RwLock<Option<Published>> = RwLock::new(None);

/// A timeline, the demo it is for, and the read (its ticket) that made it:
/// one ticket is one play of one demo.
#[derive(Clone)]
struct Published {
    demo: String,
    ticket: u64,
    timeline: Arc<Timeline>,
}
/// The newest read asked for. A reading thread whose ticket is older stops,
/// so a demo changed mid-read doesn't leave a read running for nothing or
/// publish over the newer one.
static LATEST_READ: AtomicU64 = AtomicU64::new(0);
/// The newest read that ended, read or failed. A superseded read ends
/// nothing: the newer one's ticket is still ahead of this.
static ENDED: AtomicU64 = AtomicU64::new(0);
/// What the newest read did, for `ds_debug_status`. Written by the reading
/// threads only, so the engine thread's per-frame path never waits on it.
static STATUS: RwLock<String> = RwLock::new(String::new());

/// How often (demo seconds) the engine thread checks which demo is playing.
const CHECK_SECONDS: f64 = 0.5;
/// How often it reads the world clock against the game's.
const OFFSET_SECONDS: f64 = 0.1;
/// A snapshot arrives this long after the world clock (as read every
/// [`OFFSET_SECONDS`]) passes its `svc_time`: negative, it arrives first.
/// Measured on m00cat's looked-ahead crouches: PRE -0.035 s (14 flips, sd
/// 0.011), POST -0.031 s (15, sd 0.010).
const ARRIVAL_LAG_SECONDS: f64 = -0.033;

#[derive(Default)]
struct Cache {
    /// The demo a read was started for, and its play (`demo_locate::plays`).
    requested: Option<Played>,
    /// The ticket of the read started for `requested`.
    ticket: u64,
    /// The timeline in use, and the generation it came from.
    timeline: Option<Published>,
    generation: u64,
    last_check: f64,
    /// World clock minus the game's clock, and when it was read.
    svc_offset: Option<f64>,
    offset_at: f64,
}

thread_local! {
    /// The engine thread's view.
    static CACHE: RefCell<Cache> = RefCell::new(Cache::default());
}

/// The timeline and the clock difference to read it with.
#[derive(Clone)]
pub struct View {
    timeline: Arc<Timeline>,
    /// `svc_time` = the game's clock (`msg_time`) + this.
    svc_offset: f64,
}

impl View {
    /// The demo player's clock less the game's. A seek under `viewdemo`
    /// moves it while every `msg_time` runs on, so a change says one
    /// happened (#1892).
    pub fn svc_offset(&self) -> f64 {
        self.svc_offset
    }

    /// Entity `entity`'s next ground crouch after `newest` (his newest
    /// snapshot's `msg_time`) and no more than `ahead` seconds past it: when
    /// its flip will arrive, on the game's clock.
    pub fn next_crouch_down(&self, entity: i32, newest: f32, ahead: f32) -> Option<f64> {
        let svc = (f64::from(newest) + self.svc_offset) as f32;
        self.timeline
            .next_crouch_down(entity, svc, svc + ahead)
            .map(|t| f64::from(t) - self.svc_offset + ARRIVAL_LAG_SECONDS)
    }

    /// The snapshot that ends entity `entity`'s run of zeroed body pitch
    /// (a crawl, #1892) after `newest` (a `msg_time`) and no more than
    /// `ahead` seconds past it: when it will arrive, on the game's clock, and
    /// the body pitch it sends.
    pub fn next_pitch_resume(&self, entity: i32, newest: f32, ahead: f32) -> Option<(f64, f32)> {
        let svc = (f64::from(newest) + self.svc_offset) as f32;
        self.timeline
            .next_pitch_resume(entity, svc, svc + ahead)
            .map(|(t, pitch)| (f64::from(t) - self.svc_offset + ARRIVAL_LAG_SECONDS, pitch))
    }

    /// Entity `entity`'s body changes after `newest` (a `msg_time`) and no
    /// more than `ahead` seconds past it.
    pub fn body_changes(&self, entity: i32, newest: f32, ahead: f32) -> &[(f32, u16)] {
        let svc = (f64::from(newest) + self.svc_offset) as f32;
        self.timeline.body_changes(entity, svc, svc + ahead)
    }
}

/// The playing demo's timeline, once read and while the demo player's clock
/// can be read. Engine thread, every frame the look-ahead could be used;
/// starts a read at each play of a demo.
///
/// `time` must be on the `msg_time` clock, and the same one for every
/// caller, since the clock difference is cached for them all: callers pass
/// the watched player's newest `msg_time`. (The hook's `client_time` runs on
/// its own, about 0.35 s from it; one caller using it put the other's
/// lookups that far off.)
pub fn timeline(time: f64) -> Option<View> {
    CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        let timeline = current(&mut cache, time)?;
        if !(0.0..OFFSET_SECONDS).contains(&(time - cache.offset_at)) {
            cache.offset_at = time;
            cache.svc_offset = crate::demo_seek::clock()
                .filter(|c| c.active && !c.loading)
                .map(|c| c.now - time);
        }
        Some(View {
            timeline,
            svc_offset: cache.svc_offset?,
        })
    })
}

/// The playing demo's timeline for what is keyed on the client clock (the
/// POV recorder's own views, `Timeline::recorder`), once read; under
/// `playdemo` as well as `viewdemo`, since no clock difference is needed.
/// Engine thread; starts a read at each play of a demo. `time` is
/// the client clock (`ref_params_s.time`): only POV demos call this and only
/// HLTV demos call [`timeline`], and a clock that jumps between the two
/// only makes the next check of which demo plays come sooner.
/// ([`recording`] takes no clock.)
pub fn recorded(time: f64) -> Option<Arc<Timeline>> {
    CACHE.with(|cache| current(&mut cache.borrow_mut(), time))
}

/// Who made the demo playing, as its file says, once this play's read has
/// landed; under `playdemo` as well as `viewdemo`. Engine thread, a few
/// dozen times a demo (each replayed weapon animation, `ds_debug_status`):
/// it checks which demo plays on every call, without a clock, and starts
/// the read at each play of a demo. Never an earlier play's answer, not even
/// one of a demo played again under the same name.
pub fn recording() -> Option<Recording> {
    CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        check_playing(&mut cache);
        take_newest(&mut cache);
        recording_of(cache.timeline.as_ref(), cache.ticket)
    })
}

/// Whether the playing demo is still being read: false once this play's read
/// has an answer (read, failed, or the file not found), and with no demo to
/// read. Starts the read when nothing has. Engine thread; it checks which
/// demo plays on every call, for a caller that asks only until it is false
/// (`batch::recorded_frames`).
pub(crate) fn reading() -> bool {
    CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        check_playing(&mut cache);
        cache.requested.is_some() && still_reading(cache.ticket)
    })
}

/// Whether read `ticket` has not ended yet.
fn still_reading(ticket: u64) -> bool {
    ENDED.load(Ordering::Acquire) < ticket
}

/// `timeline`'s recording when read `ticket` made it.
fn recording_of(timeline: Option<&Published>, ticket: u64) -> Option<Recording> {
    timeline
        .filter(|published| published.ticket == ticket)
        .and_then(|published| published.timeline.recording)
}

/// A demo as `playdemo`/`viewdemo` was given it, and which play of the game
/// it is: a second play of one name may open a file changed meanwhile.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Played {
    name: String,
    play: u64,
}

/// What a check of which demo plays does with the cache.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OnCheck {
    /// The read asked for is still the one playing.
    Nothing,
    /// The same demo played again: read it again (its file may have been
    /// written again under the same name), keeping its timeline until the
    /// new one lands.
    ReadAgain,
    /// Another demo: read it, and use nothing until it lands.
    ReadNew,
}

fn on_check(requested: Option<&Played>, playing: &Played) -> OnCheck {
    match requested {
        Some(r) if r == playing => OnCheck::Nothing,
        Some(r) if r.name == playing.name => OnCheck::ReadAgain,
        _ => OnCheck::ReadNew,
    }
}

/// A check of which demo plays, on the cache: remembers the play, drops
/// another demo's timeline (a replay's stays until the new read lands), and
/// gives back the demo to read, or `None` while the read asked for is still
/// the one playing.
fn check(cache: &mut Cache, playing: Played) -> Option<String> {
    let on = on_check(cache.requested.as_ref(), &playing);
    if on == OnCheck::ReadNew {
        cache.timeline = None;
    }
    if on == OnCheck::Nothing {
        return None;
    }
    let name = playing.name.clone();
    cache.requested = Some(playing);
    Some(name)
}

/// Takes what the reading thread published as generation `generation`:
/// a timeline, or nothing when the newest read failed.
fn take_published(cache: &mut Cache, generation: u64, published: &Option<Published>) {
    cache.generation = generation;
    cache.timeline = published.clone();
}

/// The timeline of the demo playing, starting its read at each play of it
/// and taking a newly published one.
fn current(cache: &mut Cache, time: f64) -> Option<Arc<Timeline>> {
    if !(0.0..CHECK_SECONDS).contains(&(time - cache.last_check)) {
        cache.last_check = time;
        check_playing(cache);
    }
    take_newest(cache);
    for_demo(cache.timeline.as_ref(), &cache.requested.as_ref()?.name)
}

/// Checks which demo plays and starts its read at each play of it.
fn check_playing(cache: &mut Cache) {
    let Some(name) = crate::demo_reload::current_demo() else {
        return;
    };
    let playing = Played {
        name,
        play: crate::demo_locate::plays(),
    };
    if let Some(name) = check(cache, playing) {
        cache.ticket = new_ticket();
        if !start_read(name, cache.ticket) {
            // No read will land: a replay's old timeline may be of a
            // file since written again.
            cache.timeline = None;
            ENDED.fetch_max(cache.ticket, Ordering::AcqRel);
        }
    }
}

/// Takes the newest published timeline, when one landed since the last look
/// and the reading thread is not writing it.
fn take_newest(cache: &mut Cache) {
    let generation = GENERATION.load(Ordering::Acquire);
    if generation != cache.generation
        && let Ok(published) = PUBLISHED.try_read()
    {
        take_published(cache, generation, &published);
    }
}

/// `timeline` when it is `demo`'s: one published for the demo before is
/// another demo's crouch times and recorded frames.
fn for_demo(timeline: Option<&Published>, demo: &str) -> Option<Arc<Timeline>> {
    timeline
        .filter(|published| published.demo == demo)
        .map(|published| published.timeline.clone())
}

/// One line for `ds_debug_status`: which demo the look-ahead has read, or
/// why it has none.
pub fn status() -> String {
    match STATUS.read() {
        Ok(status) if !status.is_empty() => status.clone(),
        Ok(_) => "no demo read yet".to_string(),
        Err(_) => "unknown".to_string(),
    }
}

/// How a read ended.
enum Outcome {
    /// The timeline and the log line saying what was read.
    Read(Timeline, String),
    Failed(String),
    /// Another demo or another play was asked for meanwhile; its read owns
    /// the status.
    Superseded,
}

/// A new read's ticket, which makes every older read stop.
fn new_ticket() -> u64 {
    LATEST_READ.fetch_add(1, Ordering::AcqRel) + 1
}

/// Reads `name` (as `viewdemo` was given it) on a thread of its own as read
/// `ticket`, and publishes what it finds unless another demo or another play
/// was asked for meanwhile. False when the thread could not be started.
fn start_read(name: String, ticket: u64) -> bool {
    let spawned = std::thread::Builder::new()
        .name("ds_lookahead".into())
        .spawn(move || {
            lower_priority();
            // Off the engine thread: each miss is a file-system lookup.
            let outcome = match crate::demo_locate::locate(&name) {
                Ok(path) => {
                    report(&format!("reading {}", path.display()));
                    set_status(ticket, format!("reading {}", path.display()));
                    read_demo(&path, ticket)
                }
                Err(tried) => Outcome::Failed(format!("can't find {name}: {}", tried_list(&tried))),
            };
            ended(ticket, name, outcome);
        });
    if let Err(e) = &spawned {
        // Not in the status: the engine thread leaves that lock alone.
        report(&format!("couldn't start the reading thread: {e}"));
    }
    spawned.is_ok()
}

/// Publishes how read `ticket` of `name` ended. A failed read publishes
/// nothing for its play, so the engine thread lets go of the timeline it
/// kept from the play before, which may be of a file since written again.
fn ended(ticket: u64, name: String, outcome: Outcome) {
    match outcome {
        Outcome::Read(found, line) => {
            if publish(ticket, Some((name, found))) {
                set_status(ticket, line.clone());
                report(&line);
            }
        }
        Outcome::Failed(why) => {
            publish(ticket, None);
            set_status(ticket, why.clone());
            report(&why);
        }
        Outcome::Superseded => return,
    }
    // After the publish, so who sees the read ended finds its timeline.
    ENDED.fetch_max(ticket, Ordering::AcqRel);
}

/// The paths a demo was looked for at, for a log line.
fn tried_list(tried: &[std::path::PathBuf]) -> String {
    let tried: Vec<String> = tried.iter().map(|p| p.display().to_string()).collect();
    format!("not in {}", tried.join(", "))
}

/// Reads the demo at `path` into a timeline, giving up once `ticket` is no
/// longer the newest read.
fn read_demo(path: &Path, ticket: u64) -> Outcome {
    let start = std::time::Instant::now();
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(e) => return Outcome::Failed(format!("can't open {}: {e}", path.display())),
    };
    let superseded = || LATEST_READ.load(Ordering::Acquire) != ticket;
    match timeline::read(file, &superseded) {
        Ok(found) => {
            let line = format!(
                "{}: {}, read in {:.1} s",
                path.display(),
                found.summary(),
                start.elapsed().as_secs_f64()
            );
            Outcome::Read(found, line)
        }
        Err(timeline::ReadError::NotADemo) => {
            Outcome::Failed(format!("{} has no demo directory to read", path.display()))
        }
        Err(timeline::ReadError::Superseded) => Outcome::Superseded,
    }
}

/// Makes `found` (a demo's name and timeline, or nothing) the published
/// one, if `ticket` is still the newest read. Checked under the write lock,
/// so a read that finishes late can't publish over a newer one.
fn publish(ticket: u64, found: Option<(String, Timeline)>) -> bool {
    let mut published = write_or_recover(&PUBLISHED);
    if LATEST_READ.load(Ordering::Acquire) != ticket {
        return false;
    }
    *published = found.map(|(demo, timeline)| Published {
        demo,
        ticket,
        timeline: Arc::new(timeline),
    });
    GENERATION.fetch_add(1, Ordering::Release);
    true
}

/// Sets the status line, unless a newer read than `ticket` owns it.
fn set_status(ticket: u64, line: String) {
    let mut status = write_or_recover(&STATUS);
    if LATEST_READ.load(Ordering::Acquire) == ticket {
        *status = line;
    }
}

fn report(message: &str) {
    // Safety: `report` only appends to the hook log; any thread may call it.
    unsafe { crate::debug::report(&format!("lookahead: {message}")) };
}

/// The read must not take frames from the game.
pub(crate) fn lower_priority() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
        };
        // Safety: the pseudo-handle of the calling thread.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn played(name: &str, play: u64) -> Played {
        Played {
            name: name.to_string(),
            play,
        }
    }

    #[test]
    fn each_play_of_a_demo_reads_it_again() {
        let a = played("clinic", 3);
        assert_eq!(on_check(None, &a), OnCheck::ReadNew);
        assert_eq!(on_check(Some(&a), &a), OnCheck::Nothing);
        // `viewdemo clinic` again, its file maybe written again meanwhile.
        assert_eq!(on_check(Some(&a), &played("clinic", 4)), OnCheck::ReadAgain);
        assert_eq!(on_check(Some(&a), &played("bewton", 4)), OnCheck::ReadNew);
    }

    /// A cache that has read `name` at play `play` and holds its timeline.
    fn holding(name: &str, play: u64) -> Cache {
        Cache {
            requested: Some(played(name, play)),
            timeline: Some(published(name, 1, Timeline::default())),
            ..Cache::default()
        }
    }

    fn published(demo: &str, ticket: u64, timeline: Timeline) -> Published {
        Published {
            demo: demo.to_string(),
            ticket,
            timeline: Arc::new(timeline),
        }
    }

    #[test]
    fn a_replay_asks_for_a_read_and_keeps_its_timeline() {
        let mut cache = holding("clinic", 3);
        assert_eq!(
            check(&mut cache, played("clinic", 4)),
            Some("clinic".into())
        );
        assert!(cache.timeline.is_some(), "kept until the new read lands");
        assert_eq!(cache.requested, Some(played("clinic", 4)));
        // The next check of the same play asks for nothing more.
        assert_eq!(check(&mut cache, played("clinic", 4)), None);
        assert!(for_demo(cache.timeline.as_ref(), "clinic").is_some());
    }

    #[test]
    fn another_demo_asks_for_a_read_and_drops_the_timeline() {
        let mut cache = holding("clinic", 3);
        assert_eq!(
            check(&mut cache, played("bewton", 4)),
            Some("bewton".into())
        );
        assert!(cache.timeline.is_none());
        assert_eq!(cache.requested, Some(played("bewton", 4)));
    }

    /// What the engine thread would take of the published timeline now.
    fn take(cache: &mut Cache) {
        let generation = GENERATION.load(Ordering::Acquire);
        let published = PUBLISHED.read().unwrap().clone();
        take_published(cache, generation, &published);
    }

    // The only test that touches the published statics, so no other test's
    // read can land in between.
    #[test]
    fn a_replay_whose_read_fails_lets_go_of_the_old_timeline() {
        let mut cache = Cache::default();
        assert_eq!(
            check(&mut cache, played("clinic", 3)),
            Some("clinic".into())
        );
        let first = new_ticket();
        assert!(still_reading(first));
        ended(
            first,
            "clinic".into(),
            Outcome::Read(Timeline::default(), "read".into()),
        );
        assert!(!still_reading(first), "read: a batch waits no more");
        take(&mut cache);
        assert!(for_demo(cache.timeline.as_ref(), "clinic").is_some());
        // Tagged with its read, which is what `recording` holds it to.
        assert_eq!(cache.timeline.as_ref().map(|p| p.ticket), Some(first));
        // Played again, its file now cut off before the directory.
        assert_eq!(
            check(&mut cache, played("clinic", 4)),
            Some("clinic".into())
        );
        let again = new_ticket();
        ended(first, "clinic".into(), Outcome::Superseded);
        assert!(still_reading(again), "only the older read ended");
        ended(
            again,
            "clinic".into(),
            Outcome::Failed("no directory".into()),
        );
        assert!(!still_reading(again), "a failed read is an answer too");
        take(&mut cache);
        assert!(for_demo(cache.timeline.as_ref(), "clinic").is_none());
        // A late read for the first play publishes nothing over it.
        ended(
            first,
            "clinic".into(),
            Outcome::Read(Timeline::default(), "late".into()),
        );
        take(&mut cache);
        assert!(cache.timeline.is_none());
    }

    #[test]
    fn another_demos_timeline_is_not_used() {
        let published = published("clinic", 1, Timeline::default());
        assert!(for_demo(Some(&published), "clinic").is_some());
        assert!(for_demo(Some(&published), "bewton").is_none());
        assert!(for_demo(None, "clinic").is_none());
    }

    /// Who made a demo is this play's answer only: another demo's, or an
    /// earlier play's of a file played again under its name, is not used.
    #[test]
    fn another_demos_recording_is_not_used() {
        let pov = Timeline {
            recording: Some(Recording::Pov { recorder: 3 }),
            ..Timeline::default()
        };
        let published = published("clinic", 5, pov);
        assert_eq!(
            recording_of(Some(&published), 5),
            Some(Recording::Pov { recorder: 3 })
        );
        assert_eq!(recording_of(Some(&published), 6), None);
        assert_eq!(recording_of(None, 5), None);
    }
}
