//! Refuses to join a server while the DLL is loaded (#451).
//!
//! This DLL patches `hw.dll` and `client.dll` in memory, which is what VAC
//! looks for, so joining a VAC-secured server with it loaded is a ban risk
//! (`docs/vac_safety.md`). HLAE asks before `connect`; this refuses outright,
//! which also covers a session where HLAE's own hook failed to install.
//!
//! ## Every route goes through `connect`
//!
//! Read from both `hw.dll`s (pre-Anniversary offsets): `retry` (`+0x17aa0`)
//! does nothing itself but queue `connect <last server>` (or `listen`) on the
//! command buffer. So do a server's redirect (`+0x169f2`) and a Steam join
//! request (`+0xa507d`), and the server browser's Join button
//! (`ServerBrowser.dll`'s `connect %s`). `reconnect` (`+0x59e20`) re-signs on
//! to the server the game is already connected to -- what a server sends at a
//! map change -- or queues `listen <address>`. `map` joins its own listen
//! server with `connect local`, run through the same command table.
//!
//! So the DLL wraps the four command nodes -- `connect`, `listen`, `retry`,
//! `reconnect` -- through [`cmd_list`], as `demo_reload` wraps `playdemo`
//! (the SDK's command-list functions, no per-build address), and [`decide`]
//! picks:
//!
//! - `connect <address>` and `listen <address>`: held back while
//!   [`server_query`](crate::server_query) asks the address what it is, off
//!   the game thread. An HLTV proxy that says VAC is off is joined: `poll`
//!   reissues the command, approved. Anything else -- a game server, a proxy
//!   that says VAC is on, no answer -- is refused. Watching a match through
//!   HLTV is the one online use this DLL is meant to allow;
//!   checking the proxy's own VAC byte as well keeps that safe if a proxy
//!   ever reports one. `connect local`, the engine's own listen server
//!   (`map`), which no one else can be on, goes straight through. Only the
//!   address is asked and reissued: text typed after it (`connect <address>
//!   password x`) is left out, so the server joined is the one that answered.
//! - `retry`: always handed on. It only queues `connect` or `listen` for the
//!   last address, which is then checked like any other.
//! - `reconnect`: handed on when the game is on its own map (a `changelevel`
//!   there sends it), on an HLTV proxy this let it join, or playing a demo,
//!   where it joins nothing. Refused otherwise.
//!
//! A refused command prints why to the console and writes a line to the hook
//! log, so a "why can't I connect" report explains itself.
//!
//! ## What it can't cover
//!
//! A `+connect` on the game's launch line runs before the wrap is in (the
//! same timing `demo_reload`'s module doc measured for `+viewdemo`). DoD
//! Studio never puts one there. And injecting into a game that is already on
//! a server is too late to help.
//!
//! `GOLDSRC_HOOKS_ALLOW_CONNECT=1` leaves all four commands as the engine has
//! them, for someone who knowingly tests on their own server.

use std::ffi::{CStr, CString};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicUsize, Ordering};
use std::time::Duration;

use crate::cmd_list;
use crate::engine::{self, ConsoleCommandFn};
use crate::server_query::{self, QueryError, ServerInfo};

/// `GOLDSRC_HOOKS_ALLOW_CONNECT=1` sets this false, and nothing is wrapped.
pub static ENABLED: AtomicBool = AtomicBool::new(true);

/// The environment variable that turns the guard off.
pub const ALLOW_ENV: &str = "GOLDSRC_HOOKS_ALLOW_CONNECT";

/// The handlers beneath the guard's (the engine's, or HLAE's for `connect`),
/// called when a command is allowed.
static REAL_CONNECT: AtomicUsize = AtomicUsize::new(0);
static REAL_LISTEN: AtomicUsize = AtomicUsize::new(0);
static REAL_RETRY: AtomicUsize = AtomicUsize::new(0);
static REAL_RECONNECT: AtomicUsize = AtomicUsize::new(0);
static WRAPPED: AtomicBool = AtomicBool::new(false);

/// What the last `connect` or `listen` let through joined, as a [`Session`].
static SESSION: AtomicU8 = AtomicU8::new(Session::None as u8);

/// The server the game was last let join.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum Session {
    None = 0,
    /// `connect local`: the game's own listen server.
    Local = 1,
    /// An HLTV proxy that said VAC is off.
    Hltv = 2,
}

impl Session {
    fn current() -> Self {
        match SESSION.load(Ordering::Relaxed) {
            1 => Self::Local,
            2 => Self::Hltv,
            _ => Self::None,
        }
    }
}

