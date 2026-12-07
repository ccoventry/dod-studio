//! A spectated grenade, animated the way the thrower's own recording shows it.
//!
//! ## What a POV demo plays
//!
//! Measured over 145 POV match demos, 4730 throws, and one recorded for the
//! purpose with every kind of throw in it
//! (`analysis/examples/grenade_pov_timeline_probe.rs`). All times are from
//! the `throw` animation, which lands with `weapons/grenthrow.wav`. Before
//! it there is `pinpull`, a median 0.6s ahead.
//!
//! | what the player did | hand grenade | stick grenade |
//! | --- | --- | --- |
//! | plain throw, a grenade left | `draw` at once | `draw` at +0.5s |
//! | plain throw of the last one | next weapon at once | next weapon at +0.5s |
//! | primed it: rolled it out and caught it again with USE (nine throws in ten in a match) | `draw` at once, then as the stick | `exploding_idle` at the catch; `exploding_pinpull` when fire is pressed again; the next weapon when the live grenade is thrown |
//!
//! The two grenades really do differ: the hand grenade's code works in
//! weapon-time, the stick's in absolute time, and the stick waits its idle
//! out before it draws or retires. The Mills bomb is the hand grenade's
//! class and is treated as one; no recording of it was to hand.
//!
//! ## What a spectator can see of that
//!
//! Not the viewmodel, and not the buttons. But everything above has a trace
//! in what every recording carries
//! (`analysis/examples/grenade_prime_probe.rs`, one HLTV half, 329 throws):
//!
//! - **The release.** The thrower's body enters its grenade attack 0.5s
//!   before the throw (`m_flStartThrow = time + 0.5`). The pin pull itself is
//!   never networked, so `pinpull` plays here, about 0.1s later than the
//!   thrower saw it.
//! - **The throw.** 0.5s after that. A world grenade (`w_stick`, `w_grenade`,
//!   `w_mills`) appears beside the thrower in the same update as the sound.
//! - **The catch.** A caught grenade leaves the world again a median 0.13s
//!   after it appeared (300 of 322 throws; the other 22 lived 1.5s or more,
//!   to their fuse). The thrower still holds the grenade model.
//!   A hand grenade that was the last one has already given way to the next
//!   weapon by then (it retires at the throw), so there the catch shows as
//!   the held model changing *back* to the grenade within that time.
//! - **The catch's sound.** The server plays `items/weaponpickup.wav` on the
//!   thrower in the same update as the catch, and recordings that leave the
//!   grenade out still carry it (#1817). Over 29 proxy recordings (8,413
//!   throws) it came within 1.5s of the throw for 7,436 of the 7,442 catches
//!   seen in the world, on the catch's own update, and for 528 of the 534
//!   throws whose grenade was never seen. A spectator client's recording of a
//!   proxy carries almost no thrown grenades (`rolyat5k`: none beside any of
//!   17 throws, 16 with the sound), so there the sound is the only sign of a
//!   catch, and in a play that has shown no thrown grenade, a grenade never
//!   seen with no sound was a plain throw ([`Unseen`]). The
//!   sound is no proof on its own: 16 of the 437 grenades left to their fuse
//!   (3.7%) had one from the thrower within 1.5s while the grenade was still
//!   out, sent exactly as a catch's is (channel, attenuation and flags alike),
//!   so a pickup sound while the grenade is still out is some other pickup.
//! - **The primed throw.** A new world grenade beside the thrower, with no
//!   sound and usually no body animation, and the held model changing in the
//!   same update (299 of 300).
//!
//! The next weapon coming up needs nothing from here: the held model is
//! replicated and changes in the same update as the thrower's viewmodel, so
//! `apply()`'s own weapon-change draw is already on time.
//!
//! The one thing with no trace is when the thrower pressed fire to wind the
//! primed grenade up. `exploding_pinpull` plays at the median instead: 0.7s
//! after the catch on the stick, 1.1s on the hand grenade.
//!
//! ## Called from `apply()`
//!
//! [`wind_up`] at the body change, [`each_frame`] once per frame while the
//! spectated player holds a grenade, [`weapon_changed`] when the weapon in
//! hand changes, [`forget`] when the camera does; [`on_server_sound`] for
//! every sound the server sends (`map_sounds` hands them on).

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};

use super::classify::{ATTACK_SEQUENCES, DeployState, model_stem};
use super::play_viewmodel_animation;
use super::sequences::{animation_lookup_any, animation_lookup_sequence};
use crate::engine::{self, ClEngineFuncsPartial, ClEntityS, ModelSPartial};

/// How long the server holds a released grenade before it leaves the hand:
/// `m_flStartThrow = gpGlobals->time + 0.5` in `dod.dll`'s `WeaponIdle`
/// (hand `0x9c66`, stick `0x15296`, the same double constant at `0xcf5c8`).
/// A POV demo's `throw` lands 0.49-0.53s after the body change.
pub(super) const WINDUP_SECONDS: f64 = 0.5;

/// A booked throw first seen this long after it was due is dropped instead of
/// played. `apply()` only reaches it on frames that are in-eye on this
/// grenade; if none came for this long the camera was elsewhere, and the
/// grenade is long gone. A hitch hands `HUD_Frame` at most 1.0s at a time
/// (`engine::frame::tramp_hud_frame`), so an honest frame can never be later.
const STALE_THROW_SECONDS: f64 = 1.0;

/// How long after the throw to keep looking for the grenade it put in the
/// world. It appears in the same update as the sound, but the throw here is
/// booked off the body change and can be a few frames early.
const FIND_WITHIN_SECONDS: f64 = 0.35;
/// A thrown grenade that leaves the world this soon was caught. The shortest
/// one left to its fuse lived 1.53s; the longest catch took 1.5s. The
/// thrower's pickup sound counts as the catch within the same time.
const CAUGHT_WITHIN_SECONDS: f64 = 1.5;
/// In a demo that shows thrown grenades ([`Unseen::Caught`]), a thrown
/// grenade never seen in the world by this long after the throw was caught
/// before the next update could carry it. Seen on Gorilla, who primes nearly
/// every stick and catches it 0.0-0.2s after the throw in his own POV demo
/// (`wsod25_ply2_m1_h1_gorilla`): in the HLTV demo of that half
/// (`monday-wsod25_r07_m1_h1_hltv`, 873.7s) the grenade never appears.
const UNSEEN_MEANS_CAUGHT_SECONDS: f64 = 0.2;
/// The sample the server plays on the thrower when he catches his grenade
/// (`items/weaponpickup.wav`), in the same update as the catch (#1817).
const PICKUP_SAMPLE: &[u8] = b"weaponpickup.wav";
/// The sample of the throw itself, in the update the grenade leaves the hand
/// and appears in the world.
const THROW_SAMPLE: &[u8] = b"grenthrow.wav";
/// With no throw sound heard, how long after the booked throw a pickup sound
/// waits before it may stand for a grenade that never showed: the booking
/// can run a few updates ahead of the real throw (the server's half second is
/// 0.46-0.57s), and the grenade appears with the real one.
const SETTLE_SECONDS: f64 = 0.1;
/// A frame whose playback clock and demo clock disagree by more than this
/// came after a seek.
const JUMP_SECONDS: f64 = 0.5;
/// `engine::frame::tramp_hud_frame` hands at most 1.0s to one frame; a frame
/// that long is a hitch, a pause or a load, after which a throw being
/// followed is stale.
const CAPPED_FRAME_SECONDS: f64 = 0.999;
/// With a stick grenade left, the thrower's own view draws it this long
/// after the throw (+0.500s on every one of 12 such throws). The hand grenade
/// draws at once instead; see [`draws_at_once`].
const NEXT_GRENADE_SECONDS: f64 = 0.5;
/// How long after the catch the wind-up of the primed grenade plays: the POV
/// median, since the press itself cannot be seen. Sticks 0.7s (`+0.8s` from
/// the throw less the catch at `+0.1s`), hand grenades 1.1s.
const WIND_UP_AFTER_CATCH_STICK: f64 = 0.7;
const WIND_UP_AFTER_CATCH_HAND: f64 = 1.1;
/// Nothing about a throw matters this long after it.
const FORGET_AFTER_SECONDS: f64 = 12.0;
/// How far from the thrower a new grenade can be and still be theirs.
const ARM_REACH: f32 = 96.0;
/// Entity indices to look through for a world grenade. Players are 1 to 32.
const FIRST_OTHER_ENTITY: i32 = 33;
const LAST_ENTITY: i32 = 2048;

