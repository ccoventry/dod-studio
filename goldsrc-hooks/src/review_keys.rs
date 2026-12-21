//! The review's on-screen panel and answer keys (#660): while
//! `ds_demo_review` plays a highlight, a small box on the game screen says
//! which one it is and lists the keys that answer it, so an answer doesn't
//! need the ESC menu, nor waiting for the highlight to end (#1141). Its
//! header (`review_header`, #1437) says which highlight, whose, the kill
//! range, with the scan's range in grey beside it when it was changed, and
//! the whole note (#1399; display only: E's form changes them), in two
//! colours: labels in orange, values in white, the answer in green, yellow
//! or red. Then it lists the highlight's kills, time, victim and weapon,
//! with the next one to come in the key colour behind a `>` (#1140), under
//! a line with the demo player's clock now, so a kill's time says how soon
//! it comes.
//!
//! ## The keys
//!
//! One key for each of the Review tab's buttons, in its order ([`KEYS_LIST`]):
//! Y Yes, M Maybe, N No, R Replay, B Back, Space Next, S Stop. Next has no
//! letter of its own (N is No), so it takes Space, the "press Space to go
//! on" key, which only skips: B brings the highlight back. E opens a small
//! form for the kill range and the note over the demo ([`FORM_KEY`],
//! `review_form`, #1139); while it shows, its boxes take every key, and the
//! answer keys do nothing. X turns X-ray on and off ([`XRAY_KEY`]): back to
//! the `ds_spec_xray_show` value it last had on, or `1`. Up and Down play
//! the highlight one step faster or slower ([`SPEED_KEYS`], `review_speed`,
//! #1437). PgDn and PgUp jump to the first highlight of the next or previous
//! demo, skipping the rest unanswered ([`DEMO_KEYS`], #1601). ESC brings up the
//! menu as always, and the review opens the DoD Studio window on its Review
//! tab with it, whose boxes hold the same two: vgui2 takes ESC before any
//! client hook sees it (seen live on PRE), so the review watches the menu
//! come up instead (`review::poll`). The keys are taken while the review
//! has a highlight loading, playing or waiting at its end for an answer
//! ([`MODE`]) and `ds_ui_review_keys` is on; at any other time every key goes
//! to the game as before. A taken key never reaches its bind (Y is
//! `messagemode`, Space `+jump` and S `+moveback` in DoD's default config).
//!
//! For [`review::LOCKOUT`](crate::review) after a highlight starts playing
//! (after an answer, Replay, Back or Next too, since each starts one) the
//! keys that answer or move between highlights (Y, M, N, R, B, Space, PgUp,
//! PgDn) are
//! taken but do nothing, and the box greys them ([`KeyMode::Lockout`]): a
//! double press on the last highlight's answer can't answer the next one
//! before it's been seen (#1141). Taken, not passed on, so that second press
//! doesn't open chat or jump either. X, Up and Down, S and E work through it
//! ([`Action::acts_in_lockout`], #1744): none of them can answer a highlight
//! by accident, and the start of a clip is when X-ray or the speed is
//! wanted. While a highlight loads every key is taken and does nothing
//! ([`KeyMode::Locked`]).
//!
//! The keys come through `client.dll`'s `HUD_Key_Event` (slot 34 of its
//! `cldll_func_t` table), which returns 0 to swallow a key. The engine's
//! `Key_Event` asks it only while keys go to the game (`key_dest ==
//! key_game`: pre-Anniversary `hw.dll` `+0x61716`, 25th Anniversary
//! `+0x1d757c`), and only after vgui2 has passed the key on
//! (`ClientDLL_Key_Event`, `+0xb960` / `+0x1971b0`). So a key typed in the
//! console, in chat (`messagemode`) or in any box of the game's windows
//! never gets here, and can't answer. No bind is written: the game saves
//! binds into `config.cfg`, which is the user's.
//!
//! Once a key's press is taken, the rest of that press is too: its
//! autorepeat and its release, even after the answer has moved the review
//! on, so holding Y a moment too long doesn't open chat on the next
//! highlight ([`HELD`]).
//!
//! That release doesn't always come here: a press that moves the review to
//! another demo runs `viewdemo`, which brings up the menu and the DoD Studio
//! window, and the last answer opens the Review tab, so a key let go a moment
//! later goes to vgui2. Its bit then swallowed the key's next press, the
//! first one on the next highlight, as the rest of the old one (#1320). So
//! a bit is dropped once two polls in a row find its key up on the keyboard
//! ([`forget_released`]): one frame is left for a release already on its way
//! to clear it as usual. A release later still then reaches the bind
//! (`-jump` for Space), which does nothing. A key a tool posts to the window
//! is up on the keyboard the whole time, so after that drop its posted
//! autorepeat would count as new presses. The dropped key waits in
//! [`UNSEEN_UP`], where a down is still the rest of the press while the key
//! hasn't been pressed on the keyboard for the game and the downs keep
//! coming, even once the review has ended ([`posted_repeat`], #1758).
//!
//! ## Threads
//!
//! `HUD_Key_Event` and `HUD_Redraw` run on the engine's thread, every key
//! and every frame. They read atomics and an `RwLock` the review's poll
//! writes on the same thread; the answer itself runs from the next poll
//! ([`take_pending`]), outside the key handler. When the fallback timer
//! thread runs the poll instead, the key handler and the poll each clear
//! or set only their own bits of [`HELD`] and [`UNSEEN_UP`] (`fetch_and`,
//! `fetch_or`), so neither undoes the other; the per-key times and counts
//! are plain loads and stores, where a lost update only shifts one log
//! line's count or one hold's end by a frame.

#![cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "the draw and key hook are 32-bit only")
)]

