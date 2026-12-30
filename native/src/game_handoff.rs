//! Sends a capture batch's first console lines to the game once it takes
//! commands over the hook DLL's pipe (#413), polled from the capture loop.
//!
//! A batch used to start its first demo from the launch line (`+playdemo`).
//! The engine runs `config.cfg` and `movie.cfg` only after the launch line,
//! so that demo loaded its map before the user's `brightness`, `gamma` and
//! `lightgamma` were set, and the map's textures and lighting were built with
//! the defaults. Every clip of the batch came out darker than the game looks
//! when played: mean frame brightness 51 against 72 for the same demo started
//! after the game was up (PRE, 2026-10-10). The cvars read the same either way
//! afterwards; only when the map loads matters. Started over the pipe, the
//! demo loads after the configs have run.

use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

use crate::obs::Marker;
use crate::sys::game_remote::{Sent, send_console_commands};

/// Where a batch's start in the game stands, for Studio's close prompt
/// (#545): closing Studio before the start is sent leaves the game at its
/// main menu with no batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartState {
    /// The game has not been launched yet (the batch is being prepared).
    Preparing,
    /// The game is launched and the start waits for its pipe.
    Pending,
    /// The start was sent: the batch runs in the game.
    Sent,
    /// The batch starts from the launch line, so it runs once launched.
    NotNeeded,
    /// The start could not be sent; the batch is ending.
    Failed,
}

impl StartState {
    /// The name the frontend gets.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Preparing => "preparing",
            Self::Pending => "pending",
            Self::Sent => "sent",
            Self::NotNeeded => "not_needed",
            Self::Failed => "failed",
        }
    }

    /// Whether the batch runs in the game without Studio.
    pub fn runs_without_studio(self) -> bool {
        matches!(self, Self::Sent | Self::NotNeeded)
    }
}

/// A [`StartState`] shared between the capture loop and Studio's commands.
#[derive(Debug)]
pub struct BatchStart(AtomicU8);

impl Default for BatchStart {
    fn default() -> Self {
        Self(AtomicU8::new(StartState::Preparing as u8))
    }
}

impl BatchStart {
    pub fn set(&self, state: StartState) {
        self.0.store(state as u8, Ordering::SeqCst);
    }

    pub fn get(&self) -> StartState {
        match self.0.load(Ordering::SeqCst) {
            x if x == StartState::Pending as u8 => StartState::Pending,
            x if x == StartState::Sent as u8 => StartState::Sent,
            x if x == StartState::NotNeeded as u8 => StartState::NotNeeded,
            x if x == StartState::Failed as u8 => StartState::Failed,
            _ => StartState::Preparing,
        }
    }
}

/// How long a launched game has to open its command pipe.
const PIPE_WAIT: Duration = Duration::from_secs(120);
/// After the pipe answers, how long before the lines are sent: the pipe opens
/// while the engine is still starting (the same wait Launch Preview makes).
/// A game that is already open waits only for its echo ([`Ready::Echo`]),
/// and this long at most when the echo never comes.
const SETTLE: Duration = Duration::from_secs(5);

/// How long an open game's marker source may still bring this handoff's echo
/// after the first line it brings once the start went, before what it brings
/// is taken as this batch's unsorted ([`GameHandoff::sort`]). Counted from
/// that line, not from the start: a game still frozen when the start goes
/// (#2402's review, finding 10) still answers its command pipe, whose thread
/// only queues the lines, and brings nothing until it runs again; then it
/// runs its queue in order, an earlier batch's summary, this batch's echo and
/// this batch's own lines a few frames apart. A source that brings lines
/// and still no echo has lost it (a review's reader took it as the batch
/// stopped that review, the hook's queue was full) or the game never echoes,
/// and it still brings the batch's own lines (DEMO_START and on), so it lets
/// go this long after the first of them. The 5 s of [`SETTLE`], the most
/// the start itself waits for an echo: an open game runs the early lines
/// within a few frames (#2121). Waiting only holds back the batch's first
/// markers, far inside the 240 s a demo has to start; a shorter wait would
/// let an earlier batch's summary in again behind a slow echo.
pub(crate) const ECHO_GRACE: Duration = SETTLE;

/// [`ECHO_GRACE`] as the activity log writes it.
pub fn echo_grace_text() -> String {
    format!("{} s", ECHO_GRACE.as_secs())
}

/// The label a game that is already open echoes once it has run the early
/// lines (#2121), followed by the handoff's own token.
const RAN_EARLY_LINES: &str = "RAN_EARLY_LINES";

/// Whether a marker is an open game's word that it ran a handoff's early
/// lines, this batch's or an earlier one's (a Cancel before its echo was read
/// leaves it for the next batch to read). Either way it says nothing about the
/// batch, so the caller keeps it out of the batch's own markers.
pub fn is_early_lines_echo(label: &str) -> bool {
    echoed_token(label).is_some()
}

/// The token of an early-lines echo, or `None` for any other marker.
fn echoed_token(label: &str) -> Option<&str> {
    label.strip_prefix(RAN_EARLY_LINES).map(str::trim)
}

/// What the start lines wait for once the pipe has taken the early ones.
#[derive(Debug)]
enum Ready {
    /// A game just launched: [`SETTLE`], for its start-up and configs.
    Settle,
    /// A game that is already open (#725) has started up long ago: it only
    /// has to have run the early lines (the stop, `disconnect`, the helper
    /// cfg's `exec`), which it says by echoing `[dod-studio] RAN_EARLY_LINES
    /// <token>` after them. The game runs pipe lines in order, through the
    /// console's buffer, so the echo runs after them. The token is this
    /// handoff's, so an echo an earlier batch left unread is not this one.
    Echo {
        token: String,
        seen: Option<Instant>,
        /// Where each marker source stands, the console log and the events
        /// pipe, each read in the game's own order ([`GameHandoff::sort`]).
        log: Sorting,
        pipe: Sorting,
    },
}

