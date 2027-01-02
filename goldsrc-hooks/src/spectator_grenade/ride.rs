//! Which grenade the view is on, from its first throw to its blast: the
//! rules, on plain numbers. What the engine has each frame is gathered by
//! `spectator_grenade`.
//!
//! A live grenade is not one entity. A player who primes one rolls it out,
//! which lights its fuse, catches it with USE and throws it again, and
//! anyone in reach can pick a live one up. Each time it is picked up its
//! entity leaves the demo, and the next throw is a new one, under another
//! number as often as not. What ties them together is who picked it up (the
//! server plays `items/weaponpickup.wav` on them in the update the grenade
//! leaves in), that the next grenade is theirs, and the fuse: from the first
//! throw to the blast is about five seconds however often it changed hands
//! (`analysis/examples/live_grenade_probe.rs`).
//!
//! Nor does a demo show all of it. It can leave a grenade out for a while,
//! often for the last half second before its blast, and an HLTV demo drops
//! many blasts altogether. So a grenade that is gone is waited for until its
//! fuse is out, and one that goes as its fuse runs out went off.

/// A point or a direction, as the engine has them.
pub type V = [f32; 3];

/// Something missing no longer than this may only have been left out of an
/// update.
pub const GAP_SECONDS: f64 = 0.25;
/// The engine gives a freed entity's number out again only after this long.
/// What comes back under a number later can be another grenade, of the same
/// player too.
const NUMBER_RESTS_SECONDS: f64 = 0.5;
/// A pickup sound this close to the grenade leaving is its pickup.
const SAME_MOMENT_SECONDS: f64 = 0.06;
/// How far a player can be from a grenade they pick up.
const PICKUP_REACH: f32 = 128.0;
/// How far from the grenade its blast is heard, when its number says nothing.
const BLAST_REACH: f32 = 64.0;
/// How far a grenade gets between the demo leaving it out and its blast.
const UNSEEN_REACH: f32 = 400.0;
/// How long a blast that was heard waits for its grenade to leave.
const BLAST_SECONDS: f64 = 0.25;
/// A grenade seen in the hand of someone who was without one for this long is
/// another one: a live one can't be put away. Over 494 demos a holder is seen
/// with something else for 1.35 s at most before 99% of the next throws.
const EMPTY_HAND_SECONDS: f64 = 1.5;
/// A grenade that goes this long after its first throw went off, whether the
/// demo has the blast or not. The fuse is 5.08 to 5.20 s in 98% of 27,996.
const SHORTEST_FUSE_SECONDS: f64 = 4.9;
/// A grenade caught this soon after its first throw can be back in the hand
/// before any update of the demo has shown it.
const CAUGHT_UNSEEN_SECONDS: f64 = 0.25;
/// Longer than any fuse: one not accounted for by now went off without the
/// demo showing it, and a throw this late is another grenade's.
pub const LONGEST_FUSE_SECONDS: f64 = 5.4;
/// The view looks along the grenade's way over this much time behind it, to
/// where the newest update has it.
const TRAIL_SECONDS: f64 = 0.03;
/// Two places closer than this say nothing about the way it flies.
const SHORTEST_WAY: f32 = 2.0;
/// The view is back on a grenade the demo left out this long after it is drawn
/// again, when it is no further off than this. Further, or after a longer gap,
/// it goes there at once: there is no telling what way it took.
const CATCH_UP_SECONDS: f64 = 0.1;
const CATCH_UP_REACH: f32 = 64.0;
/// How quickly the view turns onto a new way, at a bounce.
const TURN_SECONDS: f64 = 0.035;

/// Whose next grenade to take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whose {
    /// This player's; `None` while there is nobody by that name, or nobody
    /// watched.
    Player(Option<i32>),
    Anyone,
}

/// A thrown grenade in this frame.
#[derive(Clone, Copy, Debug)]
pub struct Grenade {
    pub index: i32,
    /// Who threw it.
    pub owner: i32,
    /// Where the game draws it.
    pub drawn: V,
    /// Where the newest update has it, a little ahead of where it is drawn.
    pub newest: V,
}

/// A player in this frame.
#[derive(Clone, Copy, Debug)]
pub struct Person {
    pub index: i32,
    /// `None` for one with no place, as a POV demo's file has its recorder.
    pub origin: Option<V>,
    /// The view's pitch and yaw, in degrees.
    pub looking: [f32; 2],
    /// Alive, with a grenade in hand.
    pub holds_grenade: bool,
}

