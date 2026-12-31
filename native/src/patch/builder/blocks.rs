//! Which highlights a batch records together: one chain job per demo and
//! player (and slot, on an HLTV demo), and inside each job one recording
//! block per run of highlights close enough to share a take.

use super::*;
use crate::patch::viewdemo_clock::Clock;

/// How highlights of one demo and player are ordered (and numbered in the
/// Event List): first recorded kill, then last recorded kill, then the Kill
/// Range indices (two kills on one frame make the frames alone tie), then the
/// kill ticks. Nothing in it depends on the order the batch was sent in.
pub(super) fn highlight_order_key(s: &CaptureStreak) -> (i32, i32, usize, usize, Vec<i32>) {
    (
        first_kill_frame(s),
        last_kill_frame(s),
        s.start_index,
        s.end_index,
        s.kills.iter().map(|k| k.0).collect(),
    )
}

/// One chain job's highlights: every highlight of one demo and one player
/// (one slot of them on an HLTV demo), sorted by first recorded kill, each
/// with its index in the batch's highlight list.
pub(super) struct HighlightGroup<'a> {
    pub source_demo: &'a str,
    pub target_player: Option<&'a str>,
    /// Never empty: a group exists because a highlight named it.
    pub highlights: Vec<(usize, &'a CaptureStreak)>,
}

impl HighlightGroup<'_> {
    /// The group's earliest highlight, which stands for the demo: its fps,
    /// frame count, match start, spectator flag and slot are the job's.
    pub fn first(&self) -> &CaptureStreak {
        // `group_highlights` makes a group only from a highlight it pushes.
        self.highlights[0].1
    }
}

/// What makes two highlights one chain job's: demo, player, and the slot to
/// spectate on an HLTV demo ([`spectated_slot`]).
type JobKey<'a> = (&'a str, Option<&'a str>, Option<usize>);

/// The slot the camera has to follow for `streak`, `None` on a POV demo,
/// which shows its recorder. A name is not a slot: a player who reconnects
/// can come back in another one, and two players can share a name. The camera
/// is locked to one slot for a whole job, so each slot gets a job of its own.
fn spectated_slot(streak: &CaptureStreak) -> Option<usize> {
    streak.spectated.then_some(streak.player_index)
}

/// Groups a batch's highlights into chain jobs, one per demo and player (and
/// slot, [`spectated_slot`]), in the order their first highlights start.
///
/// Each highlight carries its index in `highlights` so the blocks built from
/// a group can point back at the exact highlights the caller dispatched, even
/// after [`cut_blocks`] collapses several into one recording.
pub(super) fn group_highlights(highlights: &[CaptureStreak]) -> Vec<HighlightGroup<'_>> {
    let mut grouped: std::collections::HashMap<JobKey, Vec<(usize, &CaptureStreak)>> =
        std::collections::HashMap::new();
    for (idx, streak) in highlights.iter().enumerate() {
        grouped
            .entry((
                streak.source_demo.as_str(),
                streak.target_player.as_deref(),
                spectated_slot(streak),
            ))
            .or_default()
            .push((idx, streak));
    }

    let mut sorted_groups: Vec<_> = grouped.into_iter().collect();
    // The map's order is random per run, so groups whose first highlights
    // share a tick are told apart by demo, player and slot (#1191).
    sorted_groups.sort_by_key(|(key, streaks)| {
        (
            streaks
                .iter()
                .map(|(_, s)| first_kill_frame(s))
                .min()
                .unwrap_or(0),
            *key,
        )
    });
    sorted_groups
        .into_iter()
        .map(|((source_demo, target_player, _), mut highlights)| {
            // By first recorded kill, the frame the record start keys off:
            // `cut_blocks` keeps a block's first highlight's start, so a
            // highlight merged in later must not start before it. This is
            // the `start_tick` order unless `start_tick` is not the first
            // recorded kill. Studio's Kill Range edits move `start_tick` with
            // the range (`streak_visuals.js`); the order must not rest on
            // every sender doing so (#1395).
            //
            // Highlights that share a first kill are told apart by their last
            // recorded kill, then by their kill ticks, so the order (and the
            // Event List numbers built from it) doesn't follow the order the
            // batch was sent in (#1417).
            highlights.sort_by_cached_key(|(_, s)| highlight_order_key(s));
            HighlightGroup {
                source_demo,
                target_player,
                highlights,
            }
        })
        .collect()
}