/// Where one marker source of an open game stands (#725).
#[derive(Debug)]
enum Sorting {
    /// It hasn't brought this handoff's echo: what it brings may be an
    /// earlier batch's, so it is held until the echo says, or the grace runs
    /// out ([`ECHO_GRACE`]).
    Holding {
        held: Vec<Marker>,
        /// When it brought its first line after the start went, which the
        /// grace counts from.
        since: Option<Instant>,
    },
    /// It brought the echo, or never did in time: what it brings is this
    /// batch's.
    Open,
}

impl Sorting {
    const HOLDING: Self = Self::Holding {
        held: Vec::new(),
        since: None,
    };

    /// Reads one marker into `sorted`, or holds it. `after_start` is when it
    /// was read, if the start had gone by then: the first such line starts
    /// the source's grace. True when it is the echo that opens this source.
    ///
    /// A news line (`news`: the game froze or came back, or the hook met a
    /// problem, [`crate::capture_engine::is_game_news`]) is no line of the
    /// command order, so it is never left out or the start of the grace. It
    /// goes on at once when the source has held no line since the start went;
    /// behind such a line it waits in its place, so a give-up later lets it
    /// go after it, and the echo lets it go ahead of itself while it drops
    /// the rest. Lines held from before the start are no clip lines of this
    /// batch's, so it need not wait behind them, and they start no grace that
    /// would let it go.
    fn read(
        &mut self,
        marker: Marker,
        news: bool,
        own_echo: bool,
        after_start: Option<Instant>,
        sorted: &mut Sorted,
    ) -> bool {
        match self {
            Self::Open => {
                sorted.markers.push(marker);
                false
            }
            Self::Holding { since: None, .. } if news => {
                sorted.markers.push(marker);
                false
            }
            Self::Holding { held, .. } if news => {
                held.push(marker);
                false
            }
            Self::Holding { .. } if own_echo => {
                self.drop_held(sorted);
                sorted.markers.push(marker);
                true
            }
            Self::Holding { held, since } => {
                held.push(marker);
                *since = since.or(after_start);
                false
            }
        }
    }

    /// Whether it is still holding [`ECHO_GRACE`] after the first line it
    /// brought once the start went.
    fn grace_over(&self) -> bool {
        matches!(self, Self::Holding { since: Some(at), .. } if at.elapsed() >= ECHO_GRACE)
    }

    /// How many lines it holds, not counting news lines, which are never
    /// dropped.
    fn held_count(&self) -> usize {
        match self {
            Self::Holding { held, .. } => count_of_the_order(held),
            Self::Open => 0,
        }
    }

    /// Opens a source still holding, dropping what it held, which came before
    /// the echo, and counting it in `left_out`. The news lines among it go
    /// on, in order.
    fn drop_held(&mut self, sorted: &mut Sorted) {
        if let Self::Holding { held, .. } = std::mem::replace(self, Self::Open) {
            sorted.left_out += count_of_the_order(&held);
            sorted.markers.extend(
                held.into_iter()
                    .filter(|m| crate::capture_engine::is_game_news(&m.label)),
            );
        }
    }

    /// Takes the news lines it holds, in order, and leaves the rest held.
    fn take_news(&mut self) -> Vec<Marker> {
        let Self::Holding { held, .. } = self else {
            return Vec::new();
        };
        let (news, rest) = std::mem::take(held)
            .into_iter()
            .partition(|m| crate::capture_engine::is_game_news(&m.label));
        *held = rest;
        news
    }

    /// Opens a source still holding, its held lines going on as this batch's.
    fn give_up(&mut self) -> Option<Vec<Marker>> {
        match std::mem::replace(self, Self::Open) {
            Self::Holding { held, .. } => Some(held),
            Self::Open => None,
        }
    }
}

/// How many of `held` are lines of the command order: all but the news
/// lines, which a source holds only to keep their place.
fn count_of_the_order(held: &[Marker]) -> usize {
    held.iter()
        .filter(|m| !crate::capture_engine::is_game_news(&m.label))
        .count()
}

/// One of an open game's two marker sources, each read in the game's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkerSource {
    /// The game's console log (`obs::log_tail`).
    ConsoleLog,
    /// The hook DLL's events pipe (`obs::pipe_tail`).
    EventsPipe,
}

/// A source that let go without the echo (#725), with how many lines it had
/// held, which went on as this batch's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NeverEchoed {
    pub source: MarkerSource,
    pub held: usize,
    /// It let go because the pipe did, not after a grace of its own: the
    /// console log, which may have brought nothing after the start.
    pub with_pipe: bool,
}

/// What [`GameHandoff::sort`] made of the markers read since its last look.
#[derive(Debug, Default)]
pub struct Sorted {
    /// This batch's, in each source's order.
    pub markers: Vec<Marker>,
    /// How many came before their source's echo: an earlier batch's.
    pub left_out: usize,
    /// The sources that never brought the echo within [`ECHO_GRACE`] of the
    /// first line they brought after the start, and the log when it let go
    /// with the pipe.
    pub never_echoed: Vec<NeverEchoed>,
}

/// One look's outcome.
#[derive(Debug, PartialEq)]
pub enum Handoff {
    Waiting,
    /// Sent on this look, to this game.
    JustSent(u32),
    Sent,
    Failed(String),
}

pub struct GameHandoff {
    pub lines: Vec<String>,
    /// Sent the moment the pipe answers, before [`SETTLE`]: what should not
    /// wait (the game stepping out of the way).
    early: Vec<String>,
    ready: Ready,
    started: Instant,
    answered: Option<(u32, Instant)>,
    /// When the start lines went: just before they were written, so what the
    /// game answers them with is never read earlier.
    sent: Option<Instant>,
}

impl GameHandoff {
    pub fn new(lines: Vec<String>) -> Self {
        Self::with_early(Vec::new(), lines)
    }