/// How long a server gets to say what it is.
const QUERY_TIMEOUT: Duration = Duration::from_secs(2);

/// A check `connect`/`listen` started and, once the query thread is done, its
/// answer. The guard and `poll` touch it on the game thread (`poll` only
/// `try_lock`s), the query thread once, at the end.
struct Check {
    command: Command,
    address: String,
    /// What the log and the console show of it ([`shown_argument`]).
    shown: String,
    answer: Option<Result<ServerInfo, QueryError>>,
}

static CHECK: Mutex<Option<Check>> = Mutex::new(None);

/// The command `poll` reissued after a check passed, which the guard lets
/// through once. Game thread only.
static APPROVED: Mutex<Option<(Command, String)>> = Mutex::new(None);

/// How many more frames `poll` retries a wrap that found nothing.
static RETRIES_LEFT: AtomicU32 = AtomicU32::new(300);

/// Wraps the four commands. Called once engfuncs are captured.
pub fn install() {
    if !ENABLED.load(Ordering::Relaxed) {
        RETRIES_LEFT.store(0, Ordering::Relaxed);
        unsafe {
            crate::debug::report(&format!(
                "connect_guard: off ({ALLOW_ENV}=1) -- connect, retry, reconnect and listen are stock; \
                 joining a VAC-secured server with this DLL loaded is a ban risk (#451)"
            ))
        };
        return;
    }
    if try_wrap() {
        RETRIES_LEFT.store(0, Ordering::Relaxed);
    }
}

/// Retries a wrap that has not found `connect` yet, for a few seconds of
/// frames, then says so once, in the log and the console. A no-op after that,
/// or once wrapped.
pub fn poll() {
    finish_check();
    if RETRIES_LEFT.load(Ordering::Relaxed) == 0 {
        return;
    }
    if try_wrap() {
        RETRIES_LEFT.store(0, Ordering::Relaxed);
    } else if RETRIES_LEFT.fetch_sub(1, Ordering::Relaxed) == 1 {
        let why = "No connect command in the engine's command list -- \
                   joining a server is NOT blocked, so don't";
        unsafe { crate::debug::report(&format!("connect_guard: {why}")) };
        crate::commands::console_notice(&format!("{why}\n"));
    }
}

fn try_wrap() -> bool {
    if WRAPPED.load(Ordering::Relaxed) {
        return true;
    }
    let mut wrapped = Vec::new();
    let listed = cmd_list::for_each(|name, entry| {
        let target = match Command::from_name(name) {
            Some(Command::Connect) => Some((&REAL_CONNECT, wrapped_connect as ConsoleCommandFn)),
            Some(Command::Listen) => Some((&REAL_LISTEN, wrapped_listen as ConsoleCommandFn)),
            Some(Command::Retry) => Some((&REAL_RETRY, wrapped_retry as ConsoleCommandFn)),
            Some(Command::Reconnect) => {
                Some((&REAL_RECONNECT, wrapped_reconnect as ConsoleCommandFn))
            }
            None => None,
        };
        if let Some((real, wrapper)) = target
            && cmd_list::wrap(entry, real, wrapper)
        {
            wrapped.push(String::from_utf8_lossy(name).into_owned());
        }
    });
    if !listed {
        return false;
    }
    // `connect` is the one every route ends in; the rest are wrapped as found.
    let found = REAL_CONNECT.load(Ordering::Relaxed) != 0;
    if found {
        WRAPPED.store(true, Ordering::Relaxed);
        unsafe {
            crate::debug::report(&format!(
                "connect_guard: wrapped {} -- joining a server is refused while this DLL is loaded \
                 ({ALLOW_ENV}=1 turns it off)",
                wrapped.join(", ")
            ))
        };
    }
    found
}

/// The commands the guard wraps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    Connect,
    Listen,
    Retry,
    Reconnect,
}

impl Command {
    fn from_name(name: &[u8]) -> Option<Self> {
        [
            (b"connect".as_slice(), Self::Connect),
            (b"listen", Self::Listen),
            (b"retry", Self::Retry),
            (b"reconnect", Self::Reconnect),
        ]
        .into_iter()
        .find(|(known, _)| name.eq_ignore_ascii_case(known))
        .map(|(_, command)| command)
    }

    fn name(self) -> &'static str {
        match self {
            Self::Connect => "connect",
            Self::Listen => "listen",
            Self::Retry => "retry",
            Self::Reconnect => "reconnect",
        }
    }
}

