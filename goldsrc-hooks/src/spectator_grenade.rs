//! `ds_spec_grenade_cam`: puts the view on a thrown grenade and keeps it
//! there until it blows up, so a movie can ride along and HLAE's
//! `mirv_camexport_mode` can save where the grenade was (part of #466).
//!
//! | value | whose next grenade |
//! | --- | --- |
//! | `0` | off, the view is the game's |
//! | `1` | the player being watched, in first person or a chase camera |
//! | `2` | anyone |
//! | a name, or part of one | that player |
//! | `#5` | player number 5 (`ds_hud_deathmsg players` lists them) |
//!
//! Which grenade, and for how long, is [`ride`]: one grenade from its first
//! throw to its blast, through every hand that picks it up on the way. One
//! already out when the setting goes on, or where a seek lands, is taken too,
//! from there on. After
//! the blast the view stays where it went off until the value is set to `0`
//! or changed, or the demo jumps or another one plays; then the next grenade
//! is taken.
//!
//! ## What it reads
//!
//! - **The grenade**: every entity the engine is about to draw passes
//!   `HUD_AddEntity` ([`before_add_entity`]) with the place it is drawn at
//!   this frame, before the view is worked out. Its `owner` is the thrower.
//!   A model hidden with `ds_map_hide_asset` is followed all the same.
//! - **A pickup**: `items/weaponpickup.wav` on a player, in the update the
//!   grenade leaves in ([`on_server_sound`]). When the server's sounds
//!   can't be heard, who stands there with a grenade in hand.
//! - **A first throw**: `weapons/grenthrow.wav` on the thrower, which a live
//!   grenade thrown again doesn't make.
//! - **A first throw caught at once**, which the demo then never shows in the
//!   air: that throw's sound and the pickup's on the same player.
//! - **The blast**: the `events/effects/explosion.sc` event's own sound,
//!   where the grenade was ([`on_event_sound`]). The client gives it no
//!   entity number.
//! - **The hand**: [`hand`]. With no grenade model drawn in it, the holder's
//!   own eyes.
//!
//! ## What it writes
//!
//! Only this frame's view, after `client.dll`'s own `V_CalcRefdef`, and
//! `simorg` with it, so the engine draws the players and models around the
//! grenade and not those around the camera it left (`spectator_chase_pvs`
//! has that story); the game gets its own back afterwards. HLAE reads
//! the view after this, so its camera export holds it, and its own camera
//! path still wins. Meanwhile nobody's zoom shows (`hltv_fov::hold_zooms`).
//! [`handover`] says on which frame a ride starts and ends.
//!
//! It patches nothing of its own, but leans on what other modules have put
//! in: `map_sounds`' hook on the server's sounds for the pickups, which
//! turning this on installs, and `studio_draw`'s for the hand and for what
//! stays undrawn.
//!
//! The grenade the view is inside is not drawn, nor is its holder; the
//! player watched in first person, whom the game leaves out, is.
//!
//! It works in an HLTV demo, and in a POV demo played with `dem_forcehltv 1`
//! while the recording player's game was being sent the grenade. When the
//! demo has no blast for it, the view stays. A POV demo played as recorded, and
//! live play, are left alone. A review has the camera to itself, so the setting
//! waits until it is over (`review_lock`).

use std::cell::RefCell;
use std::ffi::CStr;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use crate::engine::{self, ClEntityS, RefParamsPartial, Vec3};
use crate::hltv_fov;
use crate::names::console_name;
use crate::playback_jump::{PlaybackClock, jumped, went_back};
use crate::setting::Cvar;

mod console;
mod hand;
mod handover;
mod ride;
#[cfg(test)]
mod ride_tests;
mod whose;

use console::Line;
use hand::Hand;
use handover::{Handover, Lent, Look, left_out};
use ride::{Frame, Grenade, News, Person, Ride, V, View, Whose};
use whose::{Ask, Fit};

/// The cvar: whose next grenade the view rides.
pub const NAME: &str = console_name!("spec_grenade_cam");
pub static CVAR: Cvar = Cvar::new();