    /// `early` goes the moment the pipe answers, `lines` after [`SETTLE`].
    pub fn with_early(early: Vec<String>, lines: Vec<String>) -> Self {
        Self {
            lines,
            early,
            ready: Ready::Settle,
            started: Instant::now(),
            answered: None,
            sent: None,
        }
    }

    /// For a game that is already open (#2121): `early` goes at once, with
    /// an echo after it, and `lines` as soon as the echo comes back
    /// ([`Self::on_echo`]), or after [`SETTLE`] when it never does.
    pub fn after_echo(mut early: Vec<String>, lines: Vec<String>) -> Self {
        let token = echo_token();
        early.push(format!("echo [dod-studio] {RAN_EARLY_LINES} {token}"));
        Self {
            ready: Ready::Echo {
                token,
                seen: None,
                log: Sorting::HOLDING,
                pipe: Sorting::HOLDING,
            },
            ..Self::with_early(early, lines)
        }
    }

    /// An early-lines echo ([`is_early_lines_echo`]) was read. This handoff's
    /// own lets the start go, and gives how long the game took, for the
    /// activity log. Any other gives `None` and changes nothing: another
    /// handoff's, the console log's copy of one the pipe brought, or one that
    /// came after the start went without it.
    pub fn on_echo(&mut self, label: &str) -> Option<Duration> {
        if !self.waits_on_echo() {
            return None;
        }
        let Ready::Echo { token, seen, .. } = &mut self.ready else {
            return None;
        };
        if echoed_token(label) != Some(token.as_str()) {
            return None;
        }
        *seen = Some(Instant::now());
        self.answered.map(|(_, at)| at.elapsed())
    }

    /// Sorts the markers read since the last look, each source in its own
    /// order, and gives this batch's. In a game that is already open (#725)
    /// a source's lines before this handoff's own echo are an earlier
    /// batch's: they are held until that source brings the echo, which drops
    /// them and opens the source. A launched game's markers are all its
    /// batch's: neither source holds anything older.
    ///
    /// The game runs pipe lines in order and each source brings its lines
    /// in the game's order, so everything this batch's start makes the game
    /// say comes after the echo, and anything before it was queued before
    /// this batch's early lines ran. A game that froze during a Cancel sums
    /// the cancelled clip up only after that batch's Studio has gone, and
    /// the hook keeps that line for the next reader: taken as the next
    /// batch's, it fails that batch's whole take of the same clip number.
    /// Each source counts on its own: the log can bring the echo before the
    /// pipe connects and replays its backlog, older lines first. The pipe's
    /// echo opens the log too: the log stops once the pipe has the stream
    /// ([`crate::obs::MarkerGate`]), so what it holds then came before the
    /// echo, which it hadn't brought.
    ///
    /// A source can lose the echo (a review's reader takes it when the batch
    /// stops that review, or the hook's queue is full), and a game may never
    /// echo at all. So once [`ECHO_GRACE`] has passed since the first line a
    /// source brought after the start went, a source still holding gives up:
    /// its held lines go on, in order, as this batch's, as they did before
    /// the sort, and so does all it brings after. A game frozen past the
    /// start brings nothing, so its sources keep holding until it runs again
    /// and the echo comes. When the pipe gives up the log does too: what the
    /// log holds then is what the pipe skipped as already delivered
    /// ([`crate::obs::MarkerGate`]), so it must not stay held.
    ///
    /// The hook's word that the game froze or came back (#2388), or that it
    /// met a problem (#1602, [`crate::capture_engine::is_game_news`]), is no
    /// line of the command order: a freeze comes from its watchdog thread
    /// whenever the game stops or starts drawing, to the live reader only, and
    /// a problem whenever it is met, to the live reader or one that comes
    /// within 30 s. So it is never counted as left out, dropped or the start
    /// of a source's grace (a `GAME_FROZEN` while the game is frozen past the
    /// start would otherwise let the earlier batch's summary back in). It goes
    /// on in the place it arrived among the lines that go on, where Last
    /// Batch's freeze mark (#2406) reads which clip it fell in: at once when
    /// its source has held nothing since the start went; behind a line held
    /// since then it waits in its place, so a give-up lets it go after it, and
    /// the echo lets it go ahead of itself while it drops the rest. That line
    /// started the source's grace, so the warning waits for the grace at most,
    /// and only while it runs. Lines held from before the start hold it back
    /// not at all: the game says nothing of this batch's clips before the
    /// start reaches it.
    pub fn sort(&mut self, read: impl IntoIterator<Item = Marker>) -> Sorted {
        let mut sorted = Sorted::default();
        let after_start = self.sent.map(|_| Instant::now());
        let Ready::Echo {
            token, log, pipe, ..
        } = &mut self.ready
        else {
            sorted.markers.extend(read);
            return sorted;
        };
        let pipe_over = pipe.grace_over();
        let log_own = log.grace_over();
        for (name, source, over, with_pipe) in [
            (
                MarkerSource::ConsoleLog,
                &mut *log,
                pipe_over || log_own,
                !log_own,
            ),
            (MarkerSource::EventsPipe, &mut *pipe, pipe_over, false),
        ] {
            if over && let Some(held) = source.give_up() {
                sorted.never_echoed.push(NeverEchoed {
                    source: name,
                    held: count_of_the_order(&held),
                    with_pipe,
                });
                sorted.markers.extend(held);
            }
        }
        for marker in read {
            let news = crate::capture_engine::is_game_news(&marker.label);
            let own_echo = echoed_token(&marker.label) == Some(token.as_str());
            if !marker.via_pipe {
                log.read(marker, news, own_echo, after_start, &mut sorted);
            } else if pipe.read(marker, news, own_echo, after_start, &mut sorted) {
                log.drop_held(&mut sorted);
            }
        }
        sorted
    }