/// What a frame has.
pub struct Frame<'a> {
    /// The demo's clock, which stands still in a pause.
    pub time: f64,
    pub whose: Whose,
    pub grenades: &'a [Grenade],
    pub people: &'a [Person],
    /// The player who recorded a POV demo. Its file has no place for them,
    /// and some leave them out, so they can be missing from `people`.
    pub recorder: Option<i32>,
    /// The player in the viewer's own slot, who has no place either.
    pub viewer: Option<i32>,
    /// Whether the server's sounds are heard at all. Without them a pickup
    /// is told from who stands there with a grenade in hand.
    pub sounds_heard: bool,
}

/// Where the view belongs this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum View {
    /// At this place, looking this way (pitch and yaw).
    At(V, [f32; 2]),
    /// At the grenade in this player's hand.
    InHand(i32),
}

/// What happened to the grenade, for the log and the console.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum News {
    Taken {
        index: i32,
        owner: i32,
    },
    /// Thrown and caught again before the demo showed it.
    TakenInHand {
        by: i32,
    },
    PickedUp {
        by: i32,
        age: f64,
    },
    /// It is still in the air: what was picked up beside it was a gun.
    NotPickedUp {
        age: f64,
    },
    ThrownAgain {
        index: i32,
        by: i32,
        age: f64,
    },
    WentOff {
        age: f64,
        /// Whether the demo has the blast, or it is told from the fuse.
        heard: bool,
    },
    /// Its holder's next throw never came, and its fuse is out.
    EndedUnseen {
        age: f64,
    },
    /// The demo stopped showing it, and its fuse is out with no blast and no
    /// pickup.
    Lost {
        age: f64,
    },
}

/// The followed grenade's number once another one has it.
const NO_NUMBER: i32 = -1;

#[derive(Clone, Debug, PartialEq)]
enum Phase {
    Waiting,
    Flying {
        index: i32,
        /// Since when it has been missing.
        missing: Option<f64>,
    },
    Held {
        by: i32,
        /// Other grenades of theirs already out when they picked it up, and
        /// when each was last seen.
        others: Vec<(i32, f64)>,
        /// Since when they have been seen without a grenade.
        empty: Option<f64>,
        /// The grenade as it was in the air.
        before: Left,
    },
    /// Over: the view stays where the grenade was.
    Ended,
}

/// A grenade that left the frame: its number, who threw it, and when.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Left {
    index: i32,
    owner: i32,
    at: f64,
}

/// One grenade's ride.
pub struct Ride {
    phase: Phase,
    owner: i32,
    /// When the view took it: at its throw, or when it came into the demo.
    lit: f64,
    /// The view's last place, and where the newest update had the grenade.
    at: V,
    newest: V,
    /// How fast the view flies on to `newest` while the grenade is missing,
    /// in units a second.
    glide: f32,
    /// How far the view was from a grenade that came back, and when.
    behind: Option<(f64, V)>,
    /// The way it looks, a unit vector.
    way: V,
    trail: Vec<(f64, V)>,
    last_time: f64,
    /// A blast heard where the grenade is: when, or `None` until the next
    /// [`Ride::step`] gives it its time.
    blast: Option<Option<f64>>,
    /// Who picked something up, and when, as `blast`.
    pickups: Vec<(Option<f64>, i32)>,
    /// Who threw a grenade for the first time, and when, as `blast`.
    throws: Vec<(Option<f64>, i32)>,
    /// Every grenade that was out in the last frame.
    out: Vec<i32>,
    news: Vec<News>,
}

impl Ride {
    pub const fn new() -> Self {
        Self {
            phase: Phase::Waiting,
            owner: 0,
            lit: 0.0,
            at: [0.0; 3],
            newest: [0.0; 3],
            glide: 0.0,
            behind: None,
            way: [1.0, 0.0, 0.0],
            trail: Vec::new(),
            last_time: 0.0,
            blast: None,
            pickups: Vec::new(),
            throws: Vec::new(),
            out: Vec::new(),
            news: Vec::new(),
        }
    }

    /// Forgets the grenade: the next one thrown is taken.
    pub fn restart(&mut self) {
        *self = Self::new();
    }

    /// A player picked something up.
    pub fn note_pickup(&mut self, player: i32) {
        self.pickups.push((None, player));
    }