/// Whether the value asks for a grenade and a demo plays as HLTV: nothing
/// else here does any work without it.
static ON: AtomicBool = AtomicBool::new(false);
/// Whether the view is on a grenade this frame.
static AWAY: AtomicBool = AtomicBool::new(false);
/// Whether the next frame is to be got ready for a grenade's view.
static WANTED: AtomicBool = AtomicBool::new(false);
/// The grenade the view is inside, or -1.
static INSIDE: AtomicI32 = AtomicI32::new(-1);
/// The in-eye player [`draws_anyway`] let through for this frame, or -1.
static LET_THROUGH: AtomicI32 = AtomicI32::new(-1);
/// The in-eye player let through for a frame that is theirs after all, or -1.
static HIDE_AGAIN: AtomicI32 = AtomicI32::new(-1);

/// The sound of a player picking something up.
const PICKUP_SAMPLE: &[u8] = b"weaponpickup.wav";
/// The sound of a grenade's first throw.
const THROW_SAMPLE: &[u8] = b"grenthrow.wav";
/// In the name of every explosion's sample.
const BLAST_SAMPLE: &[u8] = b"explo";
/// How long the view stays where the grenade was picked up for a first draw
/// of it in the hand. After that, the holder's eyes.
const HAND_SECONDS: f64 = 0.1;
/// How often a name is looked for, and the player found checked.
const NAME_SECONDS: f64 = 1.0;

struct State {
    ride: Ride,
    hand: Hand,
    clock: PlaybackClock,
    /// The value as last read, and what it asks for.
    text: Vec<u8>,
    ask: Ask,
    /// The play of the demo that ran in the last frame.
    was_playing: Option<u64>,
    /// What a line about the value is in this frame.
    about: Line,
    /// The player a name was last found to be, and when.
    named: (f64, Option<i32>),
    /// What was last said of the name.
    told_fit: Option<Fit>,
    /// The play of a demo the "not in this demo" line was said in.
    told_play: Option<u64>,
    /// This frame's entities, gathered until the view is worked out.
    grenades: Vec<Grenade>,
    people: Vec<(Person, V)>,
    /// Who holds it, and since when.
    held: Option<(i32, f64)>,
    handover: Handover,
    lent: Lent,
    /// The player who recorded the POV demo playing, once it has been read.
    recorder: Option<i32>,
}

thread_local! {
    /// The engine thread's only.
    static STATE: RefCell<State> = const { RefCell::new(State::new()) };
}

impl State {
    const fn new() -> Self {
        Self {
            ride: Ride::new(),
            hand: Hand::NONE,
            clock: PlaybackClock::NONE,
            text: Vec::new(),
            ask: Ask::Off,
            was_playing: None,
            about: Line::Notice,
            named: (0.0, None),
            told_fit: None,
            told_play: None,
            grenades: Vec::new(),
            people: Vec::new(),
            held: None,
            handover: Handover::NONE,
            lent: Lent::NONE,
            recorder: None,
        }
    }

    fn restart(&mut self) {
        self.ride.restart();
        self.held = None;
        // A name is looked for again at once.
        self.named = (f64::NEG_INFINITY, None);
    }
}

/// Runs `with` on the state, or nothing when this thread is already in it.
fn with_state<R>(with: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|state| {
        state
            .try_borrow_mut()
            .ok()
            .map(|mut state| with(&mut state))
    })
}

/// Whether a grenade is asked for while a demo plays as HLTV.
#[inline]
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Whether the frame being drawn has the view on a grenade.
pub fn away() -> bool {
    AWAY.load(Ordering::Relaxed)
}

fn vector(v: &Vec3) -> V {
    [v.x, v.y, v.z]
}

fn report(line: &str) {
    unsafe { crate::debug::report(&format!("spectator_grenade: {line}")) };
}

