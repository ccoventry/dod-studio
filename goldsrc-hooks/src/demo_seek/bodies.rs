//! The dead bodies a stepped seek replays, each given the age that playing in
//! would have given it (#1601).
//!
//! A body is a temporary effect of the client's own. `client.dll` makes one
//! per `ClCorpse` message, which the server sends a few seconds after the kill
//! (1.6 to 3.6 s for the 38 bodies of the two demos in `test-fixtures/`), lets
//! it lie for `cl_corpsestay` seconds and then sinks it into the ground
//! (`body_clock.rs`). It counts on the client's clock, which runs in real time
//! however far a seek moves the demo's. A stepped seek (`demo_seek`) replays the demo up to its target
//! within a second or two, so after Review's Back and Replay the bodies of the
//! whole demo so far lay there at once, all as new, and all sank together.
//!
//! So while a seek steps, each body that turns up is noted with the demo time
//! its step covered ([`step_to`]) and kept as new, so the real time the steps
//! take ages none. One that would have sunk by the demo time reached is
//! freed, which also keeps a long demo's bodies from filling the engine's pool
//! of effects. The game's table of them can still be full of ended ones at the
//! landing, and the next body then takes all their places at once, so late in a
//! long demo a few that come after it still get only 6 s (`body_clock.rs`), as
//! they do without this. At the landing ([`land`]) each one left is set to its
//! age there, in the client's seconds (the demo's divided by the player's time
//! scale): it lies on for the rest of its time, or is as deep as it would be.
//!
//! A body is dated to the middle of its step. The steps are short for one body
//! lifetime before the landing ([`short_steps_from`]), so that is right to a
//! quarter second for every body still about. With a `cl_corpsestay` so long
//! that a body outlives `rewind::MAX_SHORT_SECONDS`, one from before those is
//! right to 2.5 s.
//!
//! The bodies there when the seek starts belong to the later position when it
//! goes back, and are freed ([`rewind`]). A forward stepped seek keeps them
//! and ages them by the demo time it skips ([`forward`]). Either needs one look
//! at the list before the first step brings more ([`ready_to_step`]). A seek
//! that lands at once (5 s forward or less, or `ds_demo_seek_skip_between`)
//! touches no body, unless it cuts short a stepped one ([`jump`]).
//!
//! The work runs in `HUD_TempEntUpdate`, right before the client moves its
//! effects: the frame's messages have been read by then, and the engine's two
//! list heads come with the call.

use lock_recover::lock_or_recover;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use super::body_clock::{self, MAX_BODIES};
use super::rewind::MAX_SHORT_SECONDS;
use crate::engine::TempEntS;

/// One body on the list. Only `HUD_TempEntUpdate` frees a body, and the list
/// is walked before each one, so its place in the engine's pool tells it from
/// any other: a place that was freed is off the notes before it is used again.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Noted {
    effect: *mut TempEntS,
    /// The demo time it came at.
    came_at: f64,
    /// How far it had sunk before the seek.
    sunk: f32,
}

// Safety: `effect` is only read through in `update`, on the engine's thread.
unsafe impl Send for Noted {}

#[derive(Debug)]
struct Seeking {
    /// The callback that marks a body (`body_clock::callback`).
    callback: usize,
    /// The bodies on the list belong to the position left behind: free them
    /// first.
    clear: bool,
    /// The demo time the last step reached.
    reached: f64,
    /// The middle of the stretch the last step covered, which a body that
    /// turns up now is dated to. `None` before the first step: a body on the
    /// list was there before the seek.
    arriving_at: Option<f64>,
    /// The list has been looked at once, so what was there before the seek is
    /// noted, or a step was taken without that look.
    looked: bool,
    landed: bool,
    noted: Vec<Noted>,
}

/// What one frame's clocks say.
#[derive(Clone, Copy, Debug)]
struct Frame {
    /// The client's clock.
    now: f32,
    /// Demo seconds per client second (`dem_speed`).
    scale: f64,
    /// `cl_corpsestay`.
    stay: f32,
}

static ON: AtomicBool = AtomicBool::new(false);
static STATE: Mutex<Option<Seeking>> = Mutex::new(None);

/// A rewind starts over with the clock at `base`: every body goes, and those
/// its steps replay are noted.
pub(super) fn rewind(base: f64) {
    start(body_clock::callback(), base, true);
}

/// A forward stepped seek starts with the clock at `now`. One that replaces a
/// seek still on its way carries on with what that one noted.
pub(super) fn forward(now: f64) {
    if !carry_on() {
        start(body_clock::callback(), now, false);
    }
}

/// Lets the seek on its way go on past its landing, and says whether there is
/// one.
fn carry_on() -> bool {
    match lock_or_recover(&STATE).as_mut() {
        Some(seeking) => {
            seeking.landed = false;
            true
        }
        None => false,
    }
}

