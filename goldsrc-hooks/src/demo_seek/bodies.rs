//! The dead bodies a stepped seek replays, each given the age that playing in
//! would have given it (#1601).
//!
//! A body is a temporary effect of the client's own. `client.dll` makes one
//! per `ClCorpse` message, which the server sends 2 to 3.5 s after the kill
//! (17 bodies in `ci_fixture.dem`), lets it lie for `cl_corpsestay` seconds
//! and then sinks it into the ground (`body_clock.rs`). It counts on the
//! client's clock, which runs in real time however far a seek moves the
//! demo's. A stepped seek (`demo_seek`) replays the demo up to its target
//! within a second or two, so after Review's Back and Replay the bodies of the
//! whole demo so far lay there at once, all as new, and all sank together.
//!
//! So while a seek steps, each body that turns up is noted with the demo time
//! its step covered ([`step_to`]) and kept as new, so the real time the steps
//! take ages none. One that would have sunk by the demo time reached is
//! freed, which also keeps a long demo's bodies from filling the game's table
//! of 64 and the engine's pool of effects. At the landing ([`land`]) each one
//! left is set to its age there, in the client's seconds (the demo's divided
//! by the player's time scale): it lies on for the rest of its time, or is as
//! deep as it would be.
//!
//! A body is dated to the middle of its step, so to within a quarter second
//! once the kill feed has been emptied (`rewind::FEED_STEP_SECONDS`) and to
//! within 2.5 s before that, when only a body near its end is still about at
//! the default `cl_corpsestay` and `hud_deathnotice_time`.
//!
//! The bodies there when the seek starts belong to the later position when it
//! goes back, and are freed ([`rewind`]). A forward stepped seek keeps them
//! and ages them by the demo time it skips ([`forward`]). A seek that lands at
//! once (5 s forward or less, or `ds_demo_seek_skip_between`) touches none.
//!
//! The work runs in `HUD_TempEntUpdate`, right before the client moves its
//! effects: the frame's messages have been read by then, and the engine's two
//! list heads come with the call.

use lock_recover::lock_or_recover;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use super::body_clock;
use crate::engine::TempEntS;

/// One body on the list. Only `HUD_TempEntUpdate` frees a body, and the list
/// is walked before each one, so its place in the engine's pool tells it from
/// any other: a place that was freed is off the notes before it is used again.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Noted {
    effect: *const TempEntS,
    /// The demo time it came at.
    came_at: f64,
    /// How far it had sunk before the seek.
    sunk: f32,
}

// Safety: `effect` is only compared, never read through.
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
    start(base, true);
}

/// A forward stepped seek starts with the clock at `now`. One that replaces a
/// seek still on its way carries on with what that one noted.
pub(super) fn forward(now: f64) {
    let on_its_way = lock_or_recover(&STATE)
        .as_mut()
        .map(Seeking::carry_on)
        .is_some();
    if !on_its_way {
        start(now, false);
    }
}

fn start(clock: f64, clear: bool) {
    let callback = match body_clock::callback() {
        Ok(callback) => callback,
        Err(why) => {
            cancel();
            unsafe {
                crate::debug::report(&format!(
                    "demo_seek: dead bodies keep the game's own time after the seek: {why}"
                ))
            };
            return;
        }
    };
    *lock_or_recover(&STATE) = Some(Seeking::new(callback, clock, clear));
    ON.store(true, Ordering::Relaxed);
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

/// A seek that ends without landing on its steps: the bodies stay as they are.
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
        let bodies = seeking.noted.len();
        *state = None;
        ON.store(false, Ordering::Relaxed);
        unsafe {
            crate::debug::report(&format!(
                "demo_seek: dead bodies set to their own age at the landing: {bodies}"
            ))
        };
    }
}

impl Seeking {
    fn new(callback: usize, clock: f64, clear: bool) -> Seeking {
        Seeking {
            callback,
            clear,
            reached: clock,
            arriving_at: None,
            landed: false,
            noted: Vec::new(),
        }
    }

    /// Another seek takes over from here, with this one's notes.
    fn carry_on(&mut self) {
        self.landed = false;
    }

    fn step_to(&mut self, to: f64) {
        self.arriving_at = Some((self.reached + to) / 2.0);
        self.reached = to;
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
        let clear = std::mem::take(&mut self.clear);
        let mut left = Vec::new();
        let mut link = active;
        // Safety: `link` is the list's head or the `next` of an effect on it,
        // and each turn moves on by one effect or takes one off.
        while let Some(effect) = unsafe { (*link).as_mut() } {
            let is_body = effect.callback as usize == self.callback;
            if !is_body || body_clock::ended_by_the_game(effect) {
                link = &mut effect.next;
                continue;
            }
            let body = self.noted_or_new(effect, frame);
            let age = self.age_now(body.came_at, frame.scale);
            if clear || age >= body_clock::lifetime(frame.stay) {
                // Safety: `link` points at `effect`, and `free` is the
                // engine's other list.
                unsafe { free_effect(link, free) };
                continue;
            }
            if self.landed {
                body_clock::set_age(effect, age, frame.now, frame.stay);
                let deeper = body_clock::sunk(age, frame.stay) - body.sunk;
                effect.entity.origin.z -= deeper.max(0.0);
            } else {
                body_clock::set_age(effect, 0.0, frame.now, frame.stay);
            }
            left.push(body);
            link = &mut effect.next;
        }
        self.noted = left;
    }

    /// `effect` as noted. A body not noted yet came from the last step, or,
    /// before the first one, was there already: its age says when it came.
    fn noted_or_new(&self, effect: &TempEntS, frame: Frame) -> Noted {
        let place: *const TempEntS = effect;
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
}

/// Moves the effect `link` points at to the free list, as `client.dll` does
/// with one that has ended: its `die` is -1 there, by which the game's table of
/// bodies knows the place is empty.
///
/// # Safety
/// `link` points at an effect on the active list, and `free` heads the free
/// one.
unsafe fn free_effect(link: *mut *mut TempEntS, free: *mut *mut TempEntS) {
    unsafe {
        let effect = *link;
        (*effect).die = -1.0;
        *link = (*effect).next;
        (*effect).next = *free;
        *free = effect;
    }
}

#[cfg(test)]
#[path = "bodies_tests.rs"]
mod tests;