/// An entity the engine is about to add to the frame: notes a thrown grenade
/// and a player. Call it only while [`on`].
///
/// # Safety
///
/// On the engine's thread; `entity` is the engine's `cl_entity_t` for this
/// call, or null.
pub unsafe fn before_add_entity(entity: *const ClEntityS, model: &str) {
    // Safety: the caller's.
    let Some(entity) = (unsafe { entity.as_ref() }) else {
        return;
    };
    if entity.player != 0 {
        let person = person(entity);
        with_state(|state| {
            state.people.retain(|(p, _)| p.index != person.0.index);
            state.people.push(person);
        });
        return;
    }
    let owner = entity.curstate.owner;
    if !(1..=32).contains(&owner) || !crate::anim_fix::is_world_grenade(model) {
        return;
    }
    let grenade = Grenade {
        index: entity.index,
        owner,
        drawn: vector(&entity.origin),
        newest: vector(&entity.curstate.origin),
    };
    with_state(|state| {
        state.grenades.retain(|g| g.index != grenade.index);
        state.grenades.push(grenade);
    });
}

/// Whether a player has a live grenade in hand still. The client can hold a
/// living player as dead for a whole life in a POV demo played as HLTV
/// (`forcehltv_camera`), so their health has to say so too.
fn has_it(grenade_in_hand: bool, dead: Option<bool>, health: Option<i32>) -> bool {
    grenade_in_hand
        && !(dead == Some(true) && health.is_none_or(crate::forcehltv_camera::dead_by_health))
}

/// The player in the viewer's own slot. A real HLTV demo has nobody there, but
/// a POV demo played as HLTV puts the viewer in the last slot, which can be
/// someone's, the recorder's too (`docs/goldsrc_forcehltv_pov.md`). They
/// are then drawn where the last frame's view was, not where they are.
fn viewer() -> Option<i32> {
    player_numbered(engine::local_player()?.index)
}

/// An entity's number, when it is a player's. One the engine has not filled in
/// reads 0, and shells and gibs have that number too. In a real HLTV demo the
/// viewer's was 1, which no player there has.
fn player_numbered(index: i32) -> Option<i32> {
    (1..=32).contains(&index).then_some(index)
}

/// The place of a player's entity, when it is theirs: not for one at the map's
/// origin, as a POV demo's file has its recorder should the demo player not
/// have put them in their place, nor for one in the viewer's slot.
fn own_place(index: i32, origin: V, viewer: Option<i32>) -> Option<V> {
    (origin != [0.0; 3] && viewer != Some(index)).then_some(origin)
}

/// The players left undrawn while the view is on a grenade ([`away`]), who get
/// no name plate then either.
pub fn undrawn_while_away() -> [Option<i32>; 2] {
    [hand::holder(), viewer()]
}

/// A player as the rules want them, and where their eyes are.
fn person(entity: &ClEntityS) -> (Person, V) {
    let in_hand = engine::engine_studio().is_some_and(|studio| {
        // Safety: the engine's own accessor, with the index the demo sent;
        // null for one it has no model for.
        let held = unsafe { (studio.get_model_by_index)(entity.curstate.weaponmodel).as_ref() };
        held.is_some_and(|model| hand::is_held_grenade(&model.name_str()))
    });
    let base = engine::client_module_base();
    let dead = base.and_then(|base| crate::player_info::is_dead(base, entity.index));
    let health = base.and_then(|base| crate::player_info::health(base, entity.index));
    let origin = vector(&entity.origin);
    let eye = crate::spectator_eye::eye_above_origin(entity);
    (
        Person {
            index: entity.index,
            origin: own_place(entity.index, origin, viewer()),
            // As the in-eye camera reads them.
            looking: [
                crate::spectator_eye::prone_pitch::view_degrees(entity.angles.x),
                entity.angles.y,
            ],
            holds_grenade: has_it(in_hand, dead, health),
        },
        [origin[0], origin[1], origin[2] + eye],
    )
}

/// Whether the client left out a player who should be drawn: the one watched
/// in first person, while the view is away on a grenade.
///
/// # Safety
///
/// As [`before_add_entity`].
pub unsafe fn draws_anyway(entity: *const ClEntityS) -> bool {
    if !WANTED.load(Ordering::Relaxed) {
        return false;
    }
    // Safety: the caller's.
    let Some(entity) = (unsafe { entity.as_ref() }) else {
        return false;
    };
    let theirs =
        entity.player != 0 && crate::spectator_target::in_eye_target() == Some(entity.index);
    if theirs {
        LET_THROUGH.store(entity.index, Ordering::Relaxed);
    }
    theirs
}