// Demo times as f64 bits, zero for "none".
/// When the booked throw is due.
static THROW_AFTER: AtomicU64 = AtomicU64::new(0);
/// When the throw played.
static THROWN_AT: AtomicU64 = AtomicU64::new(0);
/// When the thrown grenade was seen to have been caught.
static CAUGHT_AT: AtomicU64 = AtomicU64::new(0);
/// When the primed grenade was seen thrown.
static PRIMED_THROWN_AT: AtomicU64 = AtomicU64::new(0);
/// The world grenade being watched, or -1.
static WATCHED: AtomicI32 = AtomicI32::new(-1);
static DREW_NEXT: AtomicBool = AtomicBool::new(false);
static WOUND_UP: AtomicBool = AtomicBool::new(false);
/// When each player (index 1 to 32; 0 unused) last played the pickup sound,
/// on `engine::client_time`'s clock, as f64 bits; zero for never. That clock
/// only runs forward, so a sound from before a seek or an earlier demo is
/// always older than any throw followed since.
static PICKUP_HEARD_AT: [AtomicU64; 33] = [const { AtomicU64::new(0) }; 33];
/// When each player last played the throw sound, the same way.
static THROW_SOUND_AT: [AtomicU64; 33] = [const { AtomicU64::new(0) }; 33];
/// The play of a demo (`demo_locate::plays`) plus one in which a thrown
/// grenade was found beside its thrower; zero for none. While it is this
/// play's, a grenade never seen was caught ([`Unseen::Caught`]).
static WORLD_GRENADES_PLAY: AtomicU64 = AtomicU64::new(0);
/// The last frame's [`Playback`]: client time (f64 bits, zero before the first
/// frame), demo clock and time scale (f64 bits, NaN with none), play, and
/// whether server sounds were heard.
static LAST_CLIENT: AtomicU64 = AtomicU64::new(0);
static LAST_WORLD: AtomicU64 = AtomicU64::new(0x7ff8_0000_0000_0000);
static LAST_SCALE: AtomicU64 = AtomicU64::new(0x7ff8_0000_0000_0000);
static LAST_PLAY: AtomicU64 = AtomicU64::new(0);
static SOUNDS_HEARD: AtomicBool = AtomicBool::new(false);
/// When this player last threw a grenade and then changed weapon, so the
/// grenade coming back into hand can be read as a catch.
static THREW_THEN_SWITCHED_AT: AtomicU64 = AtomicU64::new(0);
/// Which entities were world grenades on the last frame looked at, one bit
/// each, so a grenade that has just appeared can be told from one that was
/// thrown at the player from somewhere else.
static WERE_GRENADES: [AtomicU64; (LAST_ENTITY as usize + 64) / 64] =
    [const { AtomicU64::new(0) }; (LAST_ENTITY as usize + 64) / 64];

fn time(cell: &AtomicU64) -> Option<f64> {
    let at = f64::from_bits(cell.load(Ordering::Relaxed));
    (at != 0.0).then_some(at)
}

fn report(line: &str) {
    unsafe { crate::debug::report(&format!("anim_fix: {line}")) };
}

/// Drops everything known about a throw, saying why if there was one.
pub(super) fn forget(why: &str) {
    THREW_THEN_SWITCHED_AT.store(0, Ordering::Relaxed);
    forget_the_throw(why);
}

fn forget_the_throw(why: &str) {
    let booked = THROW_AFTER.swap(0, Ordering::Relaxed) != 0;
    let thrown = THROWN_AT.swap(0, Ordering::Relaxed) != 0;
    CAUGHT_AT.store(0, Ordering::Relaxed);
    PRIMED_THROWN_AT.store(0, Ordering::Relaxed);
    WATCHED.store(-1, Ordering::Relaxed);
    DREW_NEXT.store(false, Ordering::Relaxed);
    WOUND_UP.store(false, Ordering::Relaxed);
    if booked {
        report(&format!("pending throw cancelled -- {why} before it fired"));
    } else if thrown {
        report(&format!("grenade forgotten -- {why}"));
    }
}

/// How close to its due time a booked throw is taken to have happened when
/// the weapon changes first: the booking is off the body change and the
/// server's own half second runs 0.46s to 0.57s.
const THROW_SLACK_SECONDS: f64 = 0.15;

/// Whether a grenade that comes back into hand `since_throw` seconds after
/// one was thrown is that grenade, caught.
fn back_in_hand_is_a_catch(since_throw: f64) -> bool {
    (0.0..=CAUGHT_WITHIN_SECONDS).contains(&since_throw)
}

/// A sound the server started (`map_sounds` hands on no stops): notes the
/// pickup and throw sounds' times for the player they came from. Anything
/// else, or an entity that is not a player, is ignored.
pub(super) fn on_server_sound(entity: i32, sample: &[u8], now: f64) {
    let cells = if sample.ends_with(PICKUP_SAMPLE) {
        &PICKUP_HEARD_AT
    } else if sample.ends_with(THROW_SAMPLE) {
        &THROW_SOUND_AT
    } else {
        return;
    };
    if let Some(cell) = usize::try_from(entity)
        .ok()
        .filter(|&index| index >= 1)
        .and_then(|index| cells.get(index))
    {
        cell.store(now.to_bits(), Ordering::Relaxed);
    }
}

/// When `player` last played a sound kept in `cells`, if ever.
fn heard_at(cells: &[AtomicU64; 33], player: i32) -> Option<f64> {
    usize::try_from(player)
        .ok()
        .and_then(|index| cells.get(index))
        .and_then(time)
}

/// The throw's own sound, when the thrower's last one is this throw's: from
/// the booking's slack before the booked throw (the booking can land a frame
/// or two after the real throw) to as long as its grenade is looked for.
fn throw_sound_of(throw_sound_at: Option<f64>, thrown_at: f64) -> Option<f64> {
    throw_sound_at
        .filter(|at| (-THROW_SLACK_SECONDS..=FIND_WITHIN_SECONDS).contains(&(at - thrown_at)))
}

/// Seconds from the throw to the thrower's pickup sound, when it can be this
/// throw's catch: no sooner than the throw's own sound when that was heard
/// (a catch comes in the throw's update at the soonest), else no sooner than
/// the booked throw, and no later than the slowest catch. A pickup during the
/// wind-up, the last throw's catch among them, is never this one's.
fn pickup_after_throw(
    pickup_at: Option<f64>,
    throw_sound: Option<f64>,
    thrown_at: f64,
) -> Option<f64> {
    let earliest = throw_sound.unwrap_or(thrown_at);
    pickup_at
        .filter(|at| *at >= earliest)
        .map(|at| at - thrown_at)
        .filter(|since| *since <= CAUGHT_WITHIN_SECONDS)
}

/// Whether a grenade this throw put in the world would have been seen by
/// now: it appears with the throw's sound, or a few updates after the booking.
fn could_have_shown(throw_sound: Option<f64>, since_throw: f64) -> bool {
    throw_sound.is_some() || since_throw >= SETTLE_SECONDS
}

/// The playback clocks as one frame of `apply()` saw them.
pub(super) struct Playback {
    /// `engine::client_time`.
    pub client: f64,
    /// The demo player's clock and its time scale, under `viewdemo`.
    pub world: Option<(f64, f64)>,
    /// `demo_locate::plays`: a new number is another play of a demo.
    pub play: u64,
    /// `map_sounds::server_sounds_heard`.
    pub sounds_heard: bool,
}