use std::sync::RwLock;
use std::sync::atomic::{AtomicU8, AtomicU32, Ordering};

use crate::names::console_name;
use crate::setting::Setting;

/// `ds_ui_review_keys 1` (default): while a highlight plays and at its end,
/// Y, M, N, R, B, Space or S answer it on the game screen, E opens the kill
/// range and note form (#1139), X turns X-ray on or off, and at its end the
/// review waits there instead of opening the Review tab, which ESC opens.
/// `0` opens the tab at each end, as before #660.
pub static KEYS: Setting = Setting::new(console_name!("ui_review_keys"), true);
/// `ds_ui_review_info 1` (default): while a highlight loads and plays, the
/// box on screen says which one it is, with the answer keys while
/// `ds_ui_review_keys` is on. The answer keys' box shows at a highlight's end
/// either way; with this off, the keys still answer while a highlight plays,
/// only unseen.
pub static INFO: Setting = Setting::new(console_name!("ui_review_info"), true);

/// What a key asks the review to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Yes,
    Maybe,
    No,
    Replay,
    Back,
    Next,
    Stop,
    /// Opens the kill range and note form (#1139).
    Form,
    /// Turns X-ray on or off.
    Xray,
    /// Plays the highlight one step faster or slower (#1437).
    Faster,
    Slower,
    /// The first highlight of the next or previous demo (#1601).
    NextDemo,
    PreviousDemo,
}

impl Action {
    fn code(self) -> u32 {
        self as u32 + 1
    }

    fn from_code(code: u32) -> Option<Action> {
        all_keys().map(|k| k.action).find(|a| a.code() == code)
    }

    /// Whether the key acts during the lockout after a highlight starts
    /// (#1744): the ones that answer or move between highlights wait it out.
    pub(crate) fn acts_in_lockout(self) -> bool {
        match self {
            Action::Xray | Action::Faster | Action::Slower | Action::Stop | Action::Form => true,
            Action::Yes
            | Action::Maybe
            | Action::No
            | Action::Replay
            | Action::Back
            | Action::Next
            | Action::NextDemo
            | Action::PreviousDemo => false,
        }
    }
}

/// One key: the engine's key number, its name on the box, the button's word
/// and what it does.
pub(crate) struct Key {
    code: i32,
    pub label: &'static str,
    pub word: &'static str,
    action: Action,
}

/// The keys, in the Review tab's button order (`ui/Review.res`), which the
/// box lists them in too. The engine's key number for a letter is its
/// lower-case ASCII code, for Space 32.
pub(crate) const KEYS_LIST: [Key; 7] = [
    key(b'y', "Y", "Yes", Action::Yes),
    key(b'm', "M", "Maybe", Action::Maybe),
    key(b'n', "N", "No", Action::No),
    key(b'r', "R", "Replay", Action::Replay),
    key(b'b', "B", "Back", Action::Back),
    key(b' ', "Space", "Next", Action::Next),
    key(b's', "S", "Stop", Action::Stop),
];

const fn key(code: u8, label: &'static str, word: &'static str, action: Action) -> Key {
    Key {
        code: code as i32,
        label,
        word,
        action,
    }
}

/// E: the kill range and note form (#1139). Not a Review tab button (the tab
/// has the boxes themselves), so not in [`KEYS_LIST`]; E is `+use`, which
/// does nothing in a demo.
pub(crate) const FORM_KEY: Key = key(b'e', "E", "kill range and note", Action::Form);
/// X: X-ray on or off. Not a Review tab button either; the box says whether
/// it is on.
pub(crate) const XRAY_KEY: Key = key(b'x', "X", "X-ray", Action::Xray);

/// The engine's key numbers for the Up and Down arrows (`K_UPARROW`,
/// `K_DOWNARROW` in the SDK's `keydefs.h`).
const KEY_UP_ARROW: i32 = 128;
const KEY_DOWN_ARROW: i32 = 129;

/// Up and Down: one step faster or slower (#1437). DoD's default config binds
/// them to `+forward` and `+back`, which move an HLTV demo's free-roaming
/// camera; a review highlight holds the camera in first person on its
/// player, and the keys are swallowed only while one is on. HLAE binds
/// neither. Rebinding: `ds_demo_review faster` and `slower` do the
/// same from any bind.
pub(crate) const SPEED_KEYS: [Key; 2] = [
    Key {
        code: KEY_UP_ARROW,
        label: "Up",
        word: "faster",
        action: Action::Faster,
    },
    Key {
        code: KEY_DOWN_ARROW,
        label: "Down",
        word: "slower",
        action: Action::Slower,
    },
];

/// The engine's key numbers for Page Down and Page Up (`K_PGDN`, `K_PGUP` in
/// the SDK's `keydefs.h`).
const KEY_PAGE_DOWN: i32 = 149;
const KEY_PAGE_UP: i32 = 150;

/// PgDn and PgUp: the first highlight of the next or previous demo (#1601),
/// down the queue as PgDn goes down a page. DoD's default config binds them
/// to `+lookdown` and `+lookup`, which do nothing to a review highlight's
/// first-person camera; a user's own bind (a movie config's record and
/// pause) waits while a review highlight is on, as every key here does.
/// HLAE binds neither. Rebinding: `ds_demo_review next demo` and `back demo`
/// do the same from any bind.
pub(crate) const DEMO_KEYS: [Key; 2] = [
    Key {
        code: KEY_PAGE_DOWN,
        label: "PgDn",
        word: "next demo",
        action: Action::NextDemo,
    },
    Key {
        code: KEY_PAGE_UP,
        label: "PgUp",
        word: "previous demo",
        action: Action::PreviousDemo,
    },
];