/// The player who recorded the POV demo playing as HLTV, as its file says.
/// The first ask has it read.
fn recorder() -> Option<i32> {
    if crate::forcehltv_now::loaded_forced() != Some(true) {
        return None;
    }
    match crate::lookahead::recording()? {
        crate::lookahead::Recording::Pov { recorder } => Some(recorder),
        crate::lookahead::Recording::Spectator => None,
    }
}

/// A sound the server started on `entity`.
pub fn on_server_sound(entity: i32, sample: &[u8]) {
    if on() && sample.ends_with(PICKUP_SAMPLE) {
        with_state(|state| {
            state.recorder = recorder();
            state.ride.note_pickup(entity);
        });
    } else if on() && sample.ends_with(THROW_SAMPLE) {
        with_state(|state| state.ride.note_throw(entity));
    }
}

/// A sound one of the game's events plays for `entity` at a place: the blast,
/// when it is an explosion's.
///
/// # Safety
///
/// `origin` is null or three floats.
pub unsafe fn on_event_sound(entity: i32, sample: &[u8], origin: *const f32) {
    let blast = || {
        sample
            .windows(BLAST_SAMPLE.len())
            .any(|part| part == BLAST_SAMPLE)
    };
    if !on() || origin.is_null() || !blast() {
        return;
    }
    // Safety: the caller's.
    let at = unsafe { [*origin, *origin.add(1), *origin.add(2)] };
    with_state(|state| state.ride.note_blast(entity, at));
}

/// Whether [`leaves_out_part`] has anything to say this frame.
#[inline]
pub fn leaves_any_out() -> bool {
    away() || follows_a_hand() || HIDE_AGAIN.load(Ordering::Relaxed) >= 0
}

/// Whether the grenade is in a hand, whose place comes from drawing it.
#[inline]
pub fn follows_a_hand() -> bool {
    hand::followed()
}

/// Whether a model has to be posed though it is out of the view: the holder,
/// and what they hold.
///
/// # Safety
///
/// `entity` is the entity being drawn, or null.
pub unsafe fn needs_posed(entity: *const ClEntityS) -> bool {
    // Safety: the caller's.
    unsafe { entity.as_ref() }.is_some_and(hand::is_of_the_holder)
}

/// A part of a model the renderer is about to draw: whether it stays
/// undrawn, as the grenade's holder does. Call it only while
/// [`leaves_any_out`].
///
/// # Safety
///
/// As [`hand::part_drawn`].
pub unsafe fn leaves_out_part(entity: *const ClEntityS, header: *const u8) -> bool {
    // Safety: the caller's.
    let Some((index, is_player)) =
        (unsafe { entity.as_ref() }).map(|entity| (entity.index, entity.player != 0))
    else {
        return false;
    };
    let (inside, hide_again) = (
        INSIDE.load(Ordering::Relaxed),
        HIDE_AGAIN.load(Ordering::Relaxed),
    );
    if left_out((index, is_player), away(), inside, hide_again, viewer()) {
        return true;
    }
    let Some(studio) = engine::engine_studio().filter(|_| follows_a_hand()) else {
        return false;
    };
    let player = |number| {
        engine::engfuncs().map_or(std::ptr::null(), |engfuncs| {
            // Safety: the engine's own entity table; null for a bad index.
            unsafe { (engfuncs.get_entity_by_index)(number) }.cast_const()
        })
    };
    // Safety: the caller's.
    let theirs = with_state(|state| unsafe {
        hand::part_drawn(studio, entity, player, header, &mut state.hand)
    });
    // On the frame before the view is there they are drawn, and already noted.
    away() && theirs == Some(true)
}