/// A chain job's recording blocks. The four lists are index-aligned: entry
/// `i` of each describes block `i`.
pub(super) struct Blocks {
    /// Each block as one highlight: the first highlight it covers, its
    /// `end_tick` and kill list stretched over the ones merged into it.
    pub streaks: Vec<CaptureStreak>,
    /// The batch indices of the highlights each block covers. The merge keeps
    /// only the first streak's fields, so the mapping back to the caller's
    /// highlights would otherwise be lost.
    pub sources: Vec<Vec<usize>>,
    /// Whether the block runs straight on from the one before at normal
    /// speed, with no fast-forward between them.
    pub chained_to_previous: Vec<bool>,
    /// Every kill each block records, for the gaps between them (#831). The
    /// merge keeps only an absorbed highlight's last kill in the block's own
    /// list, which would hide the gaps inside it.
    pub kill_frames: Vec<Vec<i32>>,
}

/// Where a block's stages land on the clock the hook's batch runs on, in
/// seconds: the times `runtime_batch` gives the ticks `schedule_clips`
/// schedules, from the block's own kills.
struct PlacedClip {
    speed_drop: f64,
    record_start: f64,
    record_stop: f64,
    post_roll_end: f64,
}

impl PlacedClip {
    fn of(streak: &CaptureStreak, config: &PatcherConfig, demo_fps: f32, clock: &Clock) -> Self {
        let clock = clock.of_clip(&block_kill_frames(streak));
        let window = clip_window(streak, &streak.frame_times, config, demo_fps);
        PlacedClip {
            speed_drop: clock.seconds(window.speed_drop_tick),
            record_start: clock.seconds(window.record_start_tick),
            record_stop: clock.seconds(window.record_stop_tick),
            post_roll_end: clock.seconds(window.post_roll_end_tick),
        }
    }
}