    /// How many lines the sources still hold, which a stop drops: the batch
    /// is over, and inside the grace it recorded no clip whose end could be
    /// in them. A news line held behind them is not counted: it is no line
    /// of an earlier batch's, and the stop sends it on
    /// ([`Self::take_held_news`]).
    pub fn still_held(&self) -> usize {
        match &self.ready {
            Ready::Echo { log, pipe, .. } => log.held_count() + pipe.held_count(),
            Ready::Settle => 0,
        }
    }

    /// The news lines the sources still hold, each source's in order, the
    /// log's first, for a stop to send on: the game's word on this batch, not
    /// an earlier batch's lines, so the stop doesn't drop them with what is
    /// held ahead of them. What [`Self::still_held`] counts stays held.
    pub fn take_held_news(&mut self) -> Vec<Marker> {
        match &mut self.ready {
            Ready::Echo { log, pipe, .. } => {
                let mut news = log.take_news();
                news.extend(pipe.take_news());
                news
            }
            Ready::Settle => Vec::new(),
        }
    }

    /// When the start lines went, once they have.
    pub fn sent_at(&self) -> Option<Instant> {
        self.sent
    }

    /// Whether the start lines had gone when `marker` was read: one read
    /// earlier can't be the game's answer to them, only an earlier batch's
    /// line that a source without the echo let go ([`Self::sort`]).
    pub fn read_after_start(&self, marker: &Marker) -> bool {
        self.sent.is_some_and(|sent| marker.at >= sent)
    }

    /// Whether the start waits on the game's echo, which the caller looks
    /// for more often than its usual pass.
    pub fn waits_on_echo(&self) -> bool {
        self.sent.is_none() && matches!(self.ready, Ready::Echo { seen: None, .. })
    }

    /// How long ago the early lines went to an open game that hasn't echoed
    /// them, or `None` when it has or none was asked for. On the look that
    /// sent the start: how long the start waited in vain.
    pub fn echo_missing_for(&self) -> Option<Duration> {
        let missing = matches!(self.ready, Ready::Echo { seen: None, .. });
        self.answered
            .filter(|_| missing)
            .map(|(_, at)| at.elapsed())
    }

    /// The echo line this handoff sends, for a test that plays the game.
    #[cfg(test)]
    pub(crate) fn echo_line_for_tests(&self) -> String {
        self.early.last().cloned().unwrap_or_default()
    }

    /// As if the start had gone `ago`, for a test with no game to send it to.
    #[cfg(test)]
    pub(crate) fn sent_for_tests(&mut self, ago: Duration) {
        self.sent = Some(Instant::now() - ago);
    }

    /// As if each source still holding had brought its first line after the
    /// start `ago` (one that has brought none yet stays so), for a test that
    /// waits out the grace.
    #[cfg(test)]
    pub(crate) fn first_lines_for_tests(&mut self, ago: Duration) {
        if let Ready::Echo { log, pipe, .. } = &mut self.ready {
            for source in [log, pipe] {
                if let Sorting::Holding {
                    since: Some(at), ..
                } = source
                {
                    *at = Instant::now() - ago;
                }
            }
        }
    }

    /// Whether the start lines may go, the early ones having gone at `at`.
    fn ready_since(&self, at: Instant) -> bool {
        match &self.ready {
            Ready::Echo { seen: Some(_), .. } => true,
            Ready::Echo { seen: None, .. } | Ready::Settle => at.elapsed() >= SETTLE,
        }
    }

    /// One look, from the capture loop; never blocks longer than one pipe write.
    pub fn poll(&mut self, game_pids: &[u32]) -> Handoff {
        if self.sent.is_some() {
            return Handoff::Sent;
        }
        if let Some((pid, at)) = self.answered {
            if !self.ready_since(at) {
                return Handoff::Waiting;
            }
            // Taken before the send: the game can answer before it returns,
            // and an answer read "before" the start would pass for an earlier
            // batch's ([`Self::read_after_start`]).
            let sending = Instant::now();
            return match send_console_commands(pid, &self.lines) {
                Ok(Sent::Delivered) => {
                    self.sent = Some(sending);
                    Handoff::JustSent(pid)
                }
                Ok(Sent::NotListening) => Handoff::Failed(format!(
                    "the game (PID {pid}) stopped taking commands before the batch could start"
                )),
                Err(e) => Handoff::Failed(format!("could not start the batch in the game: {e}")),
            };
        }
        for &pid in game_pids {
            // The early lines double as the check that the pipe is open; with
            // none, an empty message checks it without running anything.
            if matches!(send_console_commands(pid, &self.early), Ok(Sent::Delivered)) {
                self.answered = Some((pid, Instant::now()));
                return Handoff::Waiting;
            }
        }
        if self.started.elapsed() > PIPE_WAIT {
            return Handoff::Failed(format!(
                "the game never opened its command pipe in {} s, so the batch could not start. \
                 Is the DoD Studio hook DLL turned on?",
                PIPE_WAIT.as_secs()
            ));
        }
        Handoff::Waiting
    }
}

/// Different for every handoff, and for every Studio session: the time in
/// milliseconds and a count within this session.
fn echo_token() -> String {
    static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    format!("{millis}-{}", COUNT.fetch_add(1, Ordering::Relaxed))
}

/// How a batch's first demo starts: the launch-line arguments, and the lines
/// sent once the game is up (empty when everything is on the launch line).
/// With the hook DLL the demo is sent over its pipe; without it there is no
/// pipe, so the launch line keeps it.
pub fn first_demo_start(first_demo: &str, hook_dll: bool) -> (String, Vec<String>) {
    let exec = "+exec dodstudio_helper.cfg".to_string();
    if hook_dll {
        (exec, vec![format!("playdemo {first_demo}")])
    } else {
        (format!("{exec} +playdemo {first_demo}"), Vec::new())
    }
}