    /// A player threw a grenade with the throw sound, which a live one thrown
    /// again doesn't make.
    pub fn note_throw(&mut self, player: i32) {
        self.throws.push((None, player));
    }

    /// Something exploded at `at`: the grenade, when it is `entity`, or when
    /// that is where the grenade is and no other one is `entity`. The game's
    /// client says 0 for every explosion, whatever the demo has, so another
    /// grenade's blast within [`BLAST_REACH`] counts as this one's.
    pub fn note_blast(&mut self, entity: i32, at: V) {
        let far = match self.phase {
            Phase::Flying { .. } => apart(at, self.newest).min(apart(at, self.at)),
            Phase::Held { .. } => apart(at, self.at),
            Phase::Waiting | Phase::Ended => return,
        };
        // One the demo has stopped showing has gone on since.
        let unseen = matches!(
            self.phase,
            Phase::Flying {
                missing: Some(_),
                ..
            }
        );
        let due = entity == 0 && unseen && self.fuse_out(self.last_time);
        let reach = if self.rides() == Some(entity) || due {
            UNSEEN_REACH
        } else if self.out.contains(&entity) {
            return;
        } else {
            BLAST_REACH
        };
        if far <= reach {
            self.blast = Some(None);
        }
    }

    /// What was heard since the last frame was heard now, and what was heard
    /// long ago no longer matters.
    fn time_what_was_heard(&mut self, now: f64) {
        if let Some(at) = &mut self.blast {
            at.get_or_insert(now);
        }
        for heard in [&mut self.pickups, &mut self.throws] {
            for (at, _) in heard.iter_mut() {
                at.get_or_insert(now);
            }
            heard.retain(|(at, _)| at.is_some_and(|at| now - at <= 2.0 * GAP_SECONDS));
        }
    }

    /// Everything that happened since the last call.
    pub fn take_news(&mut self) -> Vec<News> {
        std::mem::take(&mut self.news)
    }

    /// Whether the next grenade is still to come.
    pub fn waits(&self) -> bool {
        self.phase == Phase::Waiting
    }

    /// The grenade the view is inside, which would only be in the way.
    pub fn rides(&self) -> Option<i32> {
        match self.phase {
            Phase::Flying { index, .. } => Some(index),
            _ => None,
        }
    }

    /// Who has it in hand.
    pub fn holder(&self) -> Option<i32> {
        match self.phase {
            Phase::Held { by, .. } => Some(by),
            _ => None,
        }
    }

    /// Where the shell put the view for [`View::InHand`], so the view stays
    /// there when the demo has no better place.
    pub fn held_at(&mut self, at: V, looking: [f32; 2]) {
        self.at = at;
        self.way = direction(looking);
    }

    /// The view's last place, and the way it looked.
    pub fn last(&self) -> (V, [f32; 2]) {
        (self.at, angles(self.way))
    }

    /// One frame on. `None` while the view is the game's own.
    pub fn step(&mut self, frame: &Frame) -> Option<View> {
        let elapsed = (frame.time - self.last_time).max(0.0);
        self.last_time = frame.time;
        self.time_what_was_heard(frame.time);
        match self.phase.clone() {
            Phase::Waiting => self.wait(frame)?,
            Phase::Flying { index, missing } => self.fly(frame, index, missing, elapsed),
            Phase::Held {
                by,
                others,
                empty,
                before,
            } => self.hold(frame, by, others, empty, before),
            // It was drawn a little short of where it went off.
            Phase::Ended => self.glide_on(elapsed),
        }
        self.out.clear();
        self.out.extend(frame.grenades.iter().map(|g| g.index));
        Some(match self.phase {
            Phase::Held { by, .. } => View::InHand(by),
            _ => {
                let (at, looking) = self.last();
                View::At(at, looking)
            }
        })
    }

    fn wait(&mut self, frame: &Frame) -> Option<()> {
        let asked_for = |thrower: i32| match frame.whose {
            Whose::Anyone => true,
            Whose::Player(player) => player == Some(thrower),
        };
        let Some(grenade) = frame.grenades.iter().find(|g| asked_for(g.owner)) else {
            return self.caught_unseen(frame, asked_for);
        };
        self.lit = frame.time;
        self.owner = grenade.owner;
        self.news.push(News::Taken {
            index: grenade.index,
            owner: grenade.owner,
        });
        self.take_off(frame, grenade);
        Some(())
    }

