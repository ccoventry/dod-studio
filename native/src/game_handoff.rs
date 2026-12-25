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
#[derive(Debug, PartialEq)]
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
        /// Which marker sources have brought the echo yet: the console log
        /// and the events pipe, each read in the game's own order
        /// ([`GameHandoff::read_marker`]).
        on_log: bool,
        on_pipe: bool,
    },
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

/// Whose a marker is, by [`GameHandoff::read_marker`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Whose {
    ThisBatch,
    /// Left in the open game by an earlier batch (#725).
    EarlierBatch,
}

pub struct GameHandoff {
    pub lines: Vec<String>,
    /// Sent the moment the pipe answers, before [`SETTLE`]: what should not
    /// wait (the game stepping out of the way).
    early: Vec<String>,
    ready: Ready,
    started: Instant,
    answered: Option<(u32, Instant)>,
    sent: bool,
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
            sent: false,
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
                on_log: false,
                on_pipe: false,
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

    /// Reads one marker in its source's order and says whose it is: an
    /// earlier batch's, left in the open game (#725), when its source has
    /// not yet brought this handoff's own echo; this batch's from the echo
    /// on, which it notes for that source. A launched game's markers are all
    /// its batch's: neither source holds anything older.
    ///
    /// The game runs pipe lines in order and each source brings its lines
    /// in the game's order, so everything this batch's start makes the game
    /// say comes after the echo, and anything before it was queued before
    /// this batch's early lines ran. A game that froze during a Cancel sums
    /// the cancelled clip up only after that batch's Studio has gone, and
    /// the hook keeps that line for the next reader: taken as the next
    /// batch's, it fails that batch's whole take of the same clip number.
    /// Each source counts on its own: the log can bring the echo before the
    /// pipe connects and replays its backlog, older lines first.
    pub fn read_marker(&mut self, label: &str, via_pipe: bool) -> Whose {
        let Ready::Echo {
            token,
            on_log,
            on_pipe,
            ..
        } = &mut self.ready
        else {
            return Whose::ThisBatch;
        };
        let came = if via_pipe { on_pipe } else { on_log };
        if echoed_token(label) == Some(token.as_str()) {
            *came = true;
        }
        if *came {
            Whose::ThisBatch
        } else {
            Whose::EarlierBatch
        }
    }

    /// Whether the start waits on the game's echo, which the caller looks
    /// for more often than its usual pass.
    pub fn waits_on_echo(&self) -> bool {
        !self.sent && matches!(self.ready, Ready::Echo { seen: None, .. })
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

    /// Whether the start lines may go, the early ones having gone at `at`.
    fn ready_since(&self, at: Instant) -> bool {
        match &self.ready {
            Ready::Echo { seen: Some(_), .. } => true,
            Ready::Echo { seen: None, .. } | Ready::Settle => at.elapsed() >= SETTLE,
        }
    }

    /// One look, from the capture loop; never blocks longer than one pipe write.
    pub fn poll(&mut self, game_pids: &[u32]) -> Handoff {
        if self.sent {
            return Handoff::Sent;
        }
        if let Some((pid, at)) = self.answered {
            if !self.ready_since(at) {
                return Handoff::Waiting;
            }
            return match send_console_commands(pid, &self.lines) {
                Ok(Sent::Delivered) => {
                    self.sent = true;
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

    /// What an open game says before this handoff's echo is an earlier
    /// batch's, on each source until that source brings the echo; the echo
    /// itself and what follows it are this batch's (#725).
    #[test]
    fn an_open_games_lines_before_the_echo_are_an_earlier_batchs() {
        let mut handoff = GameHandoff::after_echo(Vec::new(), vec!["b".into()]);
        let own = handoff.echo_line_for_tests();
        let own = own.strip_prefix("echo [dod-studio] ").unwrap().to_string();
        let left = "CLIP_SUMMARY\tclip=2\tdemo=1/1\tdemo_clip=2/3\tframes=510\t\
                    markers=AUDIO_SYNC,START_RECORD";
        for via_pipe in [true, false] {
            assert_eq!(handoff.read_marker(left, via_pipe), Whose::EarlierBatch);
            assert_eq!(
                handoff.read_marker(&format!("{RAN_EARLY_LINES} 1-0"), via_pipe),
                Whose::EarlierBatch
            );
        }
        // The log brings the echo first; the pipe's backlog is still old.
        assert_eq!(handoff.read_marker(&own, false), Whose::ThisBatch);
        assert_eq!(
            handoff.read_marker("DEMO_START 1 1 3", false),
            Whose::ThisBatch
        );
        assert_eq!(handoff.read_marker(left, true), Whose::EarlierBatch);
        assert_eq!(handoff.read_marker(&own, true), Whose::ThisBatch);
        let whole = "CLIP_SUMMARY\tclip=2\tdemo=1/1\tdemo_clip=2/3\tframes=1846\t\
                     markers=AUDIO_SYNC,START_RECORD,STOP_RECORD";
        for via_pipe in [true, false] {
            assert_eq!(handoff.read_marker(whole, via_pipe), Whose::ThisBatch);
        }
    }

    /// A launched game holds nothing of an earlier batch.
    #[test]
    fn a_launched_games_lines_are_all_its_batchs() {
        let mut handoff = GameHandoff::with_early(Vec::new(), vec!["b".into()]);
        for via_pipe in [true, false] {
            assert_eq!(
                handoff.read_marker("CLIP_SUMMARY\tclip=1", via_pipe),
                Whose::ThisBatch
            );
        }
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