/// Runs after `client.dll`'s own `V_CalcRefdef` and everything else that
/// moves the camera, before the frame's position is recorded.
///
/// # Safety
///
/// On the engine's thread; `pparams` is the engine's `ref_params_s` for this
/// view, valid for the call, or null.
pub unsafe fn after_calc_refdef(pparams: *mut RefParamsPartial, main_view: bool) {
    if !main_view {
        return;
    }
    // Safety: the caller's.
    let Some(params) = (unsafe { pparams.as_mut() }) else {
        return;
    };
    let view = with_state(|state| {
        let ride = state.frame();
        state.grenades.clear();
        state.people.clear();
        let zoom_back = hltv_fov::hold_zooms(ride.is_some());
        let view = state.handover.next(ride, zoom_back);
        WANTED.store(state.handover.wanted(), Ordering::Relaxed);
        if ride.is_some() || view.is_none() {
            INSIDE.store(state.ride.rides().unwrap_or(-1), Ordering::Relaxed);
            hand::follow(state.ride.holder());
        }
        view
    })
    .flatten();
    let was_away = AWAY.swap(view.is_some(), Ordering::Relaxed);
    let let_through = LET_THROUGH.swap(-1, Ordering::Relaxed);
    let hide_again = if view.is_some() { -1 } else { let_through };
    HIDE_AGAIN.store(hide_again, Ordering::Relaxed);

    let play = crate::demo_locate::plays();
    let roaming = crate::spectator_target::is_roaming();
    if let Some((at, [pitch, yaw])) = view {
        with_state(|state| state.lent.write(play, params.simorg, roaming, at));
        crate::view_override::place(params, at, [pitch, yaw, 0.0]);
        params.simorg = at;
    } else if was_away
        && let Some(spot) =
            with_state(|state| state.lent.give_back(play, params.simorg, roaming)).flatten()
    {
        if roaming {
            // The client has just worked its view out from the blast's place.
            for (axis, spot) in spot.into_iter().enumerate() {
                params.vieworg[axis] += spot - params.simorg[axis];
            }
        }
        params.simorg = spot;
    }
}

impl State {
    /// This frame's view, when it is on a grenade: where, and the pitch and
    /// yaw it looks.
    fn frame(&mut self) -> Option<Look> {
        let play = engine::playing_demo().then(crate::demo_locate::plays);
        let changed = self.read_value(play.is_some() && play == self.was_playing);
        self.was_playing = play;
        let in_a_review = crate::review_lock::locked();
        if changed && in_a_review && self.ask.may_ride(false) {
            self.say(console::REVIEW_LINE);
        }
        let plays = self.ask.may_ride(in_a_review) && self.demo_will_do();
        if ON.swap(plays, Ordering::Relaxed) != plays || !plays {
            self.restart();
            // Asked early, so the file is read before the first pickup.
            self.recorder = if plays { recorder() } else { None };
        }
        if !plays {
            // Nothing is followed meanwhile, so nothing has jumped by then.
            self.clock = PlaybackClock::NONE;
            return None;
        }
        if !self.follows_at(PlaybackClock::now(), crate::demo_seek::seeking()) {
            return None;
        }
        let time = self.clock.seconds();
        if self.about == Line::Reply
            && self.ask == Ask::Watched
            && crate::spectator_target::watched().is_none()
        {
            self.say(console::NOBODY_WATCHED_LINE);
        }
        let whose = self.whose(time);
        let people: Vec<Person> = self.people.iter().map(|(person, _)| *person).collect();
        let view = self.ride.step(&Frame {
            time,
            whose,
            grenades: &self.grenades,
            people: &people,
            recorder: self.recorder,
            viewer: viewer(),
            sounds_heard: crate::map_sounds::server_sounds_heard(),
        });
        for news in self.ride.take_news() {
            tell(&news);
        }
        match view? {
            View::At(at, looking) => {
                self.held = None;
                Some((at, looking))
            }
            View::InHand(by) => Some(self.in_hand(by, time)),
        }
    }