/// What the guard does with a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    /// Hand it to the engine.
    Allow,
    /// Ask the server what it is first.
    Check,
    Refuse,
}

/// What to do with `command`. `argument` is its first argument, if any;
/// `approved` is whether `poll` reissued exactly this command after a check
/// passed; `playing_demo` is `pDemoAPI->IsPlayingback()`.
fn decide(
    command: Command,
    argument: Option<&str>,
    approved: bool,
    session: Session,
    playing_demo: bool,
) -> Action {
    match command {
        // A bare `connect` or `listen` only prints its usage.
        Command::Connect | Command::Listen => match argument {
            None => Action::Allow,
            Some(server) if command == Command::Connect && is_local(server) => Action::Allow,
            Some(_) if approved => Action::Allow,
            Some(_) => Action::Check,
        },
        // It only queues `connect`/`listen` for the last address, checked then.
        Command::Retry => Action::Allow,
        Command::Reconnect => {
            if session != Session::None || playing_demo {
                Action::Allow
            } else {
                Action::Refuse
            }
        }
    }
}

/// Whether a server's answer lets the game join it, or why not.
fn verdict(answer: &Result<ServerInfo, QueryError>) -> Result<(), &'static str> {
    match answer {
        Ok(info) if info.is_hltv() && !info.vac => Ok(()),
        Ok(info) if info.is_hltv() => Err("it is an HLTV proxy, but it says VAC is on"),
        Ok(_) => Err("it is a game server, not an HLTV proxy"),
        Err(QueryError::NoAnswer) => {
            Err("it didn't answer, so there's no telling whether it is an HLTV proxy")
        }
        Err(QueryError::Unreadable) => Err("its answer couldn't be read"),
        Err(QueryError::BadAddress(_)) => Err("that address couldn't be looked up"),
    }
}

/// An address `poll` can safely put back on a command line: nothing that
/// could carry a second command (quotes, `;`, spaces, line breaks), and no
/// `:` left without its port.
fn is_plain_address(address: &str) -> bool {
    !address.is_empty()
        && !address.ends_with(':')
        && address
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':' | b'_'))
}

/// `local` is the engine's own listen server, the one `map` joins.
fn is_local(server: &str) -> bool {
    server.trim().eq_ignore_ascii_case("local")
}

/// Wraps `real`: refuses, starts a check, or remembers and hands on.
unsafe fn guard(command: Command, real: &AtomicUsize) {
    let tokens = command_tokens();
    let argument = typed_argument(&tokens);
    let shown = shown_argument(&tokens);
    let approved = take_approval(command, argument.as_deref());
    match decide(
        command,
        argument.as_deref(),
        approved,
        Session::current(),
        engine::playing_demo(),
    ) {
        Action::Refuse => {
            refuse(
                command,
                shown.as_deref(),
                "the game isn't on its own map or an HLTV proxy",
            );
            return;
        }
        Action::Check => {
            match address_to_check(&tokens) {
                Ok(address) => start_check(command, address, shown.unwrap_or_default()),
                Err(why) => refuse(command, shown.as_deref(), why),
            }
            return;
        }
        Action::Allow => {}
    }
    match (command, argument.as_deref()) {
        (Command::Connect, Some(server)) if is_local(server) => {
            SESSION.store(Session::Local as u8, Ordering::Relaxed)
        }
        (Command::Connect | Command::Listen, Some(_)) => {
            SESSION.store(Session::Hltv as u8, Ordering::Relaxed)
        }
        _ => {}
    }
    unsafe { cmd_list::call_real(real) };
}

/// Whether `poll` reissued exactly this command; used up either way.
/// `argument` is [`typed_argument`]'s, so an approved address typed in pieces
/// (`1.2.3.4 5` for `1.2.3.45`) isn't it. Only spaces around the port's colon
/// (`1.2.3.4 : 27020`) can't be told from none: the tokens are the same.
fn take_approval(command: Command, argument: Option<&str>) -> bool {
    let Ok(mut approved) = APPROVED.lock() else {
        return false;
    };
    match (approved.take(), argument) {
        (Some((c, address)), Some(argument)) => c == command && address == argument,
        _ => false,
    }
}