    /// Takes a grenade nobody saw in the air: thrown for the first time, and
    /// back in the same hand before the demo showed it.
    fn caught_unseen(&mut self, frame: &Frame, asked_for: impl Fn(i32) -> bool) -> Option<()> {
        let (thrown, by) = self.throws.iter().find_map(|(at, player)| {
            let (at, person) = ((*at)?, person(frame, *player)?);
            let caught = self.pickups.iter().any(|(caught, who)| {
                who == player
                    && caught.is_some_and(|c| (0.0..=CAUGHT_UNSEEN_SECONDS).contains(&(c - at)))
            });
            (caught && person.holds_grenade && asked_for(*player)).then_some((at, person))
        })?;
        self.at = by.origin?;
        self.way = direction(by.looking);
        self.lit = thrown;
        self.owner = by.index;
        self.throws.clear();
        self.blast = None;
        self.news.push(News::TakenInHand { by: by.index });
        self.phase = Phase::Held {
            by: by.index,
            others: Vec::new(),
            empty: None,
            before: Left {
                index: NO_NUMBER,
                owner: by.index,
                at: frame.time,
            },
        };
        Some(())
    }

    /// Whether the grenade is in a hand and was never seen out of it, so the
    /// view has no place of its own yet.
    pub fn only_seen_in_hand(&self) -> bool {
        matches!(&self.phase, Phase::Held { before, .. } if before.index == NO_NUMBER)
            && self.trail.is_empty()
    }

    /// Onto a grenade that has just been thrown, looking where its thrower
    /// looks until it has flown far enough to show its own way.
    fn take_off(&mut self, frame: &Frame, grenade: &Grenade) {
        if let Some(person) = person(frame, grenade.owner) {
            self.way = direction(person.looking);
        }
        self.trail.clear();
        self.blast = None;
        self.behind = None;
        self.phase = Phase::Flying {
            index: grenade.index,
            missing: None,
        };
        self.follow(frame.time, grenade, None);
    }

    fn follow(&mut self, time: f64, grenade: &Grenade, elapsed: Option<f64>) {
        let late = self.behind.map_or([0.0; 3], |(since, off)| {
            let left = 1.0 - ((time - since) / CATCH_UP_SECONDS).clamp(0.0, 1.0);
            off.map(|v| v * left as f32)
        });
        self.at = std::array::from_fn(|i| grenade.drawn[i] + late[i]);
        self.newest = grenade.newest;
        // A paused demo draws the same moment again and again.
        self.trail.retain(|(at, _)| *at < time);
        self.trail.push((time, grenade.drawn));
        // The newest place at least TRAIL_SECONDS old, and what came after.
        let old = self
            .trail
            .iter()
            .rposition(|(at, _)| time - at >= TRAIL_SECONDS)
            .unwrap_or(0);
        self.trail.drain(..old);
        let way = minus(grenade.newest, self.trail[0].1);
        let long = length(way);
        if long < SHORTEST_WAY {
            return;
        }
        let way = way.map(|v| v / long);
        let share = elapsed.map_or(1.0, |s| 1.0 - (-s / TURN_SECONDS).exp()) as f32;
        let turned: V = std::array::from_fn(|i| self.way[i] + (way[i] - self.way[i]) * share);
        let size = length(turned);
        self.way = if size > 0.01 {
            turned.map(|v| v / size)
        } else {
            way
        };
    }