    /// On to this frame's clock, starting over when the demo didn't just run
    /// on: whether a grenade can be followed in this frame. Not in one that
    /// jumped, nor while a seek is still on its way (`seeking`): what is out
    /// on the way is not what the viewer went for. A seek's last steps are
    /// half a second each, too short to be told from the clock.
    fn follows_at(&mut self, clock: PlaybackClock, seeking: bool) -> bool {
        let before = std::mem::replace(&mut self.clock, clock);
        let why = jumped(&before, &clock).or(seeking.then_some("a seek is on its way"));
        if let Some(why) = why {
            // A seek is many small ones.
            if !self.ride.waits() {
                report(&format!("the next grenade again -- {why}"));
            }
            self.restart();
            self.recorder = recorder();
            return false;
        }
        if went_back(&before, &clock) {
            report("the next grenade again -- the demo went back a little");
            self.restart();
        } else if before.of_another_clock(&clock) {
            self.restart();
        }
        true
    }

    /// A line about the value, in the console and the log.
    fn say(&self, line: &str) {
        say(self.about, line);
    }

    /// Reads the cvar's text, and starts over when it changed: whether it did.
    /// `was_playing` when this demo already ran in the last frame.
    fn read_value(&mut self, was_playing: bool) -> bool {
        let cvar = CVAR.ptr();
        // Safety: a registered cvar lives until the client shuts down, when
        // `ptr` is null; its string is the engine's NUL-terminated copy.
        let text = unsafe {
            match cvar.as_ref() {
                Some(cvar) if !cvar.string.is_null() => CStr::from_ptr(cvar.string).to_bytes(),
                _ => b"0",
            }
        };
        let changed = text != self.text;
        self.about = Line::about_the_value(changed, was_playing);
        if !changed {
            return false;
        }
        self.text = text.to_vec();
        self.ask = whose::parse(&String::from_utf8_lossy(text));
        match &self.ask {
            Ask::BareNumber(number) => self.say(&console::bare_number_line(*number)),
            Ask::NoSuchNumber(text) => self.say(&console::no_such_number_line(text)),
            _ => {}
        }
        self.restart();
        self.told_play = None;
        self.told_fit = None;
        true
    }

    /// Whether the playing demo is one this works in; says so once when it
    /// isn't.
    fn demo_will_do(&mut self) -> bool {
        if engine::spectating_a_demo() {
            return true;
        }
        let play = crate::demo_locate::plays();
        if engine::playing_demo() && self.told_play != Some(play) {
            self.told_play = Some(play);
            self.say(console::POV_LINE);
        }
        false
    }

    fn whose(&mut self, time: f64) -> Whose {
        match &self.ask {
            Ask::Anyone => Whose::Anyone,
            Ask::Watched => Whose::Player(crate::spectator_target::watched()),
            Ask::Number(number) => Whose::Player(Some(*number)),
            Ask::Name(name) => {
                let (at, found) = self.named;
                if !self.ride.waits() || (0.0..NAME_SECONDS).contains(&(time - at)) {
                    return Whose::Player(found);
                }
                let players = players();
                if found.is_some_and(|number| whose::still_fits(&players, name, number)) {
                    self.named.0 = time;
                } else {
                    let fit = whose::fit(&players, name);
                    if self.told_fit.as_ref() != Some(&fit) {
                        self.say(&console::fit_line(name, &fit, called));
                    }
                    let one = match fit {
                        Fit::One(number) => Some(number),
                        Fit::Nobody | Fit::Several(_) => None,
                    };
                    self.told_fit = Some(fit);
                    self.named = (time, one);
                }
                Whose::Player(self.named.1)
            }
            Ask::Off | Ask::BareNumber(_) | Ask::NoSuchNumber(_) => Whose::Player(None),
        }
    }

    /// The view while `by` holds the grenade.
    fn in_hand(&mut self, by: i32, time: f64) -> Look {
        let since = match self.held {
            Some((who, since)) if who == by => since,
            _ => {
                self.held = Some((by, time));
                self.hand = Hand::NONE;
                time
            }
        };
        // Once they no longer have it, or with no place for them, the view
        // waits where it was.
        let holder = self.people.iter().find(|(p, _)| p.index == by);
        if let Some((person, eyes)) = holder.filter(|(p, _)| p.holds_grenade)
            && let Some(origin) = person.origin
        {
            let place = self.hand.place(by, origin, person.looking[1]).or_else(|| {
                let at_once = self.ride.only_seen_in_hand();
                (at_once || time - since > HAND_SECONDS).then_some(*eyes)
            });
            if let Some(at) = place {
                self.ride.held_at(at, person.looking);
            }
        }
        self.ride.last()
    }
}