/// Every key the review takes: the buttons' in order, then [`FORM_KEY`],
/// [`XRAY_KEY`], the [`SPEED_KEYS`] and the [`DEMO_KEYS`].
fn all_keys() -> impl Iterator<Item = &'static Key> {
    KEYS_LIST
        .iter()
        .chain([&FORM_KEY, &XRAY_KEY])
        .chain(SPEED_KEYS.iter())
        .chain(DEMO_KEYS.iter())
}

/// The action a key stands for, and its place in [`all_keys`], which is its
/// bit in [`HELD`].
fn action_for(key: i32) -> Option<(usize, Action)> {
    all_keys()
        .enumerate()
        .find(|(_, k)| k.code == key)
        .map(|(i, k)| (i, k.action))
}

/// Whether the answer keys are the review's now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum KeyMode {
    /// Every key is the game's: no review highlight on, or
    /// `ds_ui_review_keys 0`.
    #[default]
    Off,
    /// The keys are taken but do nothing: a highlight is loading, or the
    /// kill range and note form shows.
    Locked,
    /// A key answers.
    Live,
    /// A highlight has only just started (#1141's lockout): the keys are
    /// taken, and only those [`Action::acts_in_lockout`] says act (#1744).
    Lockout,
}

impl KeyMode {
    fn code(self) -> u8 {
        self as u8
    }

    fn from_code(code: u8) -> KeyMode {
        match code {
            1 => KeyMode::Locked,
            2 => KeyMode::Live,
            3 => KeyMode::Lockout,
            _ => KeyMode::Off,
        }
    }

    /// Whether a key's action runs in this mode.
    pub(crate) fn acts(self, action: Action) -> bool {
        match self {
            KeyMode::Live => true,
            KeyMode::Lockout => action.acts_in_lockout(),
            KeyMode::Off | KeyMode::Locked => false,
        }
    }
}

/// The [`KeyMode`], set by the review's poll every frame.
static MODE: AtomicU8 = AtomicU8::new(0);
/// The action a key asked for, for the next poll; 0 for none.
static PENDING: AtomicU32 = AtomicU32::new(0);
/// One bit per key in [`KEYS_LIST`] whose press was taken and not yet
/// released.
static HELD: AtomicU32 = AtomicU32::new(0);

/// How many keys the review takes: [`all_keys`]' length.
const KEY_COUNT: usize = KEYS_LIST.len() + 2 + SPEED_KEYS.len() + DEMO_KEYS.len();

/// The keys whose held bit [`forget_released`] dropped while the game saw no
/// release: the next down of one is weighed by [`posted_repeat`] (#1758).
static UNSEEN_UP: AtomicU32 = AtomicU32::new(0);
/// Per key (its place in [`all_keys`]): when it entered [`UNSEEN_UP`] or the
/// last down [`posted_repeat`] swallowed, in [`Inputs::now_ms`]; moved on by
/// the time the game couldn't take keys ([`end_posted_holds`]).
static POSTED_AT: [AtomicU32; KEY_COUNT] = [const { AtomicU32::new(0) }; KEY_COUNT];
/// Per key: the downs swallowed as one posted hold, for its log line.
static POSTED_COUNT: [AtomicU32; KEY_COUNT] = [const { AtomicU32::new(0) }; KEY_COUNT];
/// Per key: when the hold's first down was swallowed, for its log line.
static POSTED_SINCE: [AtomicU32; KEY_COUNT] = [const { AtomicU32::new(0) }; KEY_COUNT];
/// The keys with a [`POSTED_COUNT`] not yet logged as ended, so the poll
/// looks at none while no posted hold has been seen.
static COUNTED: AtomicU32 = AtomicU32::new(0);
/// The keys whose posted hold has had its first log line.
static LOGGED: AtomicU32 = AtomicU32::new(0);
/// When the poll last ran, in [`Inputs::now_ms`].
static LAST_POLL: AtomicU32 = AtomicU32::new(0);
/// The held keys found up at the last poll, whose release may still be on
/// its way.
static UP_ONCE: AtomicU32 = AtomicU32::new(0);

/// What happens to one key event, given the [`KeyMode`] and which taken keys
/// are still down. Returns whether the key is swallowed, the action to run,
/// and the new held set.
fn decide(down: bool, key: i32, mode: KeyMode, held: u32) -> (bool, Option<Action>, u32) {
    let Some((index, action)) = action_for(key) else {
        return (false, None, held);
    };
    let bit = 1u32 << index;
    if held & bit != 0 {
        // The rest of a press already taken: autorepeat or the release. A
        // held X never toggles X-ray twice, lockout or not.
        let held = if down { held } else { held & !bit };
        return (true, None, held);
    }
    if down && mode != KeyMode::Off {
        (true, mode.acts(action).then_some(action), held | bit)
    } else {
        (false, None, held)
    }
}

/// What the key handler and the poll ask of the world outside: the clock,
/// the keyboard and the hook log. The game's is [`System`]; the tests pass a
/// fake, so they don't read the real keyboard.
trait Inputs {
    /// Milliseconds on a clock that wraps after 49 days, which the
    /// `wrapping_sub` of its callers handles.
    fn now_ms(&self) -> u32;
    /// Whether the key is down on the keyboard now ([`key_is_down`]).
    fn is_down(&self, key: i32) -> bool;
    /// Whether the key was pressed on the keyboard for the game since the
    /// last look ([`key_pressed`]).
    fn pressed(&self, key: i32) -> bool;
    fn report(&self, line: &str);
}

/// The game's clock, keyboard and hook log.
struct System;

impl Inputs for System {
    fn now_ms(&self) -> u32 {
        static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        START
            .get_or_init(std::time::Instant::now)
            .elapsed()
            .as_millis() as u32
    }

    fn is_down(&self, key: i32) -> bool {
        key_is_down(key)
    }