/// Asks `address` what it is on another thread; `poll` acts on the answer.
/// `shown` is what the log and the console show of it ([`shown_argument`]).
fn start_check(command: Command, address: String, shown: String) {
    if !is_plain_address(&address) {
        refuse(
            command,
            Some(&shown),
            "that isn't a plain host:port address",
        );
        return;
    }
    let line = format!("{} {shown}", command.name());
    let Ok(mut check) = CHECK.lock() else {
        return;
    };
    if check.is_some() {
        crate::commands::console_notice(&format!(
            "Still checking the last server; try `{line}` again in a moment.\n"
        ));
        return;
    }
    *check = Some(Check {
        command,
        address: address.clone(),
        shown: shown.clone(),
        answer: None,
    });
    drop(check);
    crate::commands::console_notice(&format!(
        "Checking whether {shown} is an HLTV proxy before joining...\n"
    ));
    unsafe { crate::debug::report(&format!("connect_guard: checking `{line}`")) };
    let asked = address.clone();
    let spawned = crate::threads::spawn("ds_connect_check", move || {
        let answer = server_query::query(&asked, QUERY_TIMEOUT);
        if let Ok(mut check) = CHECK.lock()
            && let Some(check) = check.as_mut()
        {
            check.answer = Some(answer);
        }
    });
    if let Err(e) = spawned {
        // An unchecked server is refused, as any failed check is, and the
        // slot is freed: no answer would ever come to clear it, and every
        // later connect would be told a check is still running.
        if let Ok(mut check) = CHECK.lock() {
            *check = None;
        }
        refuse(
            command,
            Some(&shown),
            &format!("DoD Studio could not start the check ({e})"),
        );
    }
}

/// Acts on a finished check: reissues the command, approved, or refuses it.
fn finish_check() {
    let Ok(mut slot) = CHECK.try_lock() else {
        return;
    };
    if slot.as_ref().is_none_or(|check| check.answer.is_none()) {
        return;
    }
    let Some(Check {
        command,
        address,
        shown,
        answer: Some(answer),
    }) = slot.take()
    else {
        return;
    };
    drop(slot);
    let line = format!("{} {shown}", command.name());
    match verdict(&answer) {
        Ok(()) => {
            let Ok(cmd) = CString::new(format!("{} {address}\n", command.name())) else {
                return;
            };
            if let Ok(mut approved) = APPROVED.lock() {
                *approved = Some((command, address.clone()));
            }
            crate::commands::console_notice(&joining_message(&address, &shown));
            unsafe {
                crate::debug::report(&format!(
                    "connect_guard: allowed `{line}` (HLTV proxy, VAC off)"
                ))
            };
            engine::client_cmd(&cmd);
        }
        Err(why) => refuse(command, Some(&shown), why),
    }
}

/// What the console shows when an HLTV proxy is joined. `shown` differs from
/// `address` when something was typed after it, which the proxy isn't given.
fn joining_message(address: &str, shown: &str) -> String {
    let left_out = if shown == address {
        ""
    } else {
        " What you typed after the address is left out."
    };
    format!("{address} is an HLTV proxy with VAC off. Joining.{left_out}\n")
}

/// `argument` is what the log and the console show of the command's
/// argument ([`shown_argument`]).
fn refuse(command: Command, argument: Option<&str>, why: &str) {
    let line = match argument {
        Some(argument) => format!("{} {argument}", command.name()),
        None => command.name().to_string(),
    };
    crate::commands::console_notice(&refusal_message(&line, why));
    unsafe { crate::debug::report(&format!("connect_guard: refused `{line}`: {why}")) };
}

/// What the console shows for a refused `line`, and `why`. It leaves out
/// `GOLDSRC_HOOKS_ALLOW_CONNECT`: an environment variable set before the game
/// starts is a developer's escape hatch, documented in `docs/vac_safety.md`,
/// not something to offer every player who hits this.
fn refusal_message(line: &str, why: &str) -> String {
    format!(
        "Refused `{line}`: {why}. With DoD Studio's hook DLL loaded, the game only \
         joins HLTV proxies that say VAC is off; joining a game server risks a VAC ban. To play \
         online, close the game and start Day of Defeat from Steam, without DoD Studio.\n"
    )
}