/// Why the playback jumped between two frames, if it did: another play of a
/// demo, a frame the hitch cap cut short, or the demo clock moving apart from
/// the playback clock (a seek, forward or back).
fn jumped(before: &Playback, now: &Playback) -> Option<&'static str> {
    if before.client == 0.0 {
        return None;
    }
    if now.play != before.play {
        return Some("another play of a demo");
    }
    let elapsed = now.client - before.client;
    if elapsed >= CAPPED_FRAME_SECONDS {
        return Some("a frame of a second or more (a hitch, pause or load)");
    }
    if let (Some((was, _)), Some((is, scale))) = (before.world, now.world)
        && ((is - was) - elapsed * scale).abs() > JUMP_SECONDS
    {
        return Some("the demo jumped (a seek)");
    }
    None
}

/// Once per frame of `apply()`, before the rest: forgets a throw being
/// followed when the playback jumped, and keeps what [`each_frame`] reads.
pub(super) fn follow_playback(now: Playback) {
    let world = |cell: &AtomicU64| f64::from_bits(cell.load(Ordering::Relaxed));
    let before = Playback {
        client: f64::from_bits(LAST_CLIENT.load(Ordering::Relaxed)),
        world: Some((world(&LAST_WORLD), world(&LAST_SCALE))).filter(|(at, _)| !at.is_nan()),
        play: LAST_PLAY.load(Ordering::Relaxed),
        sounds_heard: SOUNDS_HEARD.load(Ordering::Relaxed),
    };
    LAST_CLIENT.store(now.client.to_bits(), Ordering::Relaxed);
    let (at, scale) = now.world.unwrap_or((f64::NAN, f64::NAN));
    LAST_WORLD.store(at.to_bits(), Ordering::Relaxed);
    LAST_SCALE.store(scale.to_bits(), Ordering::Relaxed);
    LAST_PLAY.store(now.play, Ordering::Relaxed);
    SOUNDS_HEARD.store(now.sounds_heard, Ordering::Relaxed);
    if let Some(why) = jumped(&before, &now) {
        forget(why);
    }
}

/// What a grenade never seen in the world means in this play.
fn unseen_now() -> Unseen {
    let play = LAST_PLAY.load(Ordering::Relaxed);
    let shows_grenades = WORLD_GRENADES_PLAY.load(Ordering::Relaxed) == play + 1;
    unseen_means(SOUNDS_HEARD.load(Ordering::Relaxed), shows_grenades)
}

/// [`Unseen`] from whether server sounds are heard and whether this play has
/// shown a thrown grenade beside its thrower.
fn unseen_means(sounds_heard: bool, shows_grenades: bool) -> Unseen {
    if shows_grenades || !sounds_heard {
        Unseen::Caught
    } else {
        Unseen::PlainUnlessPickup
    }
}

/// The weapon in hand changed. Returns whether this played the animation for
/// it, in which case the caller's ordinary `draw` must not.
///
/// A last hand grenade retires as it is thrown, so the next weapon is
/// already up when the thrower catches the grenade again, and the catch
/// arrives as the grenade coming back into hand. The thrower's own view plays
/// `exploding_idle` there, not `draw`.
pub(super) fn weapon_changed(
    now: f64,
    state: Option<DeployState>,
    viewmodel: *mut ModelSPartial,
    is_grenade: bool,
) -> bool {
    let thrown_at = time(&THROWN_AT).or_else(|| {
        // Booked and all but due: the grenade left as the weapon changed.
        time(&THROW_AFTER).filter(|due| (due - now).abs() <= THROW_SLACK_SECONDS)
    });
    let earlier = time(&THREW_THEN_SWITCHED_AT);
    let already_caught = time(&CAUGHT_AT).is_some();
    forget_the_throw("weapon changed");

    if !is_grenade {
        // Away from the grenade: remember the throw, if there was one, in
        // case the grenade comes back. Not one already caught -- this change
        // is then the live grenade being thrown, and the story is over.
        let remembered = thrown_at.filter(|_| !already_caught);
        THREW_THEN_SWITCHED_AT.store(remembered.map_or(0, f64::to_bits), Ordering::Relaxed);
        return false;
    }
    THREW_THEN_SWITCHED_AT.store(0, Ordering::Relaxed);
    let Some(thrown_at) = earlier.filter(|at| back_in_hand_is_a_catch(now - at)) else {
        return false;
    };
    THROWN_AT.store(thrown_at.to_bits(), Ordering::Relaxed);
    CAUGHT_AT.store(now.to_bits(), Ordering::Relaxed);
    DREW_NEXT.store(true, Ordering::Relaxed);
    play_viewmodel_animation(
        animation_lookup_sequence("exploding_idle", state, viewmodel),
        &format!(
            "the grenade is back in hand {:.3}s after it was thrown -- caught, so it is primed",
            now - thrown_at
        ),
        state,
        viewmodel,
    );
    true
}

/// The body entered its grenade attack: `pinpull` now, `throw` booked for
/// when the grenade actually leaves the hand.
///
/// `pinpull` is longer than the wind-up and is left to run; the throw cuts it
/// short, which is what a POV recording of a quick throw looks like too.
pub(super) fn wind_up(now: f64, state: Option<DeployState>, viewmodel: *mut ModelSPartial) {
    forget("another wind-up");
    THROW_AFTER.store((now + WINDUP_SECONDS).to_bits(), Ordering::Relaxed);
    play_viewmodel_animation(
        animation_lookup_sequence("pinpull", state, viewmodel),
        &format!("grenade wind-up, pin pull now and the throw in {WINDUP_SECONDS:.3}s"),
        state,
        viewmodel,
    );
}

/// Consumes the booked throw if its time has come. `false` when nothing is
/// booked, it is not due yet, or it went stale.
fn take_due_throw(now: f64) -> bool {
    let Some(due) = time(&THROW_AFTER) else {
        return false;
    };
    if now < due {
        return false;
    }
    THROW_AFTER.store(0, Ordering::Relaxed);
    let overdue = now - due;
    if overdue > STALE_THROW_SECONDS {
        report(&format!(
            "booked throw dropped -- {overdue:.3}s overdue, the frames it waited for were not in-eye on this grenade"
        ));
        return false;
    }
    true
}

/// What to do next about a grenade that has been thrown.
#[derive(Debug, PartialEq, Clone, Copy)]
enum Step {
    Nothing,
    /// The thrower caught the grenade, as `Caught` says.
    Catch(Caught),
    /// Time for the primed grenade's wind-up.
    WindUp,
    /// The primed grenade is in the world.
    PrimedThrow,
    /// A grenade is still in hand and nothing was caught: draw it.
    DrawNext,
    Forget,
}

/// What a thrown grenade never seen in the world means, with no pickup sound.
#[derive(Debug, PartialEq, Clone, Copy)]
enum Unseen {
    /// Caught before the next update: this play has shown thrown grenades
    /// beside their throwers, so a plain throw's would have been seen (or no
    /// server sound is heard to say otherwise). On proxy recordings 2 of the
    /// 6 such throws with no pickup sound had their primed throw turn up
    /// later, and none is known to be plain.
    Caught,
    /// A plain throw, unless the thrower's pickup sound says he caught it: a
    /// spectator client's recording shows almost no thrown grenades (#1817).
    PlainUnlessPickup,
}

/// What told a catch.
#[derive(Debug, PartialEq, Clone, Copy)]
enum Caught {
    /// The thrown grenade left the world again.
    LeftTheWorld,
    /// The thrown grenade was never seen, and the thrower's pickup sound came
    /// this many seconds after the throw.
    PickupSound { after: f64 },
    /// The thrown grenade was never seen, in a play where that means caught
    /// ([`Unseen::Caught`]).
    NeverSeen,
}