    fn pressed(&self, key: i32) -> bool {
        // Asked first, so a press typed in another window is used up here
        // rather than counted once the game comes back to the front.
        key_pressed(key) && crate::behind_imports::game_in_front()
    }

    fn report(&self, line: &str) {
        unsafe { crate::debug::report(line) };
    }
}

/// `HUD_Key_Event`'s check: `true` swallows the key. A key that isn't one of
/// ours costs a lookup in [`all_keys`]; one of ours a few atomic loads, and a
/// keyboard query only while it is in [`UNSEEN_UP`].
pub fn key_event(down: i32, key: i32) -> bool {
    key_event_with(&System, down != 0, key)
}

fn key_event_with(inputs: &impl Inputs, down: bool, key: i32) -> bool {
    let Some((index, _)) = action_for(key) else {
        return false;
    };
    let bit = 1u32 << index;
    if UNSEEN_UP.load(Ordering::Relaxed) & bit != 0 {
        let now = inputs.now_ms();
        let since = now.wrapping_sub(POSTED_AT[index].load(Ordering::Relaxed));
        if posted_repeat(down, since, || inputs.pressed(key)) {
            POSTED_AT[index].store(now, Ordering::Relaxed);
            if POSTED_COUNT[index].fetch_add(1, Ordering::Relaxed) == 0 {
                POSTED_SINCE[index].store(now, Ordering::Relaxed);
            }
            COUNTED.fetch_or(bit, Ordering::Relaxed);
            return true;
        }
        // Clears only this key's bit: the poll may add another meanwhile.
        UNSEEN_UP.fetch_and(!bit, Ordering::Relaxed);
    }
    let mode = KeyMode::from_code(MODE.load(Ordering::Relaxed));
    let before = HELD.load(Ordering::Relaxed);
    let (swallow, action, after) = decide(down, key, mode, before);
    // Only this key's bit changes, set or cleared on its own (Threads).
    if after & !before != 0 {
        HELD.fetch_or(after & !before, Ordering::Relaxed);
    }
    if before & !after != 0 {
        HELD.fetch_and(!(before & !after), Ordering::Relaxed);
    }
    if let Some(action) = action {
        PENDING.store(action.code(), Ordering::Release);
    }
    swallow
}

/// Forgets every taken key still down: called as the kill range and note
/// form takes the keyboard (#1139). Their releases go to the form's boxes,
/// never here, so a kept bit would swallow that key's next press.
pub(crate) fn forget_held() {
    HELD.store(0, Ordering::Relaxed);
    UNSEEN_UP.store(0, Ordering::Relaxed);
}

/// How long a key in [`UNSEEN_UP`] waits for the next down of a posted hold
/// before its next down counts as a new press. Windows' longest autorepeat
/// delay is 1 s (the Keyboard control panel's slowest setting), and a key
/// enters the set at least two frames after its first down, so a tool that
/// posts the system's autorepeat sends its next down within this (#1758).
const POSTED_HOLD_GAP_MS: u32 = 1500;

/// The most of one frame that counts towards [`POSTED_HOLD_GAP_MS`]: a demo
/// load stops the frames, and the downs a tool posted meanwhile wait in the
/// window's queue, so a load longer than the gap would end the hold.
const MAX_FRAME_MS: u32 = 250;

/// Whether a down for a key in [`UNSEEN_UP`] is the rest of a posted hold:
/// `true` swallows it and keeps the key in the set, `false` takes the key out
/// and lets the event through to [`decide`].
///
/// A tool that posts keys to the window (AutoHotkey's `ControlSend`, a macro
/// pad's software) never holds the key down on the keyboard, so after
/// [`forget_released`] dropped the press's held bit, its autorepeat would
/// count as new presses: a held X posted that way toggled X-ray every couple
/// of frames (#1758). It is a repeat only while all of these hold:
/// - a down: a release, posted or real, ends the hold;
/// - the last down of the hold came within [`POSTED_HOLD_GAP_MS`]
///   (`since_ms`, the time the game couldn't take keys left out): a tool's
///   next press after a pause, with no release posted in between, counts;
/// - `pressed` says the key hasn't been pressed on the keyboard since the
///   last look: a real press after a release the game missed (#1320) counts,
///   a quick tap already let go included ([`key_pressed`]).
///
/// The review's [`KeyMode`] doesn't matter: a held answer key a tool posts
/// stays one press after the review ends, rather than its repeats opening
/// chat or jumping, and the gap bounds how long.
fn posted_repeat(down: bool, since_ms: u32, pressed: impl FnOnce() -> bool) -> bool {
    down && since_ms <= POSTED_HOLD_GAP_MS && !pressed()
}

/// The keys of [`UNSEEN_UP`] whose posted hold is over by the poll's look:
/// no down for longer than [`POSTED_HOLD_GAP_MS`], or pressed on the
/// keyboard since the last look. `since_ms` gives each key's time since its
/// last down (by its place in [`all_keys`]).
fn ended_holds(unseen: u32, since_ms: impl Fn(usize) -> u32, pressed: impl Fn(i32) -> bool) -> u32 {
    all_keys()
        .enumerate()
        .filter(|(i, k)| {
            unseen & (1 << i) != 0 && (since_ms(*i) > POSTED_HOLD_GAP_MS || pressed(k.code))
        })
        .fold(0, |ended, (i, _)| ended | 1 << i)
}

/// How much of the time since the last poll the posted holds' clock skips:
/// all of it while a highlight loads (`Locked`, the keys do nothing), and
/// anything past [`MAX_FRAME_MS`] of a long frame.
fn paused_ms(frame_ms: u32, mode: KeyMode) -> u32 {
    if mode == KeyMode::Locked {
        frame_ms
    } else {
        frame_ms.saturating_sub(MAX_FRAME_MS)
    }
}

