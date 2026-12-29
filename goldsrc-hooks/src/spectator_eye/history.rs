//! Where the engine draws a player between the entries of its position
//! history (`cl_entity_t::ph`, on `curstate.animtime`'s clock).
//!
//! The engine draws at the frame's clock less `ex_interp`, but the time
//! worked out that way has been up to a snapshot off in game
//! ([`super::prone_pitch`]), so it only says where to look: of the pairs of
//! entries, the one whose line passes nearest where the player is drawn (the
//! origin, and for a crawl the pitch) is taken, a pair further from that time
//! counting as further away ([`CLOCK_UNITS_PER_SECOND`]).

use crate::engine::ClEntityS;

/// Past its newest history entry the engine does not hold it: it carries on
/// along the newest two, to this many times their step, then stops.
///
/// This is from one in-game measurement, not from the engine's code: one test
/// run on #2313 (PC step 5, PRE and POST, five crawl starts in
/// `wsod25_ply2_m1_h1_hltv`, `wsod25_grp2_h1_hltv` and `wsod25_grp4_h2_hltv`,
/// `ex_interp` 0.02 and 0.01, 11,351 frames drawn past the newest entry). The
/// drawn pitch was on the line up to 1.2 times the last step and stayed at
/// exactly 1.2 after that, for up to 7 frames in a row; at
/// `wsod25_grp2_h1_hltv` player 3 at 8:19:35 the last two pitches sent were 0
/// and -1.19 view degrees and the engine drew -1.42. `cvarlist ex_` listed
/// only `ex_interp` on both installs, so it is not a client setting under
/// the name `ex_extrapmax` there. The tests draw the engine with their own
/// copy of the measured value, so a change here alone fails them: change both
/// only with a new measurement.
pub(super) const PAST_NEWEST: f64 = 1.2;

/// How many units off a pair's line a second off the draw time counts as.
/// Low against how fast a hull step (over 300 units a second) or a slope
/// moves the origin, so where the player is drawn decides wherever it can.
const CLOCK_UNITS_PER_SECOND: f64 = 2.0;
/// Two entries closer together than this say nothing about how far between
/// them a drawn one is.
const STILL_UNITS: f64 = 0.01;

/// One entry of the engine's position history.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Entry {
    /// `curstate.animtime`.
    pub time: f32,
    pub origin: [f32; 3],
}

/// An entry with its angles' pitch, -180..180 as sent (`cl_entity_t::ph` has
/// it 0..360).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pushed {
    pub entry: Entry,
    pub pitch: f32,
}

/// The engine's position history of the watched player, in the order its
/// entries were pushed. At 100 updates a second its times can step back: they
/// are on a 0.01 s grid, a few hundredths before the messages.
#[derive(Clone, Copy, Debug)]
pub(crate) struct History {
    pushed: [Pushed; ClEntityS::POSITIONS],
    /// How many are in use, from the first.
    count: usize,
}

impl History {
    /// From the engine's entries, newest first; those past
    /// [`ClEntityS::POSITIONS`] are left out.
    pub(crate) fn new(newest_first: impl Iterator<Item = Pushed>) -> Self {
        let mut history = Self {
            pushed: [Pushed {
                entry: Entry {
                    time: 0.0,
                    origin: [0.0; 3],
                },
                pitch: 0.0,
            }; ClEntityS::POSITIONS],
            count: 0,
        };
        for (slot, pushed) in history.pushed.iter_mut().zip(newest_first) {
            *slot = pushed;
            history.count += 1;
        }
        history.pushed[..history.count].reverse();
        history
    }

    pub(super) fn entries(&self) -> &[Pushed] {
        &self.pushed[..self.count]
    }

    /// The entries pushed after `noted`'s and before `previous`'s. A snapshot
    /// whose animtime did not change has no entry of its own: the one with its
    /// time stands for it. A time alone doesn't name an entry, since the
    /// history's clock steps back.
    pub(super) fn hidden(&self, noted: Entry, previous: Entry) -> &[Pushed] {
        let find = |pushed: &[Pushed], wanted: Entry| {
            let same = pushed.iter().rposition(|p| p.entry == wanted);
            same.or_else(|| pushed.iter().rposition(|p| p.entry.time == wanted.time))
        };
        let pushed = self.entries();
        let Some(end) = find(pushed, previous) else {
            return &[];
        };
        match find(&pushed[..end], noted) {
            Some(start) => &pushed[start + 1..end],
            None => &[],
        }
    }
}

/// The two entries the engine draws between, and how far.
#[derive(Clone, Copy, Debug)]
pub(super) struct Between {
    /// The older one's index; the newer is the next.
    pub older: usize,
    /// How far from the older to the newer: 0..=1, or up to [`PAST_NEWEST`]
    /// past the newest entry.
    pub along: f64,
    /// How far what is drawn is from the point `along` says.
    pub misses: f64,
}

/// The pair of `count` entries (in the order pushed) that what the engine has
/// `drawn` lies between, with the draw time worked out as `at`: each entry is
/// its time and where it is, an origin or an origin and a pitch, which the
/// engine moves by the same part of the way. A pair whose time does not rise
/// is never drawn between. `None` without a pair.
pub(super) fn between<const N: usize>(
    count: usize,
    entry: impl Fn(usize) -> (f64, [f32; N]),
    at: f64,
    drawn: [f32; N],
) -> Option<Between> {
    let last_pair = count.checked_sub(2)?;
    (0..=last_pair)
        .filter(|&older| entry(older).0 < entry(older + 1).0)
        .map(|older| {
            let most = if older == last_pair { PAST_NEWEST } else { 1.0 };
            fit(older, entry(older), entry(older + 1), most, at, drawn)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, between)| between)
}

/// How badly the engine drawing between two entries fits (units), and how far
/// between them it would be, up to `most` times the way.
fn fit<const N: usize>(
    index: usize,
    older: (f64, [f32; N]),
    newer: (f64, [f32; N]),
    most: f64,
    at: f64,
    drawn: [f32; N],
) -> (f64, Between) {
    let span = newer.0 - older.0;
    let from_older =
        |point: [f32; N]| -> [f64; N] { std::array::from_fn(|k| f64::from(point[k] - older.1[k])) };
    let (step, gone) = (from_older(newer.1), from_older(drawn));
    let dot = |a: [f64; N], b: [f64; N]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
    let length = dot(step, step).sqrt();
    let along = if length > STILL_UNITS {
        dot(gone, step) / (length * length)
    } else {
        (at - older.0) / span
    }
    .clamp(0.0, most);
    let off: [f64; N] = std::array::from_fn(|k| gone[k] - step[k] * along);
    let misses = dot(off, off).sqrt();
    let off_the_clock = (older.0 + along * span - at).abs();
    (
        misses + off_the_clock * CLOCK_UNITS_PER_SECOND,
        Between {
            older: index,
            along,
            misses,
        },
    )
}

#[cfg(test)]
#[path = "history_tests.rs"]
mod tests;