/// Everything [`next_step`] decides from.
#[derive(Clone, Copy)]
struct Throw {
    /// Seconds since the throw played.
    since_throw: f64,
    /// Whether the thrown grenade was ever found in the world.
    found: bool,
    /// Whether it is there now.
    present: bool,
    /// Seconds from the throw to the thrower's pickup sound, when it can be
    /// this throw's catch ([`pickup_after_throw`]).
    pickup_after: Option<f64>,
    /// Whether the grenade would have been seen by now ([`could_have_shown`]).
    could_have_shown: bool,
    /// What a grenade never seen means in this play.
    unseen: Unseen,
    /// Seconds since it was caught.
    since_catch: Option<f64>,
    /// Seconds since the primed grenade was thrown.
    since_primed_throw: Option<f64>,
    /// Whether a new world grenade is beside the thrower now.
    new_grenade: bool,
    drew_next: bool,
    wound_up: bool,
    wind_up_after: f64,
}

fn next_step(t: Throw) -> Step {
    if t.since_throw > FORGET_AFTER_SECONDS {
        return Step::Forget;
    }
    if let Some(since) = t.since_primed_throw {
        // The live grenade has gone. With another grenade still held, the
        // view draws it as after any throw; without, the weapon change that
        // comes in the same update has already ended all this.
        return if !t.drew_next && since >= NEXT_GRENADE_SECONDS {
            Step::DrawNext
        } else {
            Step::Nothing
        };
    }
    match t.since_catch {
        Some(since) => {
            if t.new_grenade {
                Step::PrimedThrow
            } else if !t.wound_up && since >= t.wind_up_after {
                Step::WindUp
            } else {
                Step::Nothing
            }
        }
        None => {
            // Caught: seen leaving the world soon after the throw, or never
            // seen in it (once it would have shown) and the thrower's pickup
            // sound came, or never seen in a play where that means caught.
            // Otherwise never seen is a plain throw the recording left out
            // (#1817). A pickup sound while the grenade is still out is some
            // other pickup.
            let left_soon = t.found && !t.present && t.since_throw <= CAUGHT_WITHIN_SECONDS;
            if left_soon {
                Step::Catch(Caught::LeftTheWorld)
            } else if let Some(after) = t.pickup_after.filter(|_| !t.found && t.could_have_shown) {
                Step::Catch(Caught::PickupSound { after })
            } else if !t.found
                && t.unseen == Unseen::Caught
                && t.since_throw >= UNSEEN_MEANS_CAUGHT_SECONDS
            {
                Step::Catch(Caught::NeverSeen)
            } else if !t.drew_next && t.since_throw >= NEXT_GRENADE_SECONDS {
                Step::DrawNext
            } else {
                Step::Nothing
            }
        }
    }
}

/// Whether this grenade's own view draws again the moment it is thrown: the
/// hand grenade and the Mills bomb do, the stick waits half a second.
fn draws_at_once(viewmodel_name: &str) -> bool {
    model_stem(viewmodel_name) != "stick"
}

/// How long after the catch this grenade's primed wind-up plays.
fn wind_up_after_catch(viewmodel_name: &str) -> f64 {
    if draws_at_once(viewmodel_name) {
        WIND_UP_AFTER_CATCH_HAND
    } else {
        WIND_UP_AFTER_CATCH_STICK
    }
}

/// Whether a model is a grenade lying or flying in the world.
fn is_world_grenade(model_name: &str) -> bool {
    matches!(
        model_stem(model_name),
        "grenade" | "stick" | "mills" | "mills2"
    ) && model_name
        .rsplit(['/', '\\'])
        .next()
        .is_some_and(|file| file.starts_with("w_"))
}

/// Whether entity `index` is a world grenade in the same update as `player`.
fn world_grenade_at(
    engfuncs: &ClEngineFuncsPartial,
    index: i32,
    player: &ClEntityS,
) -> Option<&'static ClEntityS> {
    // Safety: the engine's own accessor, null past the last entity; a
    // non-null `cl_entity_t` lives as long as the frame.
    let entity = unsafe { (engfuncs.get_entity_by_index)(index).as_ref() }?;
    // An entity the latest update did not carry keeps its old state.
    if entity.curstate.messagenum != player.curstate.messagenum || entity.model.is_null() {
        return None;
    }
    // Safety: a non-null model the engine handed out.
    is_world_grenade(&unsafe { (*entity.model).name_str() }).then_some(entity)
}

/// The world grenades beside `player` this frame: the nearest one within
/// reach, and whether any within reach was not a world grenade last frame.
/// Remembers this frame's set for the next call.
fn grenades_beside(engfuncs: &ClEngineFuncsPartial, player: &ClEntityS) -> (Option<i32>, bool) {
    let here = player.curstate.origin;
    let mut nearest: Option<(i32, f32)> = None;
    let mut appeared = false;
    let mut now_grenades = [0u64; (LAST_ENTITY as usize + 64) / 64];
    for index in FIRST_OTHER_ENTITY..=LAST_ENTITY {
        // Safety: as `world_grenade_at`.
        if unsafe { (engfuncs.get_entity_by_index)(index) }.is_null() {
            break;
        }
        let Some(grenade) = world_grenade_at(engfuncs, index, player) else {
            continue;
        };
        let (word, bit) = (index as usize / 64, 1u64 << (index as usize % 64));
        now_grenades[word] |= bit;
        let there = grenade.curstate.origin;
        let distance =
            ((there.x - here.x).powi(2) + (there.y - here.y).powi(2) + (there.z - here.z).powi(2))
                .sqrt();
        if distance > ARM_REACH {
            continue;
        }
        if WERE_GRENADES[word].load(Ordering::Relaxed) & bit == 0 {
            appeared = true;
        }
        if nearest.is_none_or(|(_, d)| distance < d) {
            nearest = Some((index, distance));
        }
    }
    for (was, now) in WERE_GRENADES.iter().zip(now_grenades) {
        was.store(now, Ordering::Relaxed);
    }
    (nearest.map(|(index, _)| index), appeared)
}