/// Starts noting, for bodies marked by `callback`. With none, says so in the
/// hook log and leaves the bodies to the game.
fn start(callback: Result<usize, String>, clock: f64, clear: bool) {
    match callback {
        Ok(callback) => {
            *lock_or_recover(&STATE) = Some(Seeking::new(callback, clock, clear));
            ON.store(true, Ordering::Relaxed);
        }
        Err(why) => {
            cancel();
            unsafe {
                crate::debug::report(&format!(
                    "demo_seek: dead bodies keep the game's own time after the seek: {why}"
                ))
            };
        }
    }
}

/// Where a seek to `target` starts its short steps, so that every body still
/// about at the landing is dated closely.
pub(super) fn short_steps_from(target: f64) -> f64 {
    let lifetime = f64::from(body_clock::lifetime(body_clock::corpse_stay()));
    target - short_stretch(lifetime, super::time_scale())
}

/// How much of the demo a seek takes in short steps, for bodies that last
/// `lifetime` client seconds of `scale` demo seconds each.
fn short_stretch(lifetime: f64, scale: f64) -> f64 {
    (lifetime * scale).clamp(0.0, MAX_SHORT_SECONDS)
}

/// Whether the seek may take a step: not before the bodies there from before
/// it have been noted, or they would pass for ones the step brought.
pub(super) fn ready_to_step() -> bool {
    lock_or_recover(&STATE).as_ref().is_none_or(|s| s.looked)
}

/// The seek moves the clock on to `to`: bodies from now came from that step.
pub(super) fn step_to(to: f64) {
    if let Some(seeking) = lock_or_recover(&STATE).as_mut() {
        seeking.step_to(to);
    }
}

/// The seek has landed: the next update sets every body to its age.
pub(super) fn land() {
    if let Some(seeking) = lock_or_recover(&STATE).as_mut() {
        seeking.landed = true;
    }
}

/// A seek lands on `to` at once. One it cuts short held its bodies as new, so
/// they get their age here; with none, the bodies are left alone.
pub(super) fn jump(to: f64) {
    if ready_to_step() {
        step_to(to);
        land();
    } else {
        cancel(); // it has not touched a body yet
    }
}

/// A seek that ends without landing: the bodies stay as they are.
pub(super) fn cancel() {
    ON.store(false, Ordering::Relaxed);
    *lock_or_recover(&STATE) = None;
}

/// Runs right before `client.dll` moves its temporary effects, with the
/// client's clock and the engine's lists of free and active ones. One atomic
/// load unless a seek is on its way.
///
/// # Safety
/// `free` and `active` are the engine's own list heads, on its thread.
pub(crate) unsafe fn before_update(
    client_time: f64,
    free: *mut *mut TempEntS,
    active: *mut *mut TempEntS,
) {
    if !ON.load(Ordering::Relaxed) {
        return;
    }
    let mut state = lock_or_recover(&STATE);
    let Some(seeking) = state.as_mut() else {
        return;
    };
    let frame = Frame {
        now: client_time as f32,
        scale: super::time_scale(),
        stay: body_clock::corpse_stay(),
    };
    // Safety: the caller's promise.
    unsafe { seeking.update(frame, free, active) };
    if seeking.landed {
        let line = seeking.landing_line(frame.scale);
        *state = None;
        ON.store(false, Ordering::Relaxed);
        unsafe { crate::debug::report(&line) };
    }
}

impl Seeking {
    fn new(callback: usize, clock: f64, clear: bool) -> Seeking {
        Seeking {
            callback,
            clear,
            reached: clock,
            arriving_at: None,
            looked: false,
            landed: false,
            noted: Vec::new(),
        }
    }

    fn step_to(&mut self, to: f64) {
        self.arriving_at = Some((self.reached + to) / 2.0);
        self.reached = to;
        // The seek waits only so long for the look: with none coming, not
        // again at every step.
        self.looked = true;
    }

    /// One frame: notes the bodies that turned up, frees those past their time
    /// and keeps the rest as new, or, once landed, sets them to their age.
    ///
    /// # Safety
    /// `free` and `active` head two well-formed lists nothing else walks
    /// meanwhile.
    unsafe fn update(
        &mut self,
        frame: Frame,
        free: *mut *mut TempEntS,
        active: *mut *mut TempEntS,
    ) {
        let all_go = std::mem::take(&mut self.clear);
        // Safety: the caller's promise.
        let left = if all_go {
            Vec::new()
        } else {
            unsafe { self.bodies_left(frame, *active) }
        };
        let stays = |effect: *mut TempEntS| left.iter().any(|body| body.effect == effect);
        // Safety: as above.
        unsafe { free_bodies(self.callback, free, active, stays) };
        for body in &left {
            // Safety: it is on the active list, so the engine holds it.
            let effect = unsafe { &mut *body.effect };
            if self.landed {
                let age = self.age_now(body.came_at, frame.scale);
                body_clock::set_age(effect, age, frame.now, frame.stay);
                let deeper = body_clock::sunk(age, frame.stay) - body.sunk;
                effect.entity.origin.z -= deeper.max(0.0);
            } else {
                body_clock::set_age(effect, 0.0, frame.now, frame.stay);
            }
        }
        self.noted = left;
        self.looked = true;
    }