/// The Windows virtual-key code of an engine key number: a letter's is its
/// upper-case ASCII code, Space's 0x20, the arrows' `VK_UP` and `VK_DOWN`,
/// Page Up's `VK_PRIOR` and Page Down's `VK_NEXT`.
fn virtual_key(key: i32) -> Option<i32> {
    match key {
        KEY_UP_ARROW => return Some(0x26),
        KEY_DOWN_ARROW => return Some(0x28),
        KEY_PAGE_UP => return Some(0x21),
        KEY_PAGE_DOWN => return Some(0x22),
        _ => {}
    }
    match u8::try_from(key).ok()? {
        c @ b'a'..=b'z' => Some(i32::from(c.to_ascii_uppercase())),
        b' ' => Some(0x20),
        _ => None,
    }
}

/// The bits of `held` whose key `is_down` says is up.
fn up_now(held: u32, is_down: impl Fn(i32) -> bool) -> u32 {
    all_keys()
        .enumerate()
        .filter(|(i, k)| held & (1 << i) != 0 && !is_down(k.code))
        .fold(0, |up, (i, _)| up | 1 << i)
}

/// One poll's look at the held keys: the bits to drop, up now and at the
/// last poll too, and the bits up for the first time, for the next poll.
fn released(held: u32, up_before: u32, is_down: impl Fn(i32) -> bool) -> (u32, u32) {
    let up = up_now(held, is_down);
    let drop = up & up_before;
    (drop, up & !drop)
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetAsyncKeyState(key: i32) -> i16;
}

/// Whether the key is down on the keyboard now, whichever window has it. A
/// key with no virtual-key code counts as down, so its bit waits for its
/// release as before. Each query also clears the key's pressed-since bit
/// ([`key_pressed`]); a key enters [`UNSEEN_UP`] only after two of these
/// found it up, so the press that took it no longer reads as a new one there.
fn key_is_down(key: i32) -> bool {
    // Safety: a plain query; the high bit is set while the key is down.
    virtual_key(key).is_none_or(|vk| unsafe { GetAsyncKeyState(vk) } < 0)
}

/// Whether the key is down on the keyboard now or was pressed since the last
/// query of it: `GetAsyncKeyState`'s low bit, so a real tap let go before
/// the engine handled its down still counts (#1758). A key a tool posts to
/// the window sets neither. Windows documents the low bit as shared: another
/// program's query of the key can take it first, and then a tap that fits
/// between two frames is swallowed once (#1799). A key with no virtual-key
/// code counts as pressed, so it never enters a posted hold.
fn key_pressed(key: i32) -> bool {
    // Safety: a plain query.
    virtual_key(key).is_none_or(|vk| unsafe { GetAsyncKeyState(vk) } as u16 & 0x8001 != 0)
}

/// Drops the [`HELD`] bit of every taken key found up at two polls in a row
/// (#1320), whose release went to the menu or a loading demo instead of
/// here, and ends the posted holds [`ended_holds`] finds over (#1758).
/// Called every frame by the review's poll; a clock read and four atomic
/// loads while no taken key is down and no posted hold is on. The drop
/// clears only its own bits, so a press taken meanwhile (from the fallback
/// timer thread's poll) keeps its bit.
pub(crate) fn forget_released() {
    forget_released_with(&System);
}

fn forget_released_with(inputs: &impl Inputs) {
    end_posted_holds(inputs);
    report_posted_holds(inputs);
    let held = HELD.load(Ordering::Relaxed);
    if held == 0 {
        UP_ONCE.store(0, Ordering::Relaxed);
        return;
    }
    let (drop, up) = released(held, UP_ONCE.load(Ordering::Relaxed), |k| inputs.is_down(k));
    UP_ONCE.store(up, Ordering::Relaxed);
    if drop == 0 {
        return;
    }
    let now = inputs.now_ms();
    for (i, _) in all_keys().enumerate().filter(|(i, _)| drop & (1 << i) != 0) {
        POSTED_AT[i].store(now, Ordering::Relaxed);
    }
    // Into the set before out of HELD, so a key handler on the other thread
    // never finds the key in neither and takes a posted repeat as a press.
    UNSEEN_UP.fetch_or(drop, Ordering::Relaxed);
    HELD.fetch_and(!drop, Ordering::Relaxed);
    inputs.report(&format!(
        "review_keys: {} is up but its release hasn't reached the game; its next real press, \
         or a down after a pause, counts (#1320, #1758)",
        key_names(drop)
    ));
}

/// Takes out of [`UNSEEN_UP`] every key whose posted hold is over, after
/// moving its clock on past the time the game couldn't take keys
/// ([`paused_ms`]).
fn end_posted_holds(inputs: &impl Inputs) {
    let now = inputs.now_ms();
    let frame = now.wrapping_sub(LAST_POLL.swap(now, Ordering::Relaxed));
    let unseen = UNSEEN_UP.load(Ordering::Relaxed);
    if unseen == 0 {
        return;
    }
    let paused = paused_ms(frame, KeyMode::from_code(MODE.load(Ordering::Relaxed)));
    if paused != 0 {
        for (i, _) in all_keys()
            .enumerate()
            .filter(|(i, _)| unseen & (1 << i) != 0)
        {
            // Never past now: a down swallowed during the frame already
            // stored a later time than the frame's start, and a time ahead
            // of the clock would read as long ago through `wrapping_sub`,
            // ending the hold at every frame of a load (seen in game).
            let at = POSTED_AT[i].load(Ordering::Relaxed);
            let moved = at.wrapping_add(paused.min(now.wrapping_sub(at)));
            // A down stored meanwhile wins: it is the later time.
            let _ = POSTED_AT[i].compare_exchange(at, moved, Ordering::Relaxed, Ordering::Relaxed);
        }
    }
    let since = |i: usize| now.wrapping_sub(POSTED_AT[i].load(Ordering::Relaxed));
    let ended = ended_holds(unseen, since, |k| inputs.pressed(k));
    if ended != 0 {
        UNSEEN_UP.fetch_and(!ended, Ordering::Relaxed);
    }
}