/// Every player's number and the name on the scoreboard.
fn players() -> Vec<(i32, String)> {
    (1..=32)
        .filter_map(|number| Some((number, name_of(number)?)))
        .collect()
}

fn name_of(number: i32) -> Option<String> {
    let name = crate::player_names::shown_name(engine::engfuncs()?, number)?;
    Some(name.to_string_lossy().into_owned())
}

/// `m00cat (player 13)`, for the lines below.
fn called(number: i32) -> String {
    match name_of(number) {
        Some(name) => format!("{name} (player {number})"),
        None => format!("player {number}"),
    }
}

/// A line in the console, and in the log.
fn say(kind: Line, line: &str) {
    kind.print(line);
    report(line);
}

/// Logs what happened to the grenade, and says what [`console::news_line`] has.
/// Its times count from when the view took it: its first throw, unless it was
/// already out.
fn tell(news: &News) {
    match news {
        News::Taken { index, owner } => {
            report(&format!("on {}'s grenade, entity {index}", called(*owner)))
        }
        News::TakenInHand { by } => report(&format!(
            "on {}'s grenade, caught before the demo showed it",
            called(*by)
        )),
        News::PickedUp { by, age } => report(&format!("{age:.2} s: picked up by {}", called(*by))),
        News::NotPickedUp { age } => {
            report(&format!("{age:.2} s: still in the air, that was a gun"))
        }
        News::ThrownAgain { index, by, age } => report(&format!(
            "{age:.2} s: thrown again by {}, entity {index}",
            called(*by)
        )),
        News::WentOff { age, heard: true } => report(&format!("{age:.2} s: went off")),
        News::WentOff { age, heard: false } => report(&format!(
            "{age:.2} s: gone as its fuse ran out, no blast in the demo"
        )),
        News::EndedUnseen { age } => report(&format!("{age:.2} s: never thrown again")),
        News::Lost { age } => report(&format!("{age:.2} s: gone, no blast and no pickup")),
    }
    if let Some(line) = console::news_line(news) {
        say(Line::Notice, line);
    }
}