    fn fly(&mut self, frame: &Frame, index: i32, missing: Option<f64>, elapsed: f64) {
        if let Some(grenade) = frame
            .grenades
            .iter()
            .find(|g| g.index == index && g.owner == self.owner)
            .filter(|g| is_same(frame, g, missing))
        {
            if let Some(since) = missing {
                self.glide_on(elapsed);
                let off = minus(self.at, grenade.drawn);
                let near = length(off) <= CATCH_UP_REACH && frame.time - since < GAP_SECONDS;
                self.behind = near.then_some((frame.time, off));
            }
            self.phase = Phase::Flying {
                index,
                missing: None,
            };
            self.follow(frame.time, grenade, Some(elapsed));
            return;
        }
        let since = missing.unwrap_or(frame.time);
        let taken = frame.grenades.iter().any(|g| g.index == index);
        self.phase = Phase::Flying {
            index: if taken { NO_NUMBER } else { index },
            missing: Some(since),
        };
        if missing.is_none() {
            self.glide = self.speed();
        }
        // It is drawn a little behind the newest update: fly the rest of the
        // way, since a leap there shows when it is only missing for a frame.
        self.glide_on(elapsed);
        let age = frame.time - self.lit;
        // A pickup first: another grenade can go off beside a caught one. But
        // a gun picked up beside the blast makes the same sound.
        let gave_up = frame.time - since >= GAP_SECONDS;
        let blew = self
            .blast
            .flatten()
            .is_some_and(|at| at >= since - BLAST_SECONDS);
        let by = self
            .picked_up_by(frame, since)
            .filter(|by| !blew || person(frame, *by).is_some_and(|p| p.holds_grenade))
            .or_else(|| (gave_up && !frame.sounds_heard).then(|| self.taken_by(frame))?);
        if let Some(by) = by {
            self.news.push(News::PickedUp { by, age });
            let thrower = std::mem::replace(&mut self.owner, by);
            // Any blast heard until now was another grenade's.
            self.blast = None;
            self.at = self.newest;
            self.glide = 0.0;
            let before = Left {
                index,
                owner: thrower,
                at: since,
            };
            self.phase = Phase::Held {
                by,
                others: theirs(frame, by)
                    .into_iter()
                    .map(|other| (other, frame.time))
                    .collect(),
                empty: None,
                before,
            };
        } else if blew {
            self.end(News::WentOff { age, heard: true });
        } else if self.fuse_out(since) {
            // Its blast can still come, even past the longest fuse.
            if gave_up {
                self.end(News::WentOff { age, heard: false });
            }
        } else if age > LONGEST_FUSE_SECONDS {
            self.end(News::Lost { age });
        }
    }

    /// The view's way on to where the newest update had the grenade.
    fn glide_on(&mut self, elapsed: f64) {
        self.at = towards(self.at, self.newest, self.glide * elapsed as f32);
    }

    /// How fast it was last drawn flying, and at least fast enough to be where
    /// the newest update had it within [`GAP_SECONDS`].
    fn speed(&self) -> f32 {
        let drawn = match self.trail[..] {
            [(from, a), .., (to, b)] if to > from => apart(a, b) / (to - from) as f32,
            _ => 0.0,
        };
        drawn.max(apart(self.at, self.newest) / GAP_SECONDS as f32)
    }

    /// Whether the fuse was out at `time`. Never true for one that was already
    /// out a while when the view took it: nothing tells how old it is.
    fn fuse_out(&self, time: f64) -> bool {
        time - self.lit >= SHORTEST_FUSE_SECONDS
    }

