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
#[path = "grenade_tests.rs"]
mod tests;