/// `early` with Configuration > Players' box added (#428), so the batch's
/// first demo already plays with it. Only with the hook DLL, the one thing
/// that reads it; `None` adds nothing.
pub fn with_player_overrides(
    mut early: Vec<String>,
    overrides: Option<bool>,
    hook_dll: bool,
) -> Vec<String> {
    if let Some(on) = overrides
        && hook_dll
    {
        early.push(crate::player_overrides::cvar_line(on));
    }
    early
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_players_box_goes_with_the_early_lines() {
        let early = vec!["ds_capture_run_in_background 1".to_string()];
        assert_eq!(
            with_player_overrides(early.clone(), Some(true), true),
            ["ds_capture_run_in_background 1", "ds_player_overrides 1"]
        );
        assert_eq!(
            with_player_overrides(Vec::new(), Some(false), true),
            ["ds_player_overrides 0"]
        );
        assert_eq!(with_player_overrides(early.clone(), None, true), early);
        assert_eq!(
            with_player_overrides(early.clone(), Some(true), false),
            early
        );
    }

    #[test]
    fn with_the_hook_the_first_demo_waits_for_the_configs() {
        // With the hook a patched batch has no primer (#365).
        let (args, lines) = first_demo_start("dodstudio_chain_01", true);
        assert_eq!(args, "+exec dodstudio_helper.cfg");
        assert_eq!(lines, ["playdemo dodstudio_chain_01"]);
    }

    #[test]
    fn without_the_hook_it_stays_on_the_launch_line() {
        let (args, lines) = first_demo_start("dodstudio_primer", false);
        assert_eq!(
            args,
            "+exec dodstudio_helper.cfg +playdemo dodstudio_primer"
        );
        assert!(lines.is_empty());
    }

    #[test]
    fn a_batch_start_reads_back_what_was_set() {
        let start = BatchStart::default();
        assert_eq!(start.get(), StartState::Preparing);
        for state in [
            StartState::Pending,
            StartState::Sent,
            StartState::NotNeeded,
            StartState::Failed,
            StartState::Preparing,
        ] {
            start.set(state);
            assert_eq!(start.get(), state);
        }
        assert!(StartState::Sent.runs_without_studio());
        assert!(StartState::NotNeeded.runs_without_studio());
        assert!(!StartState::Pending.runs_without_studio());
        assert!(!StartState::Preparing.runs_without_studio());
    }

    /// A handoff whose early lines went `ago`, to game 4242, as if its pipe
    /// had answered then (no game needed: nothing is sent before that).
    fn answered(mut handoff: GameHandoff, ago: Duration) -> GameHandoff {
        handoff.answered = Some((4242, Instant::now() - ago));
        handoff
    }

    #[test]
    fn a_launched_game_settles_before_the_start() {
        let handoff = answered(
            GameHandoff::with_early(vec!["a".into()], vec!["b".into()]),
            Duration::from_millis(100),
        );
        assert_eq!(handoff.early, ["a"]);
        assert!(!handoff.ready_since(handoff.answered.unwrap().1));
        assert!(!handoff.waits_on_echo());
        assert!(handoff.ready_since(Instant::now() - SETTLE));
    }

    /// #2121: an open game starts as soon as it has echoed, not after SETTLE.
    #[test]
    fn an_open_game_starts_once_it_echoes_its_early_lines() {
        let mut handoff = answered(
            GameHandoff::after_echo(vec!["disconnect".into()], vec!["b".into()]),
            Duration::from_millis(100),
        );
        let echo = handoff.early.last().unwrap().clone();
        assert_eq!(handoff.early[0], "disconnect");
        let label = echo
            .strip_prefix("echo [dod-studio] ")
            .expect("the echo carries the tag")
            .to_string();
        let at = handoff.answered.unwrap().1;
        assert!(handoff.waits_on_echo());
        assert!(!handoff.ready_since(at));

        // Another batch's echo, or another marker, starts nothing.
        assert_eq!(handoff.on_echo(&format!("{RAN_EARLY_LINES} 1-0")), None);
        assert_eq!(handoff.on_echo("DEMO_START 1 1 1"), None);
        assert!(!handoff.ready_since(at));

        assert!(handoff.on_echo(&label).is_some_and(|took| took < SETTLE));
        assert!(handoff.ready_since(at));
        assert!(!handoff.waits_on_echo());
        assert_eq!(handoff.echo_missing_for(), None);
        // The console log's copy of the same echo.
        assert_eq!(handoff.on_echo(&label), None);
    }

    /// Any handoff's echo is kept out of the batch's markers, and nothing else.
    #[test]
    fn an_echo_is_told_from_the_batchs_markers_whoever_asked_for_it() {
        assert!(is_early_lines_echo("RAN_EARLY_LINES 1766500000000-3"));
        for label in ["DEMO_START 1 1 1", "BATCH_COMPLETE", "BREADCRUMB - Tick 5"] {
            assert!(!is_early_lines_echo(label), "{label}");
        }
    }

    /// The marker a source brings for `label`.
    fn marker(label: &str, via_pipe: bool) -> Marker {
        Marker {
            via_pipe,
            ..crate::obs::log_tail::parse_marker(&format!("[dod-studio] {label}"))
                .expect("a tagged line")
        }
    }

    /// The labels of what a sort gave as this batch's.
    fn labels(sorted: &Sorted) -> Vec<&str> {
        sorted.markers.iter().map(|m| m.label.as_str()).collect()
    }

    /// Whether a source in `never_echoed` let go with the pipe.
    const WITH_PIPE: bool = true;
    const OWN_GRACE: bool = false;

    /// A source's entry in `never_echoed`.
    fn gave_up(source: MarkerSource, held: usize, with_pipe: bool) -> NeverEchoed {
        NeverEchoed {
            source,
            held,
            with_pipe,
        }
    }

    /// An open game's handoff, with its own echo's label.
    fn open_game() -> (GameHandoff, String) {
        let handoff = GameHandoff::after_echo(Vec::new(), vec!["b".into()]);
        let own = handoff.echo_line_for_tests();
        let own = own.strip_prefix("echo [dod-studio] ").unwrap().to_string();
        (handoff, own)
    }

    const LEFT: &str = "CLIP_SUMMARY\tclip=2\tdemo=1/1\tdemo_clip=2/3\tframes=510\t\
                        markers=AUDIO_SYNC,START_RECORD";
    const WHOLE: &str = "CLIP_SUMMARY\tclip=2\tdemo=1/1\tdemo_clip=2/3\tframes=1846\t\
                         markers=AUDIO_SYNC,START_RECORD,STOP_RECORD";

    /// What an open game says before this handoff's echo is an earlier
    /// batch's, on each source until that source brings the echo; the echo
    /// itself and what follows it are this batch's (#725).
    #[test]
    fn an_open_games_lines_before_the_echo_are_an_earlier_batchs() {
        let (mut handoff, own) = open_game();
        let other = format!("{RAN_EARLY_LINES} 1-0");
        let sorted = handoff.sort([
            marker(LEFT, true),
            marker(&other, true),
            marker(&other, false),
            // The log brings the echo first; the pipe's backlog is still old.
            marker(&own, false),
            marker("DEMO_START 1 1 3", false),
        ]);
        assert_eq!(labels(&sorted), [own.as_str(), "DEMO_START 1 1 3"]);
        assert_eq!(sorted.left_out, 1, "the log's other echo");
        let sorted = handoff.sort([marker(&own, true), marker(WHOLE, true)]);
        assert_eq!(labels(&sorted), [own.as_str(), WHOLE]);
        assert_eq!(sorted.left_out, 2, "the pipe's old summary and echo");
        assert!(sorted.never_echoed.is_empty());
    }

    /// The pipe's echo drops what the log held too: the log stops once the
    /// pipe has the stream, so it held only lines from before the echo.
    #[test]
    fn the_pipes_echo_drops_what_the_log_held() {
        let (mut handoff, own) = open_game();
        let sorted = handoff.sort([
            marker("STOP_RECORD - Tick 900", false),
            marker(LEFT, true),
            marker(&own, true),
            marker("DEMO_START 1 1 3", true),
        ]);
        assert_eq!(labels(&sorted), [own.as_str(), "DEMO_START 1 1 3"]);
        assert_eq!(sorted.left_out, 2);
        handoff.sent = Some(Instant::now() - ECHO_GRACE);
        let sorted = handoff.sort([]);
        assert!(sorted.markers.is_empty() && sorted.never_echoed.is_empty());
    }

    /// Finding 1 (a) of #2402's review: a game that never echoes still gets
    /// its batch after the settle, and once the grace after the first line
    /// it brings is over its lines go on as the batch's, held ones first, in
    /// order. The grace counts from that line, not from the start (finding
    /// 10 of the re-check): the start went long before here.
    #[test]
    fn a_game_that_never_echoes_gets_its_lines_after_the_grace() {
        let (mut handoff, _) = open_game();
        handoff.sent = Some(Instant::now() - 2 * ECHO_GRACE);
        let sorted = handoff.sort([marker("DEMO_START 1 1 3", true)]);
        assert!(sorted.markers.is_empty(), "inside the grace it holds");
        assert!(handoff.sort([]).markers.is_empty(), "still inside it");
        handoff.first_lines_for_tests(ECHO_GRACE);
        let sorted = handoff.sort([marker("BATCH_COMPLETE", true)]);
        assert_eq!(labels(&sorted), ["DEMO_START 1 1 3", "BATCH_COMPLETE"]);
        assert_eq!(sorted.left_out, 0);
        assert_eq!(
            sorted.never_echoed,
            [
                gave_up(MarkerSource::ConsoleLog, 0, WITH_PIPE),
                gave_up(MarkerSource::EventsPipe, 1, OWN_GRACE)
            ]
        );
        let sorted = handoff.sort([marker("NEXT_CLIP 1 1 1 3", false)]);
        assert_eq!(labels(&sorted), ["NEXT_CLIP 1 1 1 3"]);
        assert!(sorted.never_echoed.is_empty(), "said once");
    }

    /// Finding 1 (b): the log brings the echo and the pipe never does (a
    /// review's reader took it): the pipe's lines go on after the grace.
    #[test]
    fn a_pipe_that_never_brings_the_echo_goes_on_after_the_grace() {
        let (mut handoff, own) = open_game();
        let sorted = handoff.sort([marker(&own, false)]);
        assert_eq!(labels(&sorted), [own.as_str()]);
        handoff.sent = Some(Instant::now());
        let sorted = handoff.sort([marker("DEMO_START 1 1 3", true)]);
        assert!(sorted.markers.is_empty());
        handoff.first_lines_for_tests(ECHO_GRACE);
        let sorted = handoff.sort([marker("NEXT_CLIP 1 1 1 3", true)]);
        assert_eq!(labels(&sorted), ["DEMO_START 1 1 3", "NEXT_CLIP 1 1 1 3"]);
        assert_eq!(
            sorted.never_echoed,
            [gave_up(MarkerSource::EventsPipe, 1, OWN_GRACE)]
        );
    }

    /// Finding 10 (a) of #2402's re-check: a game still frozen when the
    /// start goes brings nothing for longer than the grace; when it runs
    /// again its queue comes in order, the cancelled batch's summary first,
    /// and the echo after it still leaves that summary out.
    #[test]
    fn a_game_frozen_past_the_start_still_leaves_out_the_earlier_summary() {
        let (mut handoff, own) = open_game();
        handoff.sent = Some(Instant::now() - 2 * ECHO_GRACE);
        let sorted = handoff.sort([]);
        assert!(sorted.markers.is_empty() && sorted.never_echoed.is_empty());
        // The summary and the echo come in separate sorts, as a thawed queue
        // split over passes does: in one sort a grace counted from the start
        // passes too (finding 15 of the second re-check).
        let sorted = handoff.sort([marker(LEFT, true)]);
        assert!(sorted.markers.is_empty(), "the old summary is held");
        let sorted = handoff.sort([marker(&own, true), marker("DEMO_START 1 1 3", true)]);
        assert_eq!(labels(&sorted), [own.as_str(), "DEMO_START 1 1 3"]);
        assert_eq!(sorted.left_out, 1);
        assert!(sorted.never_echoed.is_empty());
    }

    /// Finding 10 (b): the log opens on its echo, and the pipe's first lines
    /// come well after the start with an earlier batch's summary ahead of
    /// its own echo: that summary is left out.
    #[test]
    fn a_pipe_whose_first_lines_come_late_still_leaves_out_the_earlier_summary() {
        let (mut handoff, own) = open_game();
        let sorted = handoff.sort([marker(&own, false)]);
        assert_eq!(labels(&sorted), [own.as_str()]);
        handoff.sent = Some(Instant::now() - 2 * ECHO_GRACE);
        let sorted = handoff.sort([marker(LEFT, true), marker(&own, true), marker(WHOLE, true)]);
        assert_eq!(labels(&sorted), [own.as_str(), WHOLE]);
        assert_eq!(sorted.left_out, 1);
        assert!(sorted.never_echoed.is_empty());
    }

    /// Finding 10 (d): the log holds a line the pipe then skips as already
    /// delivered, and the pipe never echoes: once the pipe lets go, the
    /// log's line goes on too, though the log brought nothing after the
    /// start to start its own grace, so it is marked as going with the pipe
    /// (finding 14 of the second re-check).
    #[test]
    fn when_the_pipe_lets_go_the_log_lets_go_with_it() {
        let (mut handoff, _) = open_game();
        let sorted = handoff.sort([marker("STOP_RECORD - Tick 900", false)]);
        assert!(sorted.markers.is_empty());
        handoff.sent = Some(Instant::now());
        let sorted = handoff.sort([marker("DEMO_START 1 1 3", true)]);
        assert!(sorted.markers.is_empty());
        handoff.first_lines_for_tests(ECHO_GRACE);
        let sorted = handoff.sort([]);
        assert_eq!(
            labels(&sorted),
            ["STOP_RECORD - Tick 900", "DEMO_START 1 1 3"]
        );
        assert_eq!(
            sorted.never_echoed,
            [
                gave_up(MarkerSource::ConsoleLog, 1, WITH_PIPE),
                gave_up(MarkerSource::EventsPipe, 1, OWN_GRACE)
            ]
        );
        assert_eq!(handoff.still_held(), 0);
    }

    /// The noticed-in-passing nit of #2402's re-check: what both sources
    /// still hold is counted, for the activity log when a stop drops it.
    #[test]
    fn what_the_sources_still_hold_is_counted() {
        let (mut handoff, own) = open_game();
        handoff.sort([
            marker(LEFT, true),
            marker("STOP_RECORD - Tick 900", false),
            marker("DEMO_START 1 1 3", true),
        ]);
        assert_eq!(handoff.still_held(), 3);
        handoff.sort([marker(&own, false)]);
        assert_eq!(handoff.still_held(), 2, "the log let go of its line");
        let launched = GameHandoff::with_early(Vec::new(), Vec::new());
        assert_eq!(launched.still_held(), 0);
    }

    /// Finding 1 (d): an echo that comes after the start went, inside the
    /// grace, still drops what its source brought before it.
    #[test]
    fn a_late_echo_inside_the_grace_still_drops_what_came_before() {
        let (mut handoff, own) = open_game();
        handoff.sent = Some(Instant::now() - ECHO_GRACE + Duration::from_secs(1));
        let sorted = handoff.sort([marker(LEFT, true), marker(&own, true), marker(WHOLE, true)]);
        assert_eq!(labels(&sorted), [own.as_str(), WHOLE]);
        assert_eq!(sorted.left_out, 1);
        assert!(sorted.never_echoed.is_empty());
    }

    const FROZEN: &str = "GAME_FROZEN\t20.0";
    const RESUMED: &str = "GAME_RESUMED\t40.0";

    /// Finding 16 of #2402's fourth re-check: a pipe with no echo holds this
    /// batch's first lines, then the game freezes, then the grace runs out.
    /// The freeze line waits behind the held lines, so the give-up lets them
    /// go ahead of it, in the order they came: Last Batch's freeze mark
    /// (#2406) sees the clip start before the freeze.
    #[test]
    fn a_give_up_keeps_a_freeze_line_behind_the_lines_held_before_it() {
        let (mut handoff, _) = open_game();
        handoff.sent_for_tests(2 * ECHO_GRACE);
        let sorted = handoff.sort([
            marker("DEMO_START 1 1 3", true),
            marker("START_RECORD - Tick 900", true),
        ]);
        assert!(sorted.markers.is_empty(), "inside the grace it holds");
        let sorted = handoff.sort([marker(FROZEN, true)]);
        assert!(sorted.markers.is_empty(), "behind held lines it waits");
        assert_eq!(handoff.still_held(), 2, "the freeze line isn't counted");
        handoff.first_lines_for_tests(2 * ECHO_GRACE);
        let sorted = handoff.sort([marker(RESUMED, true)]);
        assert_eq!(
            labels(&sorted),
            [
                "DEMO_START 1 1 3",
                "START_RECORD - Tick 900",
                FROZEN,
                RESUMED
            ]
        );
        assert_eq!(sorted.left_out, 0);
        assert_eq!(
            sorted.never_echoed,
            [
                gave_up(MarkerSource::ConsoleLog, 0, WITH_PIPE),
                gave_up(MarkerSource::EventsPipe, 2, OWN_GRACE)
            ]
        );
    }

    /// Finding 16 (b): with nothing held a freeze line goes on at once; held
    /// behind a line read after the start it is not counted, and the echo
    /// lets it go ahead of itself while it leaves the held line out.
    #[test]
    fn the_echo_lets_a_held_freeze_line_go_and_drops_the_rest() {
        let (mut handoff, own) = open_game();
        let sorted = handoff.sort([marker(FROZEN, true)]);
        assert_eq!(labels(&sorted), [FROZEN], "with nothing held it goes on");
        assert_eq!(handoff.still_held(), 0);
        // So that the old summary, read after the start, starts the grace.
        handoff.sent_for_tests(Duration::ZERO);
        let sorted = handoff.sort([marker(LEFT, true), marker(RESUMED, true)]);
        assert!(sorted.markers.is_empty(), "behind the old summary it waits");
        assert_eq!(handoff.still_held(), 1, "only the old summary");
        let sorted = handoff.sort([marker(&own, true), marker(WHOLE, true)]);
        assert_eq!(labels(&sorted), [RESUMED, own.as_str(), WHOLE]);
        assert_eq!(sorted.left_out, 1);
        assert!(sorted.never_echoed.is_empty());
        let (mut handoff, own) = open_game();
        let sorted = handoff.sort([marker(LEFT, true), marker(FROZEN, true), marker(&own, true)]);
        assert_eq!(labels(&sorted), [FROZEN, own.as_str()], "in one sort too");
        assert_eq!(sorted.left_out, 1);
    }

    /// Finding 19 of #2402's fifth re-check: the pipe holds a line from
    /// before the start (the old summary this PR is for), the start goes
    /// without the echo and the game freezes. Nothing would ever let a
    /// freeze line held behind that line go: the echo can't come while the
    /// game is frozen, and a line from before the start starts no grace. So
    /// the freeze line goes on at once, the old summary stays held through
    /// the freeze, and the echo after the thaw still leaves it out.
    #[test]
    fn a_freeze_line_does_not_wait_behind_a_line_from_before_the_start() {
        let (mut handoff, own) = open_game();
        let sorted = handoff.sort([marker(LEFT, true)]);
        assert!(sorted.markers.is_empty(), "the old summary is held");
        handoff.sent_for_tests(SETTLE);
        let sorted = handoff.sort([marker(FROZEN, true)]);
        assert_eq!(labels(&sorted), [FROZEN], "the warning goes on at once");
        assert_eq!(handoff.still_held(), 1, "only the old summary");
        handoff.first_lines_for_tests(2 * ECHO_GRACE);
        let sorted = handoff.sort([]);
        assert!(sorted.markers.is_empty() && sorted.never_echoed.is_empty());
        let sorted = handoff.sort([marker(RESUMED, true), marker(&own, true)]);
        assert_eq!(labels(&sorted), [RESUMED, own.as_str()]);
        assert_eq!(sorted.left_out, 1);
    }

    /// Finding 20 of #2402's fifth re-check: a stop takes the freeze lines
    /// still held behind this batch's first lines, to send them on, and
    /// leaves those lines held, to be counted and dropped.
    #[test]
    fn a_stop_takes_the_held_freeze_lines_and_leaves_the_rest() {
        let (mut handoff, _) = open_game();
        handoff.sent_for_tests(Duration::ZERO);
        let sorted = handoff.sort([marker("DEMO_START 1 1 3", true)]);
        assert!(sorted.markers.is_empty());
        let sorted = handoff.sort([marker(FROZEN, true)]);
        assert!(sorted.markers.is_empty(), "behind a held line it waits");
        let freezes = handoff.take_held_news();
        let freezes: Vec<&str> = freezes.iter().map(|m| m.label.as_str()).collect();
        assert_eq!(freezes, [FROZEN]);
        assert_eq!(handoff.still_held(), 1, "DEMO_START is still held");
        assert!(handoff.take_held_news().is_empty(), "taken once");
        let mut launched = GameHandoff::with_early(Vec::new(), Vec::new());
        assert!(launched.take_held_news().is_empty());
    }

    /// A launched game holds nothing of an earlier batch.
    #[test]
    fn a_launched_games_lines_are_all_its_batchs() {
        let mut handoff = GameHandoff::with_early(Vec::new(), vec!["b".into()]);
        let sorted = handoff.sort([marker(LEFT, true), marker("DEMO_START 1 1 3", false)]);
        assert_eq!(labels(&sorted), [LEFT, "DEMO_START 1 1 3"]);
        assert_eq!(sorted.left_out, 0);
    }

    #[test]
    fn an_open_game_that_never_echoes_starts_after_the_settle() {
        let handoff = answered(
            GameHandoff::after_echo(Vec::new(), vec!["b".into()]),
            SETTLE,
        );
        assert!(handoff.ready_since(handoff.answered.unwrap().1));
        assert!(handoff.echo_missing_for().is_some_and(|t| t >= SETTLE));
    }

    #[test]
    fn each_handoff_has_its_own_echo() {
        let a = GameHandoff::after_echo(Vec::new(), Vec::new());
        let b = GameHandoff::after_echo(Vec::new(), Vec::new());
        assert_ne!(a.early, b.early);
    }

    /// A launched game settles; no echo is asked for, so none is missing.
    #[test]
    fn a_launched_game_takes_no_echo() {
        let mut launched = answered(GameHandoff::with_early(Vec::new(), Vec::new()), SETTLE);
        assert_eq!(launched.on_echo(&format!("{RAN_EARLY_LINES} 1-0")), None);
        assert_eq!(launched.echo_missing_for(), None);
    }

    #[test]
    fn a_game_that_never_answers_waits_then_fails() {
        let mut handoff = GameHandoff::new(vec!["playdemo x".into()]);
        assert_eq!(handoff.poll(&[]), Handoff::Waiting);
        handoff.started -= PIPE_WAIT + Duration::from_secs(1);
        assert!(matches!(handoff.poll(&[]), Handoff::Failed(why) if why.contains("command pipe")));
    }
}