/// Cuts one chain job's highlights (sorted by first recorded kill) into
/// recording blocks, at the demo's `demo_fps`.
///
/// A demo's records don't come at an even rate, so two clips that are apart
/// by its average can still collide on `clock`, the one the hook runs the
/// batch on; `None` when the batch is patched and plays by ticks. With a
/// clock, both questions below are asked of the ticks and of the clock, and
/// either can say the clips are too close: clips whose ticks overlap can't be
/// scheduled apart, however long the clock says there is between them.
///
/// Two separate questions, deliberately not conflated (they used to be,
/// which made every roll-window collision collapse into one take full of
/// dead air between the two highlights):
///
///  1. Do the recordings themselves overlap? Only then must the two
///     highlights become a single take — you can't run two
///     mirv_recordmovie sessions at once.
///  2. Otherwise they stay separate takes, but if the fast-forward
///     round trip between them doesn't fit, it's dropped and playback
///     just stays at normal speed across the gap. Costs a couple of
///     seconds of real-time playback and yields two clean clips instead
///     of one blob. The stopsound flush goes with it — that exists to
///     repair audio the fast-forward desyncs, and there's no
///     fast-forward here to repair.
pub(super) fn cut_blocks(
    highlights: &[(usize, &CaptureStreak)],
    config: &PatcherConfig,
    demo_fps: f32,
    clock: Option<&Clock>,
) -> Blocks {
    let dynamic_pre_roll_ticks = (config.pre_roll_seconds * demo_fps) as i32;
    let dynamic_post_roll_ticks = (config.post_roll_seconds * demo_fps) as i32;
    let start_lead_ticks = (config.record_start_lead * demo_fps) as i32;
    let stop_trail_ticks = (config.record_stop_trail * demo_fps) as i32;
    let min_separation = take_separation_seconds(config);

    let mut merged_streaks: Vec<CaptureStreak> = Vec::new();
    let mut merged_sources: Vec<Vec<usize>> = Vec::new();
    let mut chained_to_previous: Vec<bool> = Vec::new();
    let mut merged_kill_frames: Vec<Vec<i32>> = Vec::new();

    for &(payload_idx, current) in highlights {
        let current = current.clone();
        let current_kills = block_kill_frames(&current);
        if merged_streaks.is_empty() {
            merged_streaks.push(current);
            merged_sources.push(vec![payload_idx]);
            chained_to_previous.push(false);
            merged_kill_frames.push(current_kills);
            continue;
        }

        // Past the first highlight the four lists are non-empty: they grow
        // together, and the first highlight always pushes.
        #[expect(
            clippy::unwrap_used,
            reason = "past the first highlight the four lists are non-empty"
        )]
        let previous = merged_streaks.last().unwrap();
        let prev_stop = last_kill_frame(previous);
        let next_start = first_kill_frame(&current);
        // A clock that starts again between the two (a map change) says
        // nothing of how far apart they are. One that has already run past
        // the earlier clip's time again is not told apart: the hook, which
        // goes by this clock alone, could not keep two such takes apart
        // either.
        let placed = clock
            .filter(|clock| clock.seconds(prev_stop) <= clock.seconds(next_start))
            .map(|clock| {
                (
                    PlacedClip::of(previous, config, demo_fps, clock),
                    PlacedClip::of(&current, config, demo_fps, clock),
                )
            });

        // Recordings overlap, or sit too close for a safe stop/start cycle.
        // OBS needs longer between takes than HLAE does: ~1.065s to
        // finalise a file after `StopRecord` returned, against HLAE's
        // ~0.28s (#9). So each mode brings its own separation, and the
        // HLAE one would ask OBS for a stop/start cycle it cannot service.
        let min_separation_ticks = (min_separation * demo_fps) as i32;
        let takes_collide = blocks_merge(
            prev_stop,
            next_start,
            start_lead_ticks,
            stop_trail_ticks + min_separation_ticks,
        ) || placed.as_ref().is_some_and(|(previous, next)| {
            next.record_start - previous.record_stop < f64::from(min_separation)
        });
        if takes_collide {
            #[expect(
                clippy::unwrap_used,
                reason = "past the first highlight the four lists are non-empty"
            )]
            let last = merged_streaks.last_mut().unwrap();
            last.end_tick = last.end_tick.max(current.end_tick);
            // The record-stop mark is derived from kills[end_index], not
            // from end_tick, so the absorbed highlight's final kill has to
            // join this block's kill list too. Without it recording stops at
            // the *first* highlight's last kill and everything merged in
            // after that is missing from the take — while still looking like
            // one successfully captured block. A highlight nested inside the
            // block (it ends before the block does) keeps the block's stop:
            // moving the mark back to its last kill would cut the longer
            // highlight's later kills from the take (#1395).
            let absorbed_last = current.end_index.min(current.kills.len().saturating_sub(1));
            if let Some(kill) = current
                .kills
                .get(absorbed_last)
                .filter(|kill| kill.0 >= prev_stop)
                .cloned()
            {
                last.kills.push(kill);
                last.end_index = last.kills.len() - 1;
            }
            #[expect(
                clippy::unwrap_used,
                reason = "past the first highlight the four lists are non-empty"
            )]
            merged_sources.last_mut().unwrap().push(payload_idx);
            #[expect(
                clippy::unwrap_used,
                reason = "past the first highlight the four lists are non-empty"
            )]
            let kills = merged_kill_frames.last_mut().unwrap();
            kills.extend(current_kills);
            kills.sort_unstable();
            kills.dedup();
        } else {
            let rolls_collide = blocks_merge(
                prev_stop,
                next_start,
                start_lead_ticks + dynamic_pre_roll_ticks,
                stop_trail_ticks + dynamic_post_roll_ticks,
            ) || placed
                .as_ref()
                .is_some_and(|(previous, next)| next.speed_drop <= previous.post_roll_end);
            merged_streaks.push(current);
            merged_sources.push(vec![payload_idx]);
            chained_to_previous.push(rolls_collide);
            merged_kill_frames.push(current_kills);
        }
    }

    Blocks {
        streaks: merged_streaks,
        sources: merged_sources,
        chained_to_previous,
        kill_frames: merged_kill_frames,
    }
}