/// One line for `ds_debug_status`, while the setting is on.
pub fn status_line() -> Option<String> {
    with_state(|state| {
        if !state.ask.may_ride(false) {
            return None;
        }
        let now = match (state.ride.rides(), state.ride.holder()) {
            _ if crate::review_lock::locked() => "waits for the review".to_string(),
            _ if !on() => "no HLTV demo is playing".to_string(),
            (Some(index), _) => format!("on grenade {index}"),
            (None, Some(by)) => format!("on the grenade {} holds", called(by)),
            (None, None) if away() => "where the last one ended".to_string(),
            (None, None) => "waiting for a grenade".to_string(),
        };
        Some(format!(
            "grenade camera: {NAME} = {} -- {now}",
            String::from_utf8_lossy(&state.text)
        ))
    })
    .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_player_in_the_viewers_slot_has_no_place_of_their_own() {
        let at = [-46.0, 1085.0, -369.0];
        assert_eq!(own_place(13, at, Some(14)), Some(at));
        assert_eq!(own_place(13, at, None), Some(at));
        // The engine has them where the view was, which would follow itself.
        assert_eq!(own_place(13, at, Some(13)), None);
        assert_eq!(own_place(13, [0.0; 3], None), None, "the recorder's");
    }

    #[test]
    fn only_a_players_number_is_the_viewers() {
        assert_eq!(player_numbered(1), Some(1));
        assert_eq!(player_numbered(32), Some(32));
        // Not filled in, and shells have it too: nothing of that number goes.
        assert_eq!(player_numbered(0), None);
        assert!(!left_out((0, false), true, 210, -1, player_numbered(0)));
        assert_eq!(player_numbered(33), None);
    }

    fn thrown() -> Grenade {
        Grenade {
            index: 210,
            owner: 3,
            drawn: [0.0; 3],
            newest: [30.0, 0.0, 0.0],
        }
    }

    fn holder(origin: V) -> Person {
        Person {
            index: 3,
            origin: Some(origin),
            looking: [0.0; 2],
            holds_grenade: true,
        }
    }

    fn step(state: &mut State, time: f64, grenades: &[Grenade], people: &[Person]) {
        state.ride.step(&Frame {
            time,
            whose: Whose::Anyone,
            grenades,
            people,
            recorder: None,
            viewer: None,
            sounds_heard: true,
        });
    }

    #[test]
    fn nothing_is_followed_in_a_frame_that_jumped() {
        let at = |client, seconds| PlaybackClock {
            client,
            world: Some((seconds, 1.0)),
            play: 1,
        };
        let mut state = State::new();
        state.clock = at(5.0, 50.0);
        step(&mut state, 50.0, &[thrown()], &[]);
        assert!(state.follows_at(at(5.01, 50.01), false), "it ran on");
        assert!(!state.ride.waits());
        // A seek, a jump a frame.
        assert!(!state.follows_at(at(5.02, 60.0), false));
        assert!(state.ride.waits(), "the grenade is let go");
        assert!(!state.follows_at(at(5.03, 70.0), false));
        assert!(state.follows_at(at(5.04, 70.01), false), "there");
    }

    /// A seek's last steps are half a second each, which is no jump.
    #[test]
    fn nothing_is_followed_until_a_seek_has_landed() {
        let at = |frame: i32| PlaybackClock {
            client: 5.0 + f64::from(frame) / 256.0,
            world: Some((50.0 + f64::from(frame) * (0.5 + 1.0 / 256.0), 1.0)),
            play: 1,
        };
        assert_eq!(jumped(&at(0), &at(1)), None);
        let mut state = State::new();
        state.clock = at(0);
        step(&mut state, 50.0, &[thrown()], &[]);
        for frame in 1..4 {
            assert!(!state.follows_at(at(frame), true));
            assert!(state.ride.waits(), "the grenade is let go");
        }
        assert!(state.follows_at(at(4), false), "there");
    }

    /// Where the view is `seconds` after the pickup, with the grenade never
    /// drawn in the hand.
    fn undrawn_in_hand(state: &mut State, seconds: f64) -> V {
        let (origin, eyes) = ([64.0, 0.0, 0.0], [64.0, 0.0, 22.0]);
        state.people = vec![(holder(origin), eyes)];
        state.in_hand(3, 100.0);
        state.in_hand(3, 100.0 + seconds).0
    }

    #[test]
    fn one_never_seen_in_the_air_is_at_its_holders_eyes_at_once() {
        let eyes = [64.0, 0.0, 22.0];
        let mut state = State::new();
        state.ride.note_throw(3);
        state.ride.note_pickup(3);
        step(&mut state, 100.0, &[], &[holder([64.0, 0.0, 0.0])]);
        assert!(state.ride.only_seen_in_hand());
        assert_eq!(undrawn_in_hand(&mut state, 0.01), eyes);
        // One that was seen waits where it was caught first.
        let mut state = State::new();
        step(&mut state, 99.98, &[thrown()], &[]);
        state.ride.note_pickup(3);
        step(&mut state, 99.99, &[], &[holder([64.0, 0.0, 0.0])]);
        assert_eq!(state.ride.holder(), Some(3));
        assert_eq!(undrawn_in_hand(&mut state, 0.01), [30.0, 0.0, 0.0]);
        assert_eq!(undrawn_in_hand(&mut state, 2.0 * HAND_SECONDS), eyes);
    }

    #[test]
    fn a_stale_death_does_not_empty_the_hand() {
        assert!(has_it(true, Some(false), Some(100)));
        assert!(has_it(true, None, None));
        // The table has them as dead from before the recording.
        assert!(has_it(true, Some(true), Some(100)));
        assert!(!has_it(true, Some(true), Some(0)));
        assert!(!has_it(true, Some(true), Some(1)), "a body");
        assert!(!has_it(false, Some(false), Some(100)));
    }
}