    /// The player whose pickup sound came as the grenade left, the nearest
    /// when two did. A POV demo can have no place for its recorder or for who
    /// has the viewer's slot: they count too, last.
    fn picked_up_by(&self, frame: &Frame, left: f64) -> Option<i32> {
        self.pickups
            .iter()
            .filter(|(at, _)| at.is_some_and(|at| (at - left).abs() <= SAME_MOMENT_SECONDS))
            .filter_map(|(_, player)| {
                let far = match person(frame, *player).and_then(|p| p.origin) {
                    Some(origin) => apart(origin, self.newest),
                    None if [frame.recorder, frame.viewer].contains(&Some(*player)) => PICKUP_REACH,
                    None => return None,
                };
                Some((far, *player))
            })
            .filter(|(far, _)| *far <= PICKUP_REACH)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, player)| player)
    }

    /// Without sounds: the nearest player in reach with a grenade in hand.
    fn taken_by(&self, frame: &Frame) -> Option<i32> {
        frame
            .people
            .iter()
            .filter(|p| p.holds_grenade)
            .filter_map(|p| Some((apart(p.origin?, self.newest), p.index)))
            .filter(|(far, _)| *far <= PICKUP_REACH)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, player)| player)
    }

    fn hold(
        &mut self,
        frame: &Frame,
        by: i32,
        mut others: Vec<(i32, f64)>,
        empty: Option<f64>,
        before: Left,
    ) {
        let age = frame.time - self.lit;
        // Another player's pickup beside one the demo left out for a moment.
        // Its number can't be another grenade's this soon.
        if before.owner != by
            && frame.time - before.at < NUMBER_RESTS_SECONDS - SAME_MOMENT_SECONDS
            && let Some(grenade) = frame
                .grenades
                .iter()
                .find(|g| g.index == before.index && g.owner == before.owner)
        {
            self.news.push(News::NotPickedUp { age });
            self.owner = before.owner;
            self.phase = Phase::Flying {
                index: before.index,
                missing: None,
            };
            return self.follow(frame.time, grenade, None);
        }
        for other in theirs(frame, by) {
            if let Some((_, seen)) = others.iter_mut().find(|(index, _)| *index == other)
                && frame.time - *seen <= NUMBER_RESTS_SECONDS
            {
                *seen = frame.time;
            }
        }
        // A number that left long enough ago can come back as the next throw.
        others.retain(|(_, seen)| frame.time - seen <= NUMBER_RESTS_SECONDS);
        // One thrown with the throw sound has only just been lit.
        let just_thrown = self.throws.iter().any(|(at, player)| {
            *player == by && at.is_some_and(|at| frame.time - at <= SAME_MOMENT_SECONDS)
        });
        if just_thrown {
            for new in theirs(frame, by) {
                if !others.iter().any(|(index, _)| *index == new) {
                    others.push((new, frame.time));
                }
            }
        }
        let thrown = frame
            .grenades
            .iter()
            .find(|g| g.owner == by && !others.iter().any(|(index, _)| *index == g.index));
        if let Some(grenade) = thrown.filter(|_| age <= LONGEST_FUSE_SECONDS) {
            self.news.push(News::ThrownAgain {
                index: grenade.index,
                by,
                age,
            });
            return self.take_off(frame, grenade);
        }
        if self.blast.is_some() {
            return self.end(News::WentOff { age, heard: true });
        }
        // Without it, they threw it where the demo doesn't show it yet, or
        // died with it. One who leaves the demo's sight could still have it,
        // unless they were last seen without.
        let without = |since: Option<f64>| since.map_or(0.0, |since| frame.time - since);
        let (empty, another) = match person(frame, by) {
            Some(p) if p.holds_grenade => (None, without(empty) >= EMPTY_HAND_SECONDS),
            Some(_) => (empty.or(Some(frame.time)), false),
            None => (empty, false),
        };
        let blew = empty.is_some_and(|since| self.fuse_out(since));
        if blew && without(empty) >= GAP_SECONDS {
            return self.end(News::WentOff { age, heard: false });
        }
        if another || (age > LONGEST_FUSE_SECONDS && !blew) {
            return self.end(News::EndedUnseen { age });
        }
        self.phase = Phase::Held {
            by,
            others,
            empty,
            before,
        };
    }

    fn end(&mut self, news: News) {
        self.news.push(news);
        self.phase = Phase::Ended;
    }
}

/// Whether a grenade under the followed one's number, by the same player, is
/// that one come back after the demo left it out (`missing` since). Once the
/// number can be another's, one beside its thrower has just been thrown.
fn is_same(frame: &Frame, grenade: &Grenade, missing: Option<f64>) -> bool {
    let long = missing.is_some_and(|since| frame.time - since >= NUMBER_RESTS_SECONDS);
    !long
        || person(frame, grenade.owner)
            .and_then(|p| p.origin)
            .is_some_and(|thrower| apart(thrower, grenade.newest) > PICKUP_REACH)
}

fn theirs(frame: &Frame, player: i32) -> Vec<i32> {
    frame
        .grenades
        .iter()
        .filter(|g| g.owner == player)
        .map(|g| g.index)
        .collect()
}

fn person<'a>(frame: &'a Frame, index: i32) -> Option<&'a Person> {
    frame.people.iter().find(|p| p.index == index)
}

fn minus(a: V, b: V) -> V {
    std::array::from_fn(|i| a[i] - b[i])
}

fn length(v: V) -> f32 {
    v.iter().map(|x| x * x).sum::<f32>().sqrt()
}

pub fn apart(a: V, b: V) -> f32 {
    length(minus(a, b))
}

/// `far` units from `a` on the way to `b`, and no further than `b`.
fn towards(a: V, b: V, far: f32) -> V {
    let long = apart(a, b);
    if long <= far {
        return b;
    }
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * far / long)
}

/// The pitch (down positive) and yaw that look along `way`.
fn angles(way: V) -> [f32; 2] {
    let flat = way[0].hypot(way[1]);
    [
        -way[2].atan2(flat).to_degrees(),
        way[1].atan2(way[0]).to_degrees(),
    ]
}

/// The way a pitch and yaw look.
fn direction([pitch, yaw]: [f32; 2]) -> V {
    let (sp, cp) = pitch.to_radians().sin_cos();
    let (sy, cy) = yaw.to_radians().sin_cos();
    [cp * cy, cp * sy, -sp]
}