/// The tokens of the command's argument. The engine's own `connect` reads the
/// rest of the line (`Cmd_Args`), which `cl_enginefunc_t` doesn't offer.
/// GoldSrc's tokenizer makes `:` a token of its own, so `connect
/// 1.2.3.4:27020` arrives as `1.2.3.4`, `:`, `27020`; [`split_address`] and
/// [`typed_argument`] put them back together. Taking only the first token
/// loses the port (found live, 2026-10-05).
fn command_tokens() -> Vec<String> {
    let Some(engfuncs) = engine::engfuncs() else {
        return Vec::new();
    };
    unsafe {
        (1..(engfuncs.cmd_argc)())
            .filter_map(|i| {
                let arg = (engfuncs.cmd_argv)(i);
                (!arg.is_null()).then(|| CStr::from_ptr(arg).to_string_lossy().into_owned())
            })
            .collect()
    }
}

/// The address the tokens after the command name start with (`host`, or
/// `host:port` as the tokenizer splits it), and the first word after it, if
/// any: a person can type more than the address (`connect 1.2.3.4:27015
/// password x`). A quoted argument is one token, spaces and all (`connect
/// "1.2.3.4:27015 password x"`): its first word is the address. None when
/// there are no tokens.
fn split_address<S: AsRef<str>>(tokens: &[S]) -> Option<(String, Option<&str>)> {
    let (host, rest) = tokens.split_first()?;
    let mut words = host.as_ref().split_whitespace();
    let mut address = words.next().unwrap_or_default().to_string();
    if let Some(word) = words.next() {
        return Some((address, Some(word)));
    }
    let mut rest = rest.iter().map(AsRef::as_ref);
    let mut next = rest.next();
    if next == Some(":")
        && let Some(port) = rest.next()
        && !port.is_empty()
        && port.bytes().all(|b| b.is_ascii_digit())
    {
        address.push(':');
        address.push_str(port);
        next = rest.next();
    }
    Some((address, next))
}

/// What the log and the console show of the tokens after the command name:
/// the address, then [`HIDDEN`](crate::command_mask::HIDDEN) for anything
/// typed after it, which could be a password (#1955).
fn shown_argument<S: AsRef<str>>(tokens: &[S]) -> Option<String> {
    let (mut shown, after) = split_address(tokens)?;
    if after.is_some() {
        shown.push(' ');
        shown.push_str(crate::command_mask::HIDDEN);
    }
    Some(shown)
}

/// The characters GoldSrc's tokenizer makes a token of their own, wherever
/// they stand in an unquoted word (`docs/goldsrc_dod_quirks.md`, "Console
/// words").
const SPLITTERS: [char; 7] = ['{', '}', '(', ')', '\'', ':', ','];

/// Why `connect 1.2.3.4 27020` is refused.
const PORT_NEEDS_COLON: &str = "a number after the address looks like its port, which needs a \
                                colon before it and no space (address:port)";

/// The address [`start_check`] asks and `poll` puts back on a command line,
/// or why there is none: what was typed after it is left out, unless it looks
/// like part of a mistyped address, since the server asked would then not be
/// the one meant. A number after an address with no port is refused as its
/// port typed with a space for the colon. Where the next word starts with one
/// of [`SPLITTERS`] (`1.2.3.4:2702o`, `1.2.3.4:27020:1`), that character stays
/// on the address, so [`is_plain_address`] refuses it.
fn address_to_check<S: AsRef<str>>(tokens: &[S]) -> Result<String, &'static str> {
    let Some((mut address, after)) = split_address(tokens) else {
        return Ok(String::new());
    };
    if !address.contains(':')
        && let Some(word) = after.and_then(|text| text.split_whitespace().next())
        && word.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(PORT_NEEDS_COLON);
    }
    if let Some(splitter) = after.and_then(|word| word.chars().next())
        && SPLITTERS.contains(&splitter)
    {
        address.push(splitter);
    }
    Ok(address)
}

/// The text of the tokens after the command name, which [`decide`] and
/// [`take_approval`] go by. Tokens that are one address are joined with
/// nothing between them, as it is written. With anything after the address,
/// they are joined with spaces: the engine's own `connect` reads the line as
/// it was typed, so `lo cal` must not pass for `local`, nor `1.2.3.4 5` for an
/// approved `1.2.3.45`. None when there is no text.
fn typed_argument<S: AsRef<str>>(tokens: &[S]) -> Option<String> {
    let (_, after) = split_address(tokens)?;
    let words: Vec<&str> = tokens.iter().map(AsRef::as_ref).collect();
    if words.iter().all(|word| word.is_empty()) {
        return None;
    }
    Some(words.join(if after.is_some() { " " } else { "" }))
}

unsafe extern "C" fn wrapped_connect() {
    unsafe { guard(Command::Connect, &REAL_CONNECT) };
}