/// Logs a posted hold once as it starts being swallowed and once as it ends,
/// with how many downs it took and for how long, instead of one line per
/// down (#873, #1758). One that ends before the poll saw it start gets a
/// single line.
fn report_posted_holds(inputs: &impl Inputs) {
    let counted = COUNTED.load(Ordering::Relaxed);
    if counted == 0 {
        return;
    }
    let unseen = UNSEEN_UP.load(Ordering::Relaxed);
    let logged = LOGGED.load(Ordering::Relaxed);
    let started = counted & unseen & !logged;
    if started != 0 {
        LOGGED.fetch_or(started, Ordering::Relaxed);
        inputs.report(&format!(
            "review_keys: {} keeps coming with the key up on the keyboard (a tool posting it?); \
             its repeats are taken as the one press (#1758)",
            key_names(started)
        ));
    }
    for (i, key) in all_keys().enumerate() {
        let bit = 1u32 << i;
        if counted & bit == 0 || unseen & bit != 0 {
            continue;
        }
        COUNTED.fetch_and(!bit, Ordering::Relaxed);
        LOGGED.fetch_and(!bit, Ordering::Relaxed);
        let downs = POSTED_COUNT[i].swap(0, Ordering::Relaxed);
        // From its first swallowed down to its last, not to when the poll
        // found it over (up to the gap later).
        let last = POSTED_AT[i].load(Ordering::Relaxed);
        let seconds =
            f64::from(last.wrapping_sub(POSTED_SINCE[i].load(Ordering::Relaxed))) / 1000.0;
        inputs.report(&posted_hold_end_line(
            key.label,
            downs,
            seconds,
            logged & bit != 0,
        ));
    }
}

/// The hook log's line for a posted hold that ended. `downs` counts the key
/// events `HUD_Key_Event` was asked about, which is not always the number
/// of messages the tool posted: one pre-Anniversary run counted 240 for 121
/// posted downs, the next 120, as both builds' other runs did.
fn posted_hold_end_line(label: &str, downs: u32, seconds: f64, start_logged: bool) -> String {
    let events = if downs == 1 {
        "key-down event"
    } else {
        "key-down events"
    };
    if start_logged {
        format!(
            "review_keys: {label}'s posted hold ended after {seconds:.1} s; {downs} {events} taken as one press (#1758)"
        )
    } else {
        format!(
            "review_keys: {label} came with the key up on the keyboard (a tool posting it?); {downs} {events} over {seconds:.1} s taken as one press (#1758)"
        )
    }
}

/// The labels of the keys in `bits`, joined by commas.
fn key_names(bits: u32) -> String {
    all_keys()
        .enumerate()
        .filter(|(i, _)| bits & (1 << i) != 0)
        .map(|(_, k)| k.label)
        .collect::<Vec<_>>()
        .join(", ")
}

/// The action a key asked for since the last poll.
pub(crate) fn take_pending() -> Option<Action> {
    Action::from_code(PENDING.swap(0, Ordering::AcqRel))
}

/// What the box shows: its header, or its header and the keys.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Panel {
    /// The lines above the kills (`review_header`, #1437): which highlight,
    /// whose, the kill range, the note and the clock; empty hides the box.
    pub header: Vec<crate::review_header::Line>,
    /// A line in plain text under the header ("Loading the demo..."), or
    /// empty.
    pub status: String,
    /// The answer keys' lines.
    pub keys: bool,
    /// What the keys do now: while a highlight loads every key is greyed,
    /// during the lockout after it starts every key but X, Up/Down, S and E
    /// (#1141, #1744).
    pub mode: KeyMode,
    /// Whether there is a highlight before this one; B Back is greyed when
    /// not, since it does nothing on the first.
    pub can_go_back: bool,
    /// Whether the review has more than one demo; PgUp/PgDn are greyed when
    /// not (#1601).
    pub several_demos: bool,
    /// The highlight's kills, one line each (#1140); empty lists none.
    pub kills: Vec<KillLine>,
    /// Whether X-ray is on, said beside its key.
    pub xray: bool,
    /// Whether the highlight is playing, the one time the speed keys do
    /// something: at its end it is paused.
    pub playing: bool,
}

/// Where a kill is against the demo clock, which sets how its line is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KillState {
    /// Already played: dimmed.
    Past,
    /// The next one to come: stood out.
    Next,
    /// Still to come after the next one.
    Later,
}

/// One kill on the box: `2  5:56  gskiLL  K98`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct KillLine {
    pub text: String,
    pub state: KillState,
}

impl Panel {
    /// Whether a key does something now, so the box draws it in full colour.
    pub(crate) fn key_live(&self, action: Action) -> bool {
        self.mode.acts(action)
            && match action {
                Action::Back => self.can_go_back,
                Action::NextDemo | Action::PreviousDemo => self.several_demos,
                Action::Faster | Action::Slower => self.playing,
                _ => true,
            }
    }
}

static PANEL: RwLock<Option<Panel>> = RwLock::new(None);

/// Whether a key waiting for the review's poll is dropped in `mode`: one
/// pressed after the review moved on. In the lockout one is kept, since the
/// poll's `key_action` runs only the keys that act then (#1744); it matters
/// when the fallback timer thread polls, after a key came in between.
fn drops_pending(mode: KeyMode) -> bool {
    matches!(mode, KeyMode::Off | KeyMode::Locked)
}