    /// The bodies on the list from `at` on that playing in to the demo time
    /// reached would still show, each as noted.
    ///
    /// # Safety
    /// `at` heads a well-formed list, or is null.
    unsafe fn bodies_left(&self, frame: Frame, at: *mut TempEntS) -> Vec<Noted> {
        let mut bodies = Vec::new();
        let mut at = at;
        // Safety: the caller's promise.
        while let Some(effect) = unsafe { at.as_mut() } {
            if body_clock::is_body(effect, self.callback) {
                bodies.push((self.noted_or_new(effect, frame), &*effect));
            }
            at = effect.next;
        }
        // One of ours is always held well short of its end, so the game has
        // cleared its table: every body from before that goes, those the
        // table had no room for too.
        let table_cleared = bodies.iter().any(|(body, effect)| {
            self.is_noted(body.effect) && body_clock::ended_by_the_game(effect)
        });
        let mut left: Vec<Noted> = bodies
            .into_iter()
            .filter(|(body, effect)| {
                let ended = if table_cleared {
                    self.is_noted(body.effect) || body_clock::ended_by_the_game(effect)
                } else {
                    body_clock::ended_by_the_game(effect)
                        && !body_clock::made_in_the_past(effect, frame.now, frame.stay)
                };
                let age = self.age_now(body.came_at, frame.scale);
                !ended && age < body_clock::lifetime(frame.stay)
            })
            .map(|(body, _)| body)
            .collect();
        left.sort_by(|a, b| b.came_at.total_cmp(&a.came_at));
        left.truncate(MAX_BODIES);
        left
    }

    fn is_noted(&self, effect: *mut TempEntS) -> bool {
        self.noted.iter().any(|noted| noted.effect == effect)
    }

    /// `effect` as noted. A body not noted yet came from the last step, or,
    /// before the first one, was there already: its age says when it came.
    fn noted_or_new(&self, effect: &mut TempEntS, frame: Frame) -> Noted {
        let place: *mut TempEntS = effect;
        if let Some(noted) = self.noted.iter().find(|noted| noted.effect == place) {
            return *noted;
        }
        let (came_at, sunk) = match self.arriving_at {
            Some(came_at) => (came_at, 0.0),
            None => {
                let age = body_clock::age(effect, frame.now);
                (
                    self.reached - f64::from(age) * frame.scale,
                    body_clock::sunk(age, frame.stay),
                )
            }
        };
        Noted {
            effect: place,
            came_at,
            sunk,
        }
    }

    /// The age, in the client's seconds, of a body that came at `came_at`,
    /// with the demo at the time the last step reached.
    fn age_now(&self, came_at: f64, scale: f64) -> f32 {
        ((self.reached - came_at) / scale).max(0.0) as f32
    }

    /// The hook log's line for a landing: how many bodies, and how old the
    /// newest and the oldest are.
    fn landing_line(&self, scale: f64) -> String {
        let ages = self.noted.iter().map(|b| self.age_now(b.came_at, scale));
        let (newest, oldest) = ages.fold((f32::MAX, 0.0_f32), |(low, high), age| {
            (low.min(age), high.max(age))
        });
        let count = self.noted.len();
        if count == 0 {
            return "demo_seek: no dead bodies at the landing".to_string();
        }
        format!(
            "demo_seek: dead bodies set to their own age at the landing: {count}, {newest:.2} to {oldest:.2} s old"
        )
    }
}

/// Moves every body `stays` does not name to the free list, as `client.dll`
/// does with an effect that has ended: its `die` is -1 there, by which the
/// game's table of bodies knows its place can be taken.
///
/// # Safety
/// `free` and `active` head two well-formed lists nothing else walks
/// meanwhile.
unsafe fn free_bodies(
    callback: usize,
    free: *mut *mut TempEntS,
    active: *mut *mut TempEntS,
    stays: impl Fn(*mut TempEntS) -> bool,
) {
    let mut link = active;
    // Safety: `link` is the list's head or the `next` of an effect on it, and
    // each turn moves on by one effect or takes one off.
    unsafe {
        while let Some(effect) = (*link).as_mut() {
            if !body_clock::is_body(effect, callback) || stays(effect) {
                link = &mut effect.next;
                continue;
            }
            effect.die = -1.0;
            let ended = *link;
            *link = effect.next;
            effect.next = *free;
            *free = ended;
        }
    }
}

#[cfg(test)]
#[path = "bodies_tests.rs"]
pub(crate) mod tests;