unsafe extern "C" fn wrapped_listen() {
    unsafe { guard(Command::Listen, &REAL_LISTEN) };
}

unsafe extern "C" fn wrapped_retry() {
    unsafe { guard(Command::Retry, &REAL_RETRY) };
}

unsafe extern "C" fn wrapped_reconnect() {
    unsafe { guard(Command::Reconnect, &REAL_RECONNECT) };
}

/// Reads `GOLDSRC_HOOKS_ALLOW_CONNECT`: only an explicit `1` turns the guard
/// off, so a typo or an empty value leaves it on.
pub fn allowed_by_env(value: Option<&str>) -> bool {
    value.is_some_and(|value| value.trim() == "1")
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Session = Session::None;

    #[test]
    fn connecting_to_an_address_asks_it_first() {
        for server in ["1.2.3.4:27015", "dod.example.com", "localhost", "127.0.0.1"] {
            assert_eq!(
                decide(Command::Connect, Some(server), false, NONE, false),
                Action::Check
            );
            assert_eq!(
                decide(Command::Connect, Some(server), false, Session::Hltv, true),
                Action::Check
            );
            assert_eq!(
                decide(Command::Listen, Some(server), false, NONE, false),
                Action::Check
            );
        }
    }

    #[test]
    fn the_reissued_command_goes_through() {
        assert_eq!(
            decide(Command::Connect, Some("1.2.3.4:27020"), true, NONE, false),
            Action::Allow
        );
        assert_eq!(
            decide(Command::Listen, Some("1.2.3.4:27020"), true, NONE, false),
            Action::Allow
        );
    }

    #[test]
    fn the_games_own_listen_server_is_allowed() {
        assert_eq!(
            decide(Command::Connect, Some("local"), false, NONE, false),
            Action::Allow
        );
        assert_eq!(
            decide(Command::Connect, Some(" LOCAL "), false, NONE, false),
            Action::Allow
        );
    }

    #[test]
    fn a_bare_connect_or_listen_only_prints_its_usage() {
        assert_eq!(
            decide(Command::Connect, None, false, NONE, false),
            Action::Allow
        );
        assert_eq!(
            decide(Command::Listen, None, false, NONE, false),
            Action::Allow
        );
    }

    #[test]
    fn retry_is_handed_on_since_what_it_queues_is_checked() {
        assert_eq!(
            decide(Command::Retry, None, false, NONE, false),
            Action::Allow
        );
    }

    #[test]
    fn reconnect_only_on_your_own_map_an_hltv_proxy_or_in_a_demo() {
        assert_eq!(
            decide(Command::Reconnect, None, false, NONE, false),
            Action::Refuse
        );
        assert_eq!(
            decide(Command::Reconnect, None, false, Session::Local, false),
            Action::Allow
        );
        assert_eq!(
            decide(Command::Reconnect, None, false, Session::Hltv, false),
            Action::Allow
        );
        assert_eq!(
            decide(Command::Reconnect, None, false, NONE, true),
            Action::Allow
        );
    }

    #[test]
    fn only_an_hltv_proxy_with_vac_off_is_joined() {
        let info = |server_type, vac| Ok(ServerInfo { server_type, vac });
        assert_eq!(verdict(&info(b'p', false)), Ok(()));
        assert!(
            verdict(&info(b'p', true))
                .unwrap_err()
                .contains("VAC is on")
        );
        assert!(
            verdict(&info(b'd', false))
                .unwrap_err()
                .contains("game server")
        );
        assert!(verdict(&info(b'l', false)).is_err());
        assert!(verdict(&Err(QueryError::NoAnswer)).is_err());
        assert!(verdict(&Err(QueryError::Unreadable)).is_err());
        assert!(verdict(&Err(QueryError::BadAddress("x".into()))).is_err());
    }

    #[test]
    fn an_address_split_at_its_colon_is_put_back_together() {
        assert_eq!(
            typed_argument(&["74.91.112.242", ":", "27020"]).as_deref(),
            Some("74.91.112.242:27020")
        );
        assert_eq!(typed_argument(&["local"]).as_deref(), Some("local"));
        assert_eq!(typed_argument::<&str>(&[]), None);
        assert_eq!(typed_argument(&["", ""]), None);
    }

    /// The log and the console show the address and nothing typed after
    /// it, which could be a password (#1955).
    #[test]
    fn what_is_shown_of_the_argument_is_the_address_alone() {
        assert_eq!(
            shown_argument(&["1.2.3.4", ":", "27015", "password", "hunter2"]).as_deref(),
            Some("1.2.3.4:27015 <hidden>")
        );
        assert_eq!(
            shown_argument(&["1.2.3.4", "hunter2"]).as_deref(),
            Some("1.2.3.4 <hidden>")
        );
        assert_eq!(
            shown_argument(&["74.91.112.242", ":", "27020"]).as_deref(),
            Some("74.91.112.242:27020")
        );
        // A `:` followed by no port number is not part of the address.
        assert_eq!(
            shown_argument(&["1.2.3.4", ":", "hunter2"]).as_deref(),
            Some("1.2.3.4 <hidden>")
        );
        assert_eq!(shown_argument(&["local"]).as_deref(), Some("local"));
        assert_eq!(shown_argument::<&str>(&[]), None);
        // A quoted argument arrives as one token, `:` and spaces included.
        assert_eq!(
            shown_argument(&["1.2.3.4:27015 password x"]).as_deref(),
            Some("1.2.3.4:27015 <hidden>")
        );
    }

    /// What follows the address is neither looked up with it nor put back on
    /// the command line (#2273).
    #[test]
    fn text_after_the_address_is_left_out_of_the_check() {
        for (tokens, address) in [
            (&["1.2.3.4", ":", "27015"][..], "1.2.3.4:27015"),
            (&["1.2.3.4", ":", "27015", "password", "x"], "1.2.3.4:27015"),
            (&["hltv.example.com", "x"], "hltv.example.com"),
            // Quoted: one token, `:` and spaces included.
            (&["1.2.3.4:27015"], "1.2.3.4:27015"),
            (&["1.2.3.4:27015 password x"], "1.2.3.4:27015"),
            (&["1.2.3.4:27015", "password x"], "1.2.3.4:27015"),
            // A number, but the address has its port already.
            (&["1.2.3.4", ":", "27015", "27020"], "1.2.3.4:27015"),
            (&["1.2.3.4:27015", "27020"], "1.2.3.4:27015"),
        ] {
            let checked = address_to_check(tokens).unwrap();
            assert_eq!(checked, address, "{tokens:?}");
            assert!(is_plain_address(&checked), "{tokens:?}");
        }
    }

    /// `connect 1.2.3.4 27020` means port 27020, so the server on the default
    /// port is not asked in its place, and the refusal says what to type.
    #[test]
    fn a_port_typed_without_its_colon_is_refused() {
        for tokens in [
            &["1.2.3.4", "27020"][..],
            &["1.2.3.4", "27020", "password", "x"],
            &["hltv.example.com", "27020"],
            // Quoted: one token, or a second one of its own.
            &["1.2.3.4 27020"],
            &["1.2.3.4", "27020 x"],
        ] {
            assert_eq!(
                address_to_check(tokens),
                Err(PORT_NEEDS_COLON),
                "{tokens:?}"
            );
        }
    }

    /// A mistyped address is refused, not cut down to one that reads well.
    #[test]
    fn an_address_with_a_broken_port_is_not_checked() {
        for tokens in [
            &["1.2.3.4", ":"][..],
            &["1.2.3.4", ":", "2702o"],
            &["1.2.3.4", ":", "27020", ":", "1"],
            &["1.2.3.4", ",", "5"],
            &["1.2.3.4 :27020"],
            &["1.2.3.4;quit"],
            &["", "1.2.3.4"],
            &[" "],
        ] {
            let checked = address_to_check(tokens).unwrap();
            assert!(!is_plain_address(&checked), "{tokens:?}: {checked}");
        }
    }

    /// Text after `local` or after an approved address still asks the server
    /// first, even where the pieces glued together read `local` or that
    /// address: the engine's own `connect` is handed the line as typed.
    #[test]
    fn text_after_the_address_never_goes_straight_to_the_engine() {
        for tokens in [["local", "x"], ["lo", "cal"]] {
            let typed = typed_argument(&tokens);
            assert_eq!(
                decide(Command::Connect, typed.as_deref(), false, NONE, false),
                Action::Check,
                "{tokens:?}"
            );
        }
        let takes = |approved: &str, tokens: &[&str]| {
            *APPROVED.lock().unwrap() = Some((Command::Connect, approved.to_string()));
            take_approval(Command::Connect, typed_argument(tokens).as_deref())
        };
        for (approved, tokens) in [
            ("1.2.3.4:27020", &["1.2.3.4", ":", "27020", "x"][..]),
            ("1.2.3.45", &["1.2.3.4", "5"]),
            ("1.2.3.4:27015", &["1.2.3.4", ":", "270", "15"]),
            ("hltv.example.com", &["hltv.example.co", "m"]),
            // Quoted, with a space of its own.
            ("1.2.3.4", &[" 1.2.3.4"]),
            ("1.2.3.4:27015", &["1.2.3.4", ":27015"]),
        ] {
            assert!(!takes(approved, tokens), "{tokens:?} for {approved}");
        }
        // What `poll` reissues, as the tokenizer hands it over.
        for (approved, tokens) in [
            ("1.2.3.4:27020", &["1.2.3.4", ":", "27020"][..]),
            ("hltv.example.com", &["hltv.example.com"]),
        ] {
            assert!(takes(approved, tokens), "{tokens:?} for {approved}");
        }
    }

    #[test]
    fn joining_says_when_something_typed_is_left_out() {
        assert_eq!(
            joining_message("1.2.3.4:27020", "1.2.3.4:27020"),
            "1.2.3.4:27020 is an HLTV proxy with VAC off. Joining.\n"
        );
        let message = joining_message("1.2.3.4:27020", "1.2.3.4:27020 <hidden>");
        assert!(message.ends_with("What you typed after the address is left out.\n"));
    }

    #[test]
    fn only_a_plain_address_is_put_back_on_a_command_line() {
        for ok in ["1.2.3.4:27020", "hltv.example.com", "my-proxy_1:27020"] {
            assert!(is_plain_address(ok), "{ok}");
        }
        for bad in [
            "",
            "1.2.3.4;quit",
            "a b",
            "\"a\"",
            "1.2.3.4\nquit",
            "1.2.3.4:",
        ] {
            assert!(!is_plain_address(bad), "{bad:?}");
        }
    }

    #[test]
    fn commands_are_matched_by_name_ignoring_case() {
        assert_eq!(Command::from_name(b"connect"), Some(Command::Connect));
        assert_eq!(Command::from_name(b"Connect"), Some(Command::Connect));
        assert_eq!(Command::from_name(b"RECONNECT"), Some(Command::Reconnect));
        assert_eq!(Command::from_name(b"retry"), Some(Command::Retry));
        assert_eq!(Command::from_name(b"listen"), Some(Command::Listen));
        assert_eq!(Command::from_name(b"disconnect"), None);
        assert_eq!(Command::from_name(b"connect_x"), None);
        for command in [
            Command::Connect,
            Command::Listen,
            Command::Retry,
            Command::Reconnect,
        ] {
            assert_eq!(Command::from_name(command.name().as_bytes()), Some(command));
        }
    }

    #[test]
    fn only_an_explicit_1_turns_the_guard_off() {
        assert!(allowed_by_env(Some("1")));
        assert!(allowed_by_env(Some(" 1 ")));
        assert!(!allowed_by_env(None));
        assert!(!allowed_by_env(Some("")));
        assert!(!allowed_by_env(Some("0")));
        assert!(!allowed_by_env(Some("true")));
    }

    #[test]
    fn the_refusal_names_the_command_the_reason_and_the_way_out() {
        let message = refusal_message("connect 1.2.3.4:27015", "it is a game server");
        assert!(message.contains("`connect 1.2.3.4:27015`: it is a game server."));
        assert!(message.contains("HLTV"));
        assert!(message.contains("VAC"));
        assert!(message.contains("from Steam"));
        // The developer's env var stays out of a player's console.
        assert!(!message.contains(ALLOW_ENV));
        assert!(message.ends_with('\n'));
        assert!(
            crate::commands::notice_line(&message)
                .starts_with("[DoD Studio] Refused `connect 1.2.3.4:27015`")
        );
    }

    /// A check whose thread didn't start refuses the server, as any failed
    /// check does, and frees the slot (#2168): the next connect starts a
    /// check of its own instead of being told one is still running.
    #[test]
    fn a_check_whose_thread_did_not_start_frees_the_slot() {
        let check = || {
            start_check(
                Command::Connect,
                "127.0.0.1:27020".to_string(),
                "127.0.0.1:27020".to_string(),
            )
        };
        let ((), refused) = crate::threads::failing(check);
        assert_eq!(refused, 1);
        assert!(CHECK.lock().unwrap().is_none());
        let ((), refused) = crate::threads::failing(check);
        assert_eq!(refused, 1, "the next connect started a check");
        assert!(CHECK.lock().unwrap().is_none());
    }
}