/// Called by the review's poll every frame with what the box should show
/// (`None` hides it) and what the keys do now.
pub(crate) fn publish(panel: Option<Panel>, mode: KeyMode) {
    MODE.store(mode.code(), Ordering::Relaxed);
    if drops_pending(mode) {
        PENDING.store(0, Ordering::Relaxed);
    }
    let same = PANEL.read().map(|p| *p == panel).unwrap_or(false);
    if !same && let Ok(mut p) = PANEL.write() {
        *p = panel;
    }
}

/// The line under the keys, each key in the key colour, then what it does:
/// E opens the kill range and note form (#1139), X turns X-ray on or off,
/// Up and Down change the speed (#1437), PgUp and PgDn move by demo (#1601),
/// ESC opens the menu on the Review tab, as before. The action is `None` for
/// ESC, which always works.
pub(crate) const LAST_LINE: [(&str, &str, Option<Action>); 5] = [
    (FORM_KEY.label, FORM_KEY.word, Some(Action::Form)),
    (XRAY_KEY.label, XRAY_KEY.word, Some(Action::Xray)),
    ("Up/Down", "speed", Some(Action::Faster)),
    ("PgUp/PgDn", "demo", Some(Action::NextDemo)),
    ("ESC", "Review tab", None),
];

/// X-ray's word on the box: whether it is on.
pub(crate) fn xray_word(on: bool) -> String {
    format!("{} {}", XRAY_KEY.word, if on { "on" } else { "off" })
}

/// Draws the box. Runs after `client.dll`'s own `HUD_Redraw`, every frame.
///
/// # Safety
///
/// On the engine's thread, inside `HUD_Redraw`.
pub unsafe fn draw() {
    #[cfg(target_arch = "x86")]
    {
        let Ok(panel) = PANEL.try_read() else { return };
        let Some(panel) = panel.as_ref() else { return };
        // Safety: the caller's.
        unsafe { draw::panel(panel) };
    }
}

#[cfg(target_arch = "x86")]
mod draw {
    use std::ffi::CString;

    use super::{Action, KEYS_LIST, KillState, LAST_LINE, Panel};
    use crate::review_header::{NOTE_LABEL, Tone};

    const WHITE: (f32, f32, f32) = (1.0, 1.0, 1.0);
    const GREY: (f32, f32, f32) = (0.75, 0.75, 0.75);
    /// The keys, in DoD's HUD amber.
    const KEY: (f32, f32, f32) = (1.0, 0.75, 0.25);
    /// A key that does nothing now, and its word (B Back on the first
    /// highlight): greyed rather than hidden, so the keys keep their places.
    const DIM: (f32, f32, f32) = (0.4, 0.4, 0.4);
    /// A kill already played (#1140), and the scan's kill range beside a
    /// changed one (#1399): readable, but quieter than the rest.
    const PAST: (f32, f32, f32) = (0.55, 0.55, 0.55);
    /// The header's labels (#1437): orange, apart from the keys' amber and
    /// the kills' white and grey. `pfnDrawSetTextColor` takes any colour on
    /// both builds, and the box's dark fill keeps each one readable over
    /// bright and dark maps alike.
    const LABEL: (f32, f32, f32) = (1.0, 0.5, 0.1);
    /// The answer in the header, by what it says. No is a full red: a pinker
    /// one read as the labels' orange in the game.
    const YES: (f32, f32, f32) = (0.35, 1.0, 0.35);
    const MAYBE: (f32, f32, f32) = (1.0, 0.9, 0.2);
    const NO: (f32, f32, f32) = (1.0, 0.15, 0.15);
    /// The mark in front of the next kill, and the gap that keeps the other
    /// lines in step with it.
    const NEXT_MARK: &str = "> ";
    const NO_MARK: &str = "   ";
    const PADDING: i32 = 8;
    const GAP: i32 = 4;

    /// One run of text in one colour.
    struct Run {
        text: CString,
        colour: (f32, f32, f32),
    }

    fn run(text: &str, colour: (f32, f32, f32)) -> Option<Run> {
        CString::new(text).ok().map(|text| Run { text, colour })
    }

    fn colour(tone: Tone) -> (f32, f32, f32) {
        match tone {
            Tone::Label => LABEL,
            Tone::Value => WHITE,
            Tone::Quiet => PAST,
            Tone::Yes => YES,
            Tone::Maybe => MAYBE,
            Tone::No => NO,
        }
    }

    /// One line of the box: its runs, and whether it starts under the note's
    /// text rather than at the box's left (a wrapped note's later lines).
    struct BoxLine {
        runs: Vec<Run>,
        under_note: bool,
    }

    fn plain(runs: Vec<Run>) -> BoxLine {
        BoxLine {
            runs,
            under_note: false,
        }
    }