/// Runs once per frame while the spectated player holds a grenade: plays the
/// booked throw when it is due, then follows the thrown grenade.
pub(super) fn each_frame(
    now: f64,
    state: Option<DeployState>,
    viewmodel: *mut ModelSPartial,
    viewmodel_name: &str,
    player: &ClEntityS,
) {
    if take_due_throw(now) {
        THROWN_AT.store(now.to_bits(), Ordering::Relaxed);
        play_viewmodel_animation(
            animation_lookup_any(ATTACK_SEQUENCES, state, viewmodel),
            &format!("scheduled throw fired, {WINDUP_SECONDS:.3}s after the wind-up"),
            state,
            viewmodel,
        );
        if draws_at_once(viewmodel_name) {
            DREW_NEXT.store(true, Ordering::Relaxed);
            play_viewmodel_animation(
                animation_lookup_sequence("draw", state, viewmodel),
                "a hand grenade draws again as it is thrown",
                state,
                viewmodel,
            );
        }
    }
    let Some(thrown_at) = time(&THROWN_AT) else {
        return;
    };
    let Some(engfuncs) = engine::engfuncs() else {
        return;
    };
    let since_throw = now - thrown_at;
    let caught_at = time(&CAUGHT_AT);
    let primed_at = time(&PRIMED_THROWN_AT);

    // Find the grenade the throw put in the world, then watch it.
    let (nearest, appeared) = grenades_beside(engfuncs, player);
    let mut watched = WATCHED.load(Ordering::Relaxed);
    if watched < 0
        && caught_at.is_none()
        && since_throw <= FIND_WITHIN_SECONDS
        && let Some(found) = nearest
    {
        watched = found;
        WATCHED.store(found, Ordering::Relaxed);
        WORLD_GRENADES_PLAY.store(LAST_PLAY.load(Ordering::Relaxed) + 1, Ordering::Relaxed);
        report(&format!(
            "the thrown grenade is entity {found}, {since_throw:.3}s after the throw"
        ));
    }
    let present = watched >= 0 && world_grenade_at(engfuncs, watched, player).is_some();
    // Once caught, the next grenade to appear beside them is the live one.
    let new_grenade = caught_at.is_some() && primed_at.is_none() && appeared;

    let throw_sound = throw_sound_of(heard_at(&THROW_SOUND_AT, player.index), thrown_at);
    let pickup = pickup_after_throw(
        heard_at(&PICKUP_HEARD_AT, player.index),
        throw_sound,
        thrown_at,
    );

    let step = next_step(Throw {
        since_throw,
        found: watched >= 0,
        present,
        pickup_after: pickup,
        could_have_shown: could_have_shown(throw_sound, since_throw),
        unseen: unseen_now(),
        since_catch: caught_at.map(|at| now - at),
        since_primed_throw: primed_at.map(|at| now - at),
        new_grenade,
        drew_next: DREW_NEXT.load(Ordering::Relaxed),
        wound_up: WOUND_UP.load(Ordering::Relaxed),
        wind_up_after: wind_up_after_catch(viewmodel_name),
    });
    match step {
        Step::Nothing => {}
        Step::Forget => forget("long after the throw"),
        Step::Catch(caught) => {
            CAUGHT_AT.store(now.to_bits(), Ordering::Relaxed);
            play_viewmodel_animation(
                animation_lookup_sequence("exploding_idle", state, viewmodel),
                &match caught {
                    Caught::LeftTheWorld => format!(
                        "the thrown grenade left the world {since_throw:.3}s after the throw -- caught, so it is primed"
                    ),
                    Caught::PickupSound { after } => format!(
                        "the thrower's pickup sound came {after:.3}s after the throw, its grenade never seen in the world -- caught, so it is primed"
                    ),
                    Caught::NeverSeen => format!(
                        "no thrown grenade appeared in the world by {since_throw:.3}s after the throw, in a demo that shows thrown grenades (or with no server sounds heard) -- caught before the next update, so it is primed"
                    ),
                },
                state,
                viewmodel,
            );
        }
        Step::WindUp => {
            WOUND_UP.store(true, Ordering::Relaxed);
            play_viewmodel_animation(
                animation_lookup_sequence("exploding_pinpull", state, viewmodel),
                "winding the primed grenade up",
                state,
                viewmodel,
            );
        }
        Step::PrimedThrow => {
            PRIMED_THROWN_AT.store(now.to_bits(), Ordering::Relaxed);
            DREW_NEXT.store(false, Ordering::Relaxed);
            play_viewmodel_animation(
                animation_lookup_sequence("exploding_throw", state, viewmodel),
                "the primed grenade is in the world -- thrown",
                state,
                viewmodel,
            );
        }
        Step::DrawNext => {
            DREW_NEXT.store(true, Ordering::Relaxed);
            play_viewmodel_animation(
                animation_lookup_sequence("draw", state, viewmodel),
                "a grenade is still in hand after the throw, drawing it",
                state,
                viewmodel,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anim_fix::tests::lock_statics;

    fn book(body_change: f64) {
        THROW_AFTER.store((body_change + WINDUP_SECONDS).to_bits(), Ordering::Relaxed);
    }

    /// The throw is booked for the server's wind-up after the body change --
    /// the grenade is still in the hand until then -- and consumed exactly
    /// once when its time comes, not on every frame afterwards.
    #[test]
    fn a_booked_throw_fires_at_the_windup_and_not_before() {
        let _statics = lock_statics();
        forget("a test starting");
        assert!(!take_due_throw(0.0), "nothing booked at the start");

        book(10.0);
        assert!(!take_due_throw(10.0), "not on the frame of the body change");
        assert!(!take_due_throw(10.25));
        assert!(!take_due_throw(10.0 + WINDUP_SECONDS - 0.001));
        assert!(time(&THROW_AFTER).is_some(), "still booked");

        assert!(take_due_throw(10.0 + WINDUP_SECONDS), "due now");
        assert!(time(&THROW_AFTER).is_none(), "consumed");
        assert!(!take_due_throw(10.51), "not twice");
        assert!(!take_due_throw(9999.0));

        // A frame that lands a little late still fires it -- a hitch can hand
        // the clock up to 1.0s in one step -- but one that lands long after
        // means the camera was elsewhere, and the throw is dropped, not
        // played on whatever grenade is in hand by then.
        book(20.0);
        assert!(take_due_throw(20.0 + WINDUP_SECONDS + STALE_THROW_SECONDS));
        book(30.0);
        assert!(!take_due_throw(
            30.0 + WINDUP_SECONDS + STALE_THROW_SECONDS + 0.001
        ));
        assert!(time(&THROW_AFTER).is_none(), "dropped, not kept");
    }

    /// A booked throw belongs to the grenade that was wound up. If the
    /// viewmodel is a different weapon by the time it would fire -- a death,
    /// a switch, or the camera moving to another player -- it must not play,
    /// and nothing of the throw before it may linger either.
    #[test]
    fn forgetting_cancels_the_booked_throw_and_what_followed_the_last_one() {
        let _statics = lock_statics();
        forget("a test starting");

        book(10.0);
        THROWN_AT.store(9.0f64.to_bits(), Ordering::Relaxed);
        CAUGHT_AT.store(9.1f64.to_bits(), Ordering::Relaxed);
        WATCHED.store(77, Ordering::Relaxed);
        WOUND_UP.store(true, Ordering::Relaxed);
        forget("weapon changed");
        assert!(!take_due_throw(10.0 + WINDUP_SECONDS), "cancelled");
        assert!(time(&THROWN_AT).is_none() && time(&CAUGHT_AT).is_none());
        assert_eq!(WATCHED.load(Ordering::Relaxed), -1);
        assert!(!WOUND_UP.load(Ordering::Relaxed));

        // And a wind-up after it books a fresh throw of its own.
        book(30.0);
        assert!(!take_due_throw(30.1));
        assert!(take_due_throw(30.0 + WINDUP_SECONDS));
    }

    /// A throw `since_throw` seconds old, the grenade found and still out.
    fn out(since_throw: f64) -> Throw {
        Throw {
            since_throw,
            found: true,
            present: true,
            pickup_after: None,
            could_have_shown: true,
            unseen: Unseen::PlainUnlessPickup,
            since_catch: None,
            since_primed_throw: None,
            new_grenade: false,
            drew_next: false,
            wound_up: false,
            wind_up_after: WIND_UP_AFTER_CATCH_STICK,
        }
    }

    #[test]
    fn a_grenade_that_leaves_the_world_at_once_was_caught() {
        // The median catch: gone 0.13s after it appeared.
        assert_eq!(
            next_step(Throw {
                present: false,
                ..out(0.13)
            }),
            Step::Catch(Caught::LeftTheWorld)
        );
        // The slowest catch measured.
        assert_eq!(
            next_step(Throw {
                present: false,
                ..out(1.5)
            }),
            Step::Catch(Caught::LeftTheWorld)
        );
        // One that lasted to its fuse exploded; nobody caught it.
        assert_ne!(
            next_step(Throw {
                present: false,
                drew_next: true,
                ..out(3.1)
            }),
            Step::Catch(Caught::LeftTheWorld)
        );
    }

    /// A throw whose grenade is never seen, `since_throw` seconds old.
    fn unseen(since_throw: f64) -> Throw {
        Throw {
            found: false,
            present: false,
            ..out(since_throw)
        }
    }

    #[test]
    fn a_grenade_never_seen_with_the_throwers_pickup_sound_was_caught() {
        let heard = |since: f64, after: f64| Throw {
            pickup_after: Some(after),
            ..unseen(since)
        };
        assert_eq!(
            next_step(heard(0.25, 0.221)),
            Step::Catch(Caught::PickupSound { after: 0.221 })
        );
        // In the throw's own update, before the booked throw has played.
        assert_eq!(
            next_step(heard(0.0, -0.03)),
            Step::Catch(Caught::PickupSound { after: -0.03 })
        );
        // A slow catch after a stick's draw still counts.
        assert_eq!(
            next_step(Throw {
                drew_next: true,
                ..heard(1.3, 1.289)
            }),
            Step::Catch(Caught::PickupSound { after: 1.289 })
        );
    }

    /// A booked throw can play a few updates before the real one: a pickup
    /// sound then waits until the grenade would have shown (#1817's review).
    #[test]
    fn a_pickup_sound_before_the_grenade_could_have_shown_waits() {
        let early = Throw {
            pickup_after: Some(0.0),
            could_have_shown: false,
            ..unseen(0.02)
        };
        assert_eq!(next_step(early), Step::Nothing);
        assert!(!could_have_shown(None, SETTLE_SECONDS - 0.01));
        assert!(could_have_shown(None, SETTLE_SECONDS));
        assert!(could_have_shown(Some(0.0), 0.0));
    }

    /// A spectator client's recording leaves out nearly every thrown grenade
    /// (#1817): with no pickup sound either, the throw was a plain one, and a
    /// stick still in hand is drawn as after any throw.
    #[test]
    fn a_grenade_never_seen_without_a_pickup_sound_is_a_plain_throw() {
        assert_eq!(next_step(unseen(0.1)), Step::Nothing);
        assert_eq!(next_step(unseen(0.2)), Step::Nothing);
        assert_eq!(next_step(unseen(0.5)), Step::DrawNext);
        assert_eq!(
            next_step(Throw {
                drew_next: true,
                ..unseen(1.4)
            }),
            Step::Nothing
        );
    }

    /// In a play that has shown thrown grenades beside their throwers, or
    /// with no server sounds heard, a grenade never seen was caught before
    /// the next update, as before #1817.
    #[test]
    fn where_unseen_means_caught_a_grenade_never_seen_was_caught_at_once() {
        let shown = |since: f64| Throw {
            unseen: Unseen::Caught,
            ..unseen(since)
        };
        assert_eq!(next_step(shown(0.1)), Step::Nothing);
        assert_eq!(next_step(shown(0.2)), Step::Catch(Caught::NeverSeen));
        // A pickup sound before then still dates the catch.
        assert_eq!(
            next_step(Throw {
                pickup_after: Some(0.05),
                ..shown(0.06)
            }),
            Step::Catch(Caught::PickupSound { after: 0.05 })
        );
        // A seen grenade still out is not caught.
        assert_eq!(
            next_step(Throw {
                unseen: Unseen::Caught,
                ..out(0.5)
            }),
            Step::DrawNext
        );
    }

    #[test]
    fn unseen_means_caught_once_a_play_shows_thrown_grenades_or_no_sound_is_heard() {
        assert_eq!(unseen_means(true, false), Unseen::PlainUnlessPickup);
        assert_eq!(unseen_means(true, true), Unseen::Caught);
        assert_eq!(unseen_means(false, false), Unseen::Caught);
        assert_eq!(unseen_means(false, true), Unseen::Caught);
    }

    /// A frame of `apply()` at `client` seconds, the demo clock at `world`,
    /// play `play`, sounds heard.
    fn frame(client: f64, world: f64, play: u64) -> Playback {
        Playback {
            client,
            world: Some((world, 1.0)),
            play,
            sounds_heard: true,
        }
    }

    /// The flag that a play shows thrown grenades lasts that play only.
    #[test]
    fn a_play_that_showed_thrown_grenades_says_so_until_the_next_play() {
        let _statics = lock_statics();
        forget("a test starting");
        LAST_CLIENT.store(0, Ordering::Relaxed);
        follow_playback(frame(10.0, 100.0, 5));
        WORLD_GRENADES_PLAY.store(0, Ordering::Relaxed);
        assert_eq!(unseen_now(), Unseen::PlainUnlessPickup);
        WORLD_GRENADES_PLAY.store(5 + 1, Ordering::Relaxed);
        assert_eq!(unseen_now(), Unseen::Caught);
        follow_playback(frame(10.01, 0.0, 6));
        assert_eq!(unseen_now(), Unseen::PlainUnlessPickup);
        // No server sounds: caught, whatever the play shows.
        follow_playback(Playback {
            sounds_heard: false,
            ..frame(10.02, 0.01, 6)
        });
        assert_eq!(unseen_now(), Unseen::Caught);
        WORLD_GRENADES_PLAY.store(0, Ordering::Relaxed);
        LAST_CLIENT.store(0, Ordering::Relaxed);
    }

    #[test]
    fn a_seek_another_play_or_a_capped_frame_is_a_jump() {
        let at = |client: f64, world: f64| frame(client, world, 1);
        assert_eq!(
            jumped(&frame(0.0, 0.0, 1), &at(5.0, 50.0)),
            None,
            "first frame"
        );
        assert_eq!(jumped(&at(5.0, 50.0), &at(5.01, 50.01)), None);
        assert!(
            jumped(&at(5.0, 50.0), &at(5.01, 60.0)).is_some(),
            "seek forward"
        );
        assert!(
            jumped(&at(5.0, 50.0), &at(5.01, 40.0)).is_some(),
            "seek back"
        );
        assert!(
            jumped(&at(5.0, 50.0), &at(6.0, 51.0)).is_some(),
            "capped frame"
        );
        assert!(
            jumped(&at(5.0, 50.0), &frame(5.01, 50.01, 2)).is_some(),
            "another play"
        );
        // Slow motion: the demo clock runs at its time scale.
        let slow = Playback {
            world: Some((50.0025, 0.25)),
            ..at(5.01, 0.0)
        };
        assert_eq!(jumped(&at(5.0, 50.0), &slow), None);
        // `playdemo`: no demo clock to compare.
        let no_clock = Playback {
            world: None,
            ..at(5.01, 0.0)
        };
        assert_eq!(jumped(&at(5.0, 50.0), &no_clock), None);
    }

    /// A seek in the middle of a throw's window forgets it: the frames after
    /// it are another moment of the demo (#1817's review).
    #[test]
    fn a_seek_in_the_middle_of_a_throw_forgets_it() {
        let _statics = lock_statics();
        forget("a test starting");
        LAST_CLIENT.store(0, Ordering::Relaxed);
        follow_playback(frame(20.0, 300.0, 3));
        THROWN_AT.store(20.0f64.to_bits(), Ordering::Relaxed);
        follow_playback(frame(20.1, 300.1, 3));
        assert_eq!(time(&THROWN_AT), Some(20.0), "an ordinary frame keeps it");
        follow_playback(frame(20.11, 250.0, 3));
        assert!(time(&THROWN_AT).is_none());
        book(20.2);
        follow_playback(frame(20.12, 400.0, 3));
        assert!(!take_due_throw(20.2 + WINDUP_SECONDS), "the booked one too");
        LAST_CLIENT.store(0, Ordering::Relaxed);
    }

    /// A grenade still out is no catch, whatever the thrower picks up
    /// meanwhile: a catch takes it out of the world in the same update.
    #[test]
    fn a_pickup_sound_while_the_grenade_is_still_out_is_not_a_catch() {
        let t = Throw {
            pickup_after: Some(0.3),
            ..out(0.3)
        };
        assert_eq!(next_step(t), Step::Nothing);
    }

    #[test]
    fn only_a_pickup_sound_near_the_throw_is_its_catch() {
        assert_eq!(pickup_after_throw(None, None, 50.0), None);
        assert_eq!(pickup_after_throw(Some(50.25), None, 50.0), Some(0.25));
        assert_eq!(
            pickup_after_throw(Some(50.0 + CAUGHT_WITHIN_SECONDS), None, 50.0),
            Some(CAUGHT_WITHIN_SECONDS)
        );
        // Later than the slowest catch: something else was picked up.
        assert_eq!(pickup_after_throw(Some(51.6), None, 50.0), None);
        // In the throw's own update, heard before the booked throw played.
        let sound = Some(49.95);
        assert!(pickup_after_throw(Some(49.95), sound, 50.0).is_some());
        // Before the throw's sound, or before the booking with none heard.
        assert_eq!(pickup_after_throw(Some(49.9), sound, 50.0), None);
        assert_eq!(pickup_after_throw(Some(49.95), None, 50.0), None);
    }

    #[test]
    fn only_a_throw_sound_near_the_booked_throw_is_its_own() {
        assert_eq!(throw_sound_of(Some(50.03), 50.0), Some(50.03));
        assert_eq!(throw_sound_of(Some(49.9), 50.0), Some(49.9));
        // The last throw's, a wind-up or more before.
        assert_eq!(throw_sound_of(Some(49.0), 50.0), None);
        assert_eq!(throw_sound_of(None, 50.0), None);
    }

    /// Two throws in a row (#1817's review): the first one's catch, and a
    /// pickup during the second's wind-up, are not the second's catch.
    #[test]
    fn the_last_throws_catch_is_not_the_next_ones() {
        // First throw at 10.0, caught (pickup) at 10.3. The second's pin pull
        // at 10.6, its throw at 11.1 with its sound.
        let second = throw_sound_of(Some(11.1), 11.1);
        assert_eq!(pickup_after_throw(Some(10.3), second, 11.1), None);
        // A pickup 0.35-0.5 s after the second pin pull, during its wind-up.
        assert_eq!(pickup_after_throw(Some(10.95), second, 11.1), None);
        assert_eq!(pickup_after_throw(Some(11.09), second, 11.1), None);
        // Its own catch.
        assert!(
            pickup_after_throw(Some(11.3), second, 11.1).is_some_and(|d| (d - 0.2).abs() < 1e-9)
        );
        // With the throw sound not heard, the booking is the earliest.
        assert_eq!(pickup_after_throw(Some(11.05), None, 11.1), None);
    }

    #[test]
    fn the_pickup_and_throw_sounds_are_noted_for_the_player_they_came_from() {
        let _statics = lock_statics();
        on_server_sound(7, b"items/weaponpickup.wav", 12.5);
        assert_eq!(heard_at(&PICKUP_HEARD_AT, 7), Some(12.5));
        on_server_sound(7, b"weapons/grenthrow.wav", 13.0);
        assert_eq!(heard_at(&THROW_SOUND_AT, 7), Some(13.0));
        assert_eq!(heard_at(&PICKUP_HEARD_AT, 7), Some(12.5));
        // Another sound, or one from an entity that is not a player, is not.
        on_server_sound(7, b"weapons/garand_shoot.wav", 14.0);
        on_server_sound(0, b"items/weaponpickup.wav", 13.0);
        on_server_sound(-1, b"items/weaponpickup.wav", 13.0);
        on_server_sound(400, b"items/weaponpickup.wav", 13.0);
        assert_eq!(heard_at(&PICKUP_HEARD_AT, 7), Some(12.5));
        assert_eq!(heard_at(&PICKUP_HEARD_AT, 0), None);
        assert_eq!(heard_at(&PICKUP_HEARD_AT, 400), None);
        PICKUP_HEARD_AT[7].store(0, Ordering::Relaxed);
        THROW_SOUND_AT[7].store(0, Ordering::Relaxed);
    }

    /// What the frames after one throw decide, played at 100 fps: the time
    /// of the catch, or `None` for a plain throw. `grenade` is when the
    /// thrown grenade appeared beside the thrower and how long it stayed, as
    /// a recording carries it; `throw_sound` when the throw's sound came,
    /// `pickup` when the thrower's pickup sound came, all from the booked
    /// throw; `unseen` what a grenade never seen means in this play.
    fn catch_time(
        grenade: Option<(f64, f64)>,
        throw_sound: Option<f64>,
        pickup: Option<f64>,
        unseen: Unseen,
    ) -> Option<f64> {
        let mut drew_next = false;
        let mut found = false;
        for frame in 0..300 {
            let since_throw = f64::from(frame) / 100.0;
            let in_world = grenade
                .is_some_and(|(born, life)| since_throw >= born && since_throw < born + life);
            found |= in_world && since_throw <= FIND_WITHIN_SECONDS;
            let sound = throw_sound_of(throw_sound.filter(|at| *at <= since_throw), 0.0);
            let heard = pickup.filter(|at| *at <= since_throw);
            let step = next_step(Throw {
                since_throw,
                found,
                present: in_world,
                pickup_after: pickup_after_throw(heard, sound, 0.0),
                could_have_shown: could_have_shown(sound, since_throw),
                unseen,
                drew_next,
                ..out(0.0)
            });
            match step {
                Step::Catch(_) => return Some(since_throw),
                Step::DrawNext => drew_next = true,
                _ => {}
            }
        }
        None
    }

    /// Every throw in `rolyat5k.dem` (a spectator client's recording of a
    /// KTP proxy, 17 `grenthrow.wav` throws, no thrown grenade in the world
    /// beside any): the thrower's pickup sound after each, as
    /// `grenade_prime_probe --list` reads it from the throw's sound. The old
    /// rule read all 17 as caught at 0.2 s; every catch now lands when its
    /// sound did. Entity 10's at 50.81 s has no pickup sound, so the sound
    /// reads no catch: it was his last grenade, and [`weapon_changed`] catches
    /// it on its own when it comes back into his hand 0.70 s later (seen in
    /// the game).
    #[test]
    fn a_spectator_clients_recording_reads_catches_from_the_pickup_sound() {
        let pickups = [
            Some(0.221),
            Some(0.114),
            Some(0.221),
            Some(0.279),
            Some(0.557),
            Some(0.193),
            Some(0.168),
            Some(0.618),
            Some(0.336), // gskiLL, viewdemo bar 18:31:41, caught at 18:31:75
            None,        // entity 10 at 50.81 s, his last grenade
            Some(0.225),
            Some(0.221),
            Some(0.054),
            Some(1.289),
            Some(0.618),
            Some(0.111),
            Some(0.225),
        ];
        let read: Vec<Option<f64>> = pickups
            .iter()
            .map(|p| catch_time(None, Some(0.0), *p, Unseen::PlainUnlessPickup))
            .collect();
        assert_eq!(read.iter().filter(|c| c.is_some()).count(), 16);
        assert_eq!(read[9], None, "entity 10's throw has no pickup sound");
        for (pickup, caught) in pickups.iter().zip(&read) {
            if let (Some(pickup), Some(caught)) = (pickup, caught) {
                assert!(
                    (caught - pickup).abs() <= 0.011,
                    "caught at {caught}, the sound at {pickup}"
                );
            }
        }
    }

    /// The same rules on a proxy's own recording
    /// (`wsod25_grp1_h1_hltv`), where the thrown grenade is in the world and
    /// the play has shown it: a catch seen leaving at the pickup sound's
    /// update, a grenade caught in the throw's own update (never seen, the
    /// sound at once), one never seen and no sound (caught, as before #1817),
    /// one left to its fuse with an unrelated pickup, and one with none.
    #[test]
    fn a_proxys_recording_reads_the_same_catches_as_before() {
        let shown = Unseen::Caught;
        // Caught after 0.130 s, pickup +0.130 s.
        assert!(
            catch_time(Some((0.0, 0.13)), Some(0.0), Some(0.13), shown).is_some_and(|t| t <= 0.14)
        );
        // Caught after 0.784 s.
        assert!(
            catch_time(Some((0.0, 0.784)), Some(0.0), Some(0.784), shown).is_some_and(|t| t <= 0.8)
        );
        // Never in the world, pickup +0.000 s.
        assert_eq!(catch_time(None, Some(0.0), Some(0.0), shown), Some(0.0));
        // Never in the world, no pickup (6 of 8,413 throws).
        assert_eq!(catch_time(None, Some(0.0), None, shown), Some(0.2));
        // Left to its fuse; a pickup 1.789 s on is something else.
        assert_eq!(
            catch_time(Some((0.0, 2.5)), Some(0.0), Some(1.789), shown),
            None
        );
        // Left to its fuse; the thrower picked something up 0.553 s on.
        assert_eq!(
            catch_time(Some((0.0, 2.5)), Some(0.0), Some(0.553), shown),
            None
        );
        assert_eq!(catch_time(Some((0.0, 2.5)), Some(0.0), None, shown), None);
    }

    /// The booked throw ran ahead of the real one, whose grenade appears at
    /// +0.05 s with its sound; a pickup heard at -0.1 s is not its catch
    /// (#1817's review), whether or not the throw's sound is heard.
    #[test]
    fn a_pickup_before_the_real_throw_is_not_its_catch() {
        for unseen in [Unseen::PlainUnlessPickup, Unseen::Caught] {
            assert_eq!(
                catch_time(Some((0.05, 2.5)), Some(0.05), Some(-0.1), unseen),
                None
            );
            assert_eq!(
                catch_time(Some((0.05, 2.5)), None, Some(-0.1), unseen),
                None
            );
        }
    }

    #[test]
    fn with_the_grenade_still_out_the_next_one_is_drawn_at_half_a_second() {
        assert_eq!(next_step(out(0.3)), Step::Nothing);
        assert_eq!(next_step(out(0.5)), Step::DrawNext);
        assert_eq!(
            next_step(Throw {
                drew_next: true,
                ..out(0.6)
            }),
            Step::Nothing
        );
        // A late catch still counts after the draw.
        assert_eq!(
            next_step(Throw {
                drew_next: true,
                present: false,
                ..out(0.9)
            }),
            Step::Catch(Caught::LeftTheWorld)
        );
    }

    #[test]
    fn a_caught_grenade_is_wound_up_at_the_median_and_only_once() {
        let caught = |since: f64| Throw {
            present: false,
            since_catch: Some(since),
            ..out(0.13 + since)
        };
        assert_eq!(next_step(caught(0.3)), Step::Nothing);
        assert_eq!(next_step(caught(0.7)), Step::WindUp);
        assert_eq!(
            next_step(Throw {
                wound_up: true,
                ..caught(0.9)
            }),
            Step::Nothing
        );
        // A hand grenade waits longer.
        let hand = Throw {
            wind_up_after: WIND_UP_AFTER_CATCH_HAND,
            ..caught(0.7)
        };
        assert_eq!(next_step(hand), Step::Nothing);
        // No draw while a caught grenade is held.
        assert_ne!(next_step(caught(0.6)), Step::DrawNext);
    }

    #[test]
    fn a_new_grenade_beside_a_player_holding_a_caught_one_is_the_primed_throw() {
        let t = Throw {
            present: false,
            since_catch: Some(2.4),
            new_grenade: true,
            wound_up: true,
            ..out(2.5)
        };
        assert_eq!(next_step(t), Step::PrimedThrow);
        // Before any catch, a second grenade nearby is somebody else's.
        assert_ne!(
            next_step(Throw {
                new_grenade: true,
                ..out(0.2)
            }),
            Step::PrimedThrow
        );
    }

    #[test]
    fn after_the_primed_throw_a_grenade_left_in_hand_is_drawn() {
        let thrown = |since: f64, drew_next: bool| Throw {
            present: false,
            since_catch: Some(2.4 + since),
            since_primed_throw: Some(since),
            wound_up: true,
            drew_next,
            ..out(2.5 + since)
        };
        assert_eq!(next_step(thrown(0.2, false)), Step::Nothing);
        assert_eq!(next_step(thrown(0.5, false)), Step::DrawNext);
        assert_eq!(next_step(thrown(0.6, true)), Step::Nothing);
    }

    #[test]
    fn a_throw_is_forgotten_in_the_end() {
        assert_eq!(
            next_step(Throw {
                drew_next: true,
                ..out(12.1)
            }),
            Step::Forget
        );
    }

    #[test]
    fn only_world_grenade_models_count() {
        assert!(is_world_grenade("models/w_stick.mdl"));
        assert!(is_world_grenade("models/w_grenade.mdl"));
        assert!(is_world_grenade("models/w_mills.mdl"));
        assert!(is_world_grenade("models/w_mills2.mdl"));
        assert!(!is_world_grenade("models/p_stick.mdl"));
        assert!(!is_world_grenade("models/v_grenade.mdl"));
        assert!(!is_world_grenade("models/w_garand.mdl"));
        assert!(!is_world_grenade("models/player/us-inf/us-inf.mdl"));
    }

    /// The Allied case: the last hand grenade retires at the throw, the rifle
    /// comes up, and the catch is the grenade coming back.
    #[test]
    fn a_grenade_back_in_hand_right_after_a_throw_is_a_catch() {
        assert!(back_in_hand_is_a_catch(0.65));
        assert!(back_in_hand_is_a_catch(0.0));
        assert!(back_in_hand_is_a_catch(CAUGHT_WITHIN_SECONDS));
        // Later than any catch: the player picked a grenade up, or drew a
        // second one.
        assert!(!back_in_hand_is_a_catch(3.0));
        assert!(!back_in_hand_is_a_catch(-0.1));
    }

    #[test]
    fn a_throw_is_remembered_across_the_weapon_it_gave_way_to() {
        let _statics = lock_statics();
        forget("a test starting");
        let nothing = std::ptr::null_mut();

        // Thrown at 10.0, rifle up at 10.0: remembered.
        THROWN_AT.store(10.0f64.to_bits(), Ordering::Relaxed);
        assert!(!weapon_changed(10.0, None, nothing, false));
        assert_eq!(time(&THREW_THEN_SWITCHED_AT), Some(10.0));
        assert!(time(&THROWN_AT).is_none());

        // A booked throw the weapon change beat by a frame counts as thrown.
        forget("between cases");
        book(20.0);
        assert!(!weapon_changed(20.47, None, nothing, false));
        assert_eq!(time(&THREW_THEN_SWITCHED_AT), Some(20.5));

        // One still a long way off does not: the player changed their mind.
        forget("between cases");
        book(30.0);
        assert!(!weapon_changed(30.1, None, nothing, false));
        assert!(time(&THREW_THEN_SWITCHED_AT).is_none());

        // A grenade already caught is not remembered: the change away from
        // it is the primed throw.
        forget("between cases");
        THROWN_AT.store(50.0f64.to_bits(), Ordering::Relaxed);
        CAUGHT_AT.store(50.1f64.to_bits(), Ordering::Relaxed);
        assert!(!weapon_changed(50.6, None, nothing, false));
        assert!(time(&THREW_THEN_SWITCHED_AT).is_none());

        // And the camera moving to another player forgets it.
        THREW_THEN_SWITCHED_AT.store(40.0f64.to_bits(), Ordering::Relaxed);
        forget("spectated player changed");
        assert!(time(&THREW_THEN_SWITCHED_AT).is_none());
    }

    #[test]
    fn the_hand_grenades_draw_at_once_and_the_stick_does_not() {
        assert!(draws_at_once("models/v_grenade.mdl"));
        assert!(draws_at_once("models/v_mills.mdl"));
        assert!(!draws_at_once("models/v_stick.mdl"));
    }

    #[test]
    fn the_stick_winds_up_sooner_than_the_hand_grenades() {
        assert_eq!(
            wind_up_after_catch("models/v_stick.mdl"),
            WIND_UP_AFTER_CATCH_STICK
        );
        assert_eq!(
            wind_up_after_catch("models/v_grenade.mdl"),
            WIND_UP_AFTER_CATCH_HAND
        );
        assert_eq!(
            wind_up_after_catch("models/v_mills.mdl"),
            WIND_UP_AFTER_CATCH_HAND
        );
    }
}