    fn lines(panel: &Panel) -> Vec<BoxLine> {
        let mut lines = Vec::new();
        for line in &panel.header {
            lines.push(BoxLine {
                runs: line
                    .spans
                    .iter()
                    .filter_map(|s| run(&s.text, colour(s.tone)))
                    .collect(),
                under_note: line.under_note,
            });
        }
        if !panel.status.is_empty() {
            lines.push(plain(run(&panel.status, GREY).into_iter().collect()));
        }
        // The console font has one size and no bold, so the next kill stands
        // out by colour and a mark (#1140).
        for kill in &panel.kills {
            let (mark, colour) = match kill.state {
                KillState::Next => (NEXT_MARK, KEY),
                KillState::Later => (NO_MARK, WHITE),
                KillState::Past => (NO_MARK, PAST),
            };
            lines.push(plain(
                run(&format!("{mark}{}", kill.text), colour)
                    .into_iter()
                    .collect(),
            ));
        }
        if panel.keys {
            let mut keys = Vec::new();
            // Each key in the key colour, then its button's word.
            for (i, k) in KEYS_LIST.iter().enumerate() {
                let gap = if i == 0 { "" } else { "    " };
                let (key, word) = if panel.key_live(k.action) {
                    (KEY, WHITE)
                } else {
                    (DIM, DIM)
                };
                keys.extend(run(&format!("{gap}{}", k.label), key));
                keys.extend(run(&format!(" {}", k.word), word));
            }
            lines.push(plain(keys));
            // E, X and the speed keys stay lit through the lockout (#1744)
            // but are greyed with the rest while a highlight loads, the
            // speed keys at the end too; the demo keys wait out the lockout
            // as Back and Next do; ESC always works.
            let mut last = Vec::new();
            for (i, (key, word, action)) in LAST_LINE.iter().enumerate() {
                let gap = if i == 0 { "" } else { "    " };
                let (key_colour, word_colour) = if action.is_none_or(|a| panel.key_live(a)) {
                    (KEY, WHITE)
                } else {
                    (DIM, DIM)
                };
                let word = if *action == Some(Action::Xray) {
                    super::xray_word(panel.xray)
                } else {
                    word.to_string()
                };
                last.extend(run(&format!("{gap}{key}"), key_colour));
                last.extend(run(&format!(" {word}"), word_colour));
            }
            lines.push(plain(last));
        }
        lines
    }

    /// # Safety
    ///
    /// On the engine's thread, inside `HUD_Redraw`.
    pub(super) unsafe fn panel(panel: &Panel) {
        if panel.header.is_empty() {
            return;
        }
        let Some(e) = crate::engine::engfuncs() else {
            return;
        };
        let mut info = crate::engine::ScreenInfo {
            size: size_of::<crate::engine::ScreenInfo>() as i32,
            width: 0,
            height: 0,
            flags: 0,
            char_height: 0,
            char_widths: [0; 256],
        };
        // Safety: the engine's own calls, on its thread, in a HUD draw.
        unsafe {
            (e.pfn_get_screen_info)(&mut info);
            if info.width <= 0 || info.height <= 0 {
                return;
            }
            let lines = lines(panel);
            // A wrapped note's later lines start where its first line's text
            // does, after the label.
            let note_indent = CString::new(NOTE_LABEL).map_or(0, |label| {
                let (mut w, mut h) = (0, 0);
                (e.pfn_draw_console_string_len)(label.as_ptr(), &mut w, &mut h);
                w
            });
            let mut sizes = Vec::with_capacity(lines.len());
            for line in &lines {
                let mut width = if line.under_note { note_indent } else { 0 };
                let mut height = 0;
                for r in &line.runs {
                    let (mut w, mut h) = (0, 0);
                    (e.pfn_draw_console_string_len)(r.text.as_ptr(), &mut w, &mut h);
                    width += w;
                    height = height.max(h);
                }
                sizes.push((width, height));
            }
            let width = sizes.iter().map(|s| s.0).max().unwrap_or(0);
            let height: i32 =
                sizes.iter().map(|s| s.1).sum::<i32>() + GAP * (sizes.len() as i32 - 1);
            // Left, a fifth of the way down: clear of the HLTV bars at the
            // top, the chat at the bottom left and the kill feed at the
            // top right.
            let x = info.width / 40;
            let y = info.height / 5;
            crate::deathmsg::fill_box(
                [
                    x - PADDING,
                    y - PADDING,
                    x + width + PADDING,
                    y + height + PADDING,
                ],
                (0, 0, 0),
                160,
            );
            let mut top = y;
            for (line, (_, h)) in lines.iter().zip(&sizes) {
                let mut left = if line.under_note { x + note_indent } else { x };
                for r in &line.runs {
                    (e.pfn_draw_set_text_color)(r.colour.0, r.colour.1, r.colour.2);
                    left = (e.pfn_draw_console_string)(left, top, r.text.as_ptr());
                }
                top += h + GAP;
            }
        }
    }
}

/// Where the highlight is, for which of its kills is next.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum KillClock {
    /// The demo player's clock, while the highlight plays.
    At(f64),
    /// Played to its end.
    Ended,
    /// No clock to read.
    Unknown,
}

/// A time on the demo player's clock as its VCR bar shows it: `5:56`.
pub(crate) fn clock_text(seconds: f64) -> String {
    let whole = seconds.max(0.0) as u64;
    format!("{}:{:02}", whole / 60, whole % 60)
}

/// The box's kill list (#1140): each kill's number, time, victim and weapon,
/// with the next one still to come stood out. A kill counts as come once
/// the clock reaches it.
pub(crate) fn kill_lines(h: &crate::review::Highlight, clock: KillClock) -> Vec<KillLine> {
    let next = match clock {
        KillClock::At(now) => h.kills.iter().position(|&t| t > now),
        KillClock::Ended | KillClock::Unknown => None,
    };
    h.kills
        .iter()
        .enumerate()
        .map(|(i, &t)| {
            let mut text = format!("{}  {}", i + 1, clock_text(t));
            if let Some(d) = h.details.get(i) {
                for part in [&d.victim, &d.weapon] {
                    if !part.is_empty() {
                        text.push_str("  ");
                        text.push_str(part);
                    }
                }
            }
            let state = match (clock, next) {
                (KillClock::Unknown, _) => KillState::Later,
                (_, Some(n)) if i == n => KillState::Next,
                (_, Some(n)) if i > n => KillState::Later,
                _ => KillState::Past,
            };
            KillLine { text, state }
        })
        .collect()
}

#[cfg(test)]
#[path = "review_keys_tests.rs"]
mod tests;
