//! A chain job's scheduled commands: the stages each clip plays through
//! (speed drop, sound flush, record start and stop, post-roll end), the
//! console markers Studio reads back, the user's Scheduled Commands, the
//! breadcrumbs and the hand-over to the next demo. Also the director events,
//! the job's other tick-keyed list.

use super::*;
use std::ops::Range;

/// One svc_director STUFFTEXT event per highlight, at its Kill Range's first
/// kill, labelled as the highlight
/// table shows it ("#<row>: <kill_count> kills: <timeline_string>"), plus the
/// MATCH_START and DEMO_END markers, sorted by tick.
pub(super) fn director_events(group: &HighlightGroup) -> Vec<(i32, String)> {
    let mut events: Vec<(i32, String)> = group
        .highlights
        .iter()
        .enumerate()
        .map(|(i, (_, s))| {
            let label = format!("#{}: {} kills: {}", i + 1, s.kill_count, s.timeline_string);
            (first_kill_frame(s), label)
        })
        .collect();

    let first = group.first();
    let match_tick = first.match_start_tick.unwrap_or(0);
    events.push((match_tick, "echo [dod-studio] MATCH_START".to_string()));
    events.push((
        first.total_demo_frames,
        "echo [dod-studio] DEMO_END".to_string(),
    ));
    events.sort_by_key(|e| e.0);
    events
}

/// The frame times a highlight's ticks are placed by: the batch's shared
/// array for its demo when there is one, else the highlight's own.
pub(super) fn frame_times_for<'a>(
    streak: &'a CaptureStreak,
    global_arrays: &'a std::collections::HashMap<std::path::PathBuf, Arc<Vec<f32>>>,
) -> &'a [f32] {
    global_arrays
        .get(std::path::Path::new(&streak.source_demo))
        .map(|a| a.as_slice())
        .unwrap_or_else(|| streak.frame_times.as_slice())
}

/// Where one block's stages land, in demo ticks.
pub(super) struct ClipWindow {
    /// The block's first and last kill, as frame indices into the frame
    /// times: what the record bounds and the Scheduled Commands measure from.
    pub first_kill_frame: usize,
    pub last_kill_frame: usize,
    /// The pre-roll's start, where playback drops back to real time.
    pub speed_drop_tick: i32,
    /// The stopsound flush, never ahead of the speed drop.
    pub sound_flush_tick: i32,
    pub record_start_tick: i32,
    pub record_stop_tick: i32,
    /// The post-roll's end, where fast-forward resumes.
    pub post_roll_end_tick: i32,
    /// Five frames before the demo's last: nothing is scheduled past it.
    pub exit_frame: i32,
    /// The demo's last frame: a command scheduled past it is never written.
    pub last_frame: i32,
    /// The post-roll reached the demo's last ten frames and was cut to
    /// `exit_frame`; the hand-over then runs at `exit_frame` too.
    pub cut_at_demo_end: bool,
}

/// The parts of a demo that play at normal speed: from each clip's speed drop
/// to its post-roll's end, where the fast-forward's own line comes ahead of a
/// later clip's command on that tick. One part over clips that run straight on
/// (`chained_to_previous`, [`Blocks`]).
pub(super) fn real_time_stretches(
    windows: &[ClipWindow],
    chained_to_previous: &[bool],
) -> Vec<Range<i32>> {
    let mut parts: Vec<Range<i32>> = Vec::new();
    for (window, &chained) in windows.iter().zip(chained_to_previous) {
        let end = window.post_roll_end_tick;
        let start = match parts.last() {
            Some(before) if chained => before.start,
            _ => window.speed_drop_tick,
        };
        if chained {
            parts.pop();
        }
        parts.push(start..end);
    }
    parts
}

/// Places one block's stages: the record bounds a start lead before its first
/// kill and a stop trail after its last, the pre-roll and the sound flush
/// before the record start, the post-roll after the record stop, everything
/// kept clear of the demo's end.
pub(super) fn clip_window(
    streak: &CaptureStreak,
    frame_times: &[f32],
    config: &PatcherConfig,
    demo_fps: f32,
) -> ClipWindow {
    // Always use streak.total_demo_frames (which maps to the demo's true
    // playback_frames from the header) as the authoritative final frame count.
    // Do not trust frame_times.len() on its own, as it is truncated
    // at the demo section boundary (type_byte == 5) during scanning.
    let absolute_final_frame = streak.total_demo_frames.max(frame_times.len() as i32);
    let exit_frame = absolute_final_frame.saturating_sub(5);
    let danger_zone = absolute_final_frame.saturating_sub(10);

    // Resolve the physical frame index for the start/end kills directly from
    // kills[i].0 (= frame_index, the 1-based frame counter used during scanning),
    // which is aligned with frame_times[].
    //
    // NOTE: Do NOT apply a .min(frame_times.len()-1) clamp here.
    // When frame_times is empty that saturates to 0 and destroys the index.
    // find_tick_backwards / find_tick_forwards already clamp start_frame
    // internally, and return start_frame as-is when frame_times is empty.
    //
    // NOTE: Do NOT use viewdemo_times here. viewdemo_times[i] stores
    // viewdemo_offset (= SVC_TIME server game clock, e.g. 300.0 s from server
    // start), while frame_times[] contains demo-playback timestamps starting
    // near 0.0. The two domains are incompatible — a position() search would
    // always return None → unwrap_or(0) → every command collapsed to tick 0.
    let physical_frame = first_kill_frame(streak).max(0) as usize;
    let physical_end_frame = last_kill_frame(streak).max(0) as usize;

    let record_start_tick = find_tick_backwards(
        physical_frame,
        config.record_start_lead,
        frame_times,
        demo_fps,
    );
    // Pre-roll is the settle window: playback drops back to normal speed
    // this far ahead of the record start so audio isn't glitched by the
    // fast-forward, then stopsound flushes just before recording begins.
    // The sound flush is clamped so it can never precede the speed drop
    // (which it would for any pre-roll under a second).
    let speed_drop_tick = find_tick_backwards(
        record_start_tick.max(0) as usize,
        config.pre_roll_seconds,
        frame_times,
        demo_fps,
    );
    let sound_lead = config.pre_roll_seconds.min(SOUND_FLUSH_LEAD_SECONDS);
    let sound_flush_tick = find_tick_backwards(
        record_start_tick.max(0) as usize,
        sound_lead,
        frame_times,
        demo_fps,
    );
    let record_stop_tick = find_tick_forwards(
        physical_end_frame,
        config.record_stop_trail,
        frame_times,
        demo_fps,
    );
    let post_roll_end_tick = find_tick_forwards(
        record_stop_tick.max(0) as usize,
        config.post_roll_seconds,
        frame_times,
        demo_fps,
    );

    let cut_at_demo_end = post_roll_end_tick >= danger_zone;
    ClipWindow {
        first_kill_frame: physical_frame,
        last_kill_frame: physical_end_frame,
        speed_drop_tick,
        sound_flush_tick,
        record_start_tick,
        record_stop_tick: record_stop_tick.min(exit_frame),
        post_roll_end_tick: if cut_at_demo_end {
            exit_frame
        } else {
            post_roll_end_tick.min(exit_frame)
        },
        exit_frame,
        last_frame: absolute_final_frame,
        cut_at_demo_end,
    }
}

/// Logs that highlight `index` (0-based) had its post-roll cut at the demo's end.
pub(super) fn log_post_roll_cut(index: usize, streak: &CaptureStreak) {
    let demo_file_name = std::path::Path::new(&streak.source_demo)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    crate::log_markdown(&crate::messages::post_roll_cut_at_demo_end(
        index + 1,
        demo_file_name,
        streak.target_player.as_deref().unwrap_or("Unknown"),
    ));
}

/// The upper-case word a Scheduled Command's markers name its relation by.
fn relation_label(relation: &CommandRelation) -> &'static str {
    match relation {
        CommandRelation::Before => "BEFORE",
        CommandRelation::After => "AFTER",
    }
}

/// The tick a Scheduled Command runs at: its offset before the block's first
/// kill or after its last. One that lands exactly on a stage's tick (the
/// speed drop, the sound flush or the record start before; the record stop
/// after) runs one tick later instead.
pub(super) fn custom_command_tick(
    custom: &crate::patch::CustomCommand,
    window: &ClipWindow,
    frame_times: &[f32],
    demo_fps: f32,
) -> i32 {
    match custom.relation {
        CommandRelation::Before => {
            let mut t = find_tick_backwards(
                window.first_kill_frame,
                custom.offset,
                frame_times,
                demo_fps,
            );
            if t == window.speed_drop_tick
                || t == window.sound_flush_tick
                || t == window.record_start_tick
            {
                t += 1;
            }
            t
        }
        CommandRelation::After => {
            let mut t =
                find_tick_forwards(window.last_kill_frame, custom.offset, frame_times, demo_fps);
            if t == window.record_stop_tick {
                t += 1;
            }
            t
        }
    }
}

/// What to tell the player when a Scheduled Command's tick falls past the
/// demo's last frame, where the patcher cannot write it (#1192); `None` when
/// it lands inside the demo. The offset is the cause, not the highlights.
pub(super) fn past_demo_end_note(
    custom: &crate::patch::CustomCommand,
    target_tick: i32,
    window: &ClipWindow,
    streak: &CaptureStreak,
) -> Option<String> {
    if target_tick <= window.last_frame {
        return None;
    }
    let (how, anchor) = match custom.relation {
        CommandRelation::Before => ("before", window.first_kill_frame),
        CommandRelation::After => ("after", window.last_kill_frame),
    };
    Some(crate::messages::schedule::set_past_the_demos_end(
        crate::game_config::command_mask::masked(&custom.command),
        custom.offset,
        how,
        anchor,
        std::path::Path::new(&streak.source_demo).display(),
        window.last_frame,
    ))
}

/// The note to log when a Scheduled Command at `target_tick` lands outside
/// the block's real-time window; `None` when it lands inside. The command is
/// named with a password's value hidden (#1955).
///
/// Playback runs at `host_framerate 0.05`, uncapped and with nothing drawn
/// (`r_norefresh 1`, #724), until the pre-roll drops it back to real time at
/// the speed drop, and resumes fast-forwarding once the post-roll ends. A
/// command landing outside that window still executes, but it executes while
/// the engine is racing through frames with its audio buffers in a bad state
/// — so anything about sound, timing or rendering does something other than
/// what it looks like it does, and nothing in the captured video explains why.
pub(super) fn fast_forward_note(
    config: &PatcherConfig,
    custom: &crate::patch::CustomCommand,
    target_tick: i32,
    window: &ClipWindow,
) -> Option<String> {
    if !runs_during_fast_forward(
        target_tick,
        window.speed_drop_tick,
        window.post_roll_end_tick,
    ) {
        return None;
    }
    use crate::messages::schedule as say;
    let (where_, fix) = if target_tick < window.speed_drop_tick {
        (
            say::BEFORE_REAL_TIME,
            say::keep_inside_the_pre_roll(config.record_start_lead + config.pre_roll_seconds),
        )
    } else {
        (
            say::AFTER_THE_POST_ROLL,
            say::keep_inside_the_post_roll(config.record_stop_trail + config.post_roll_seconds),
        )
    };
    Some(say::runs_during_fast_forward(
        crate::game_config::command_mask::masked(&custom.command),
        custom.offset,
        if matches!(custom.relation, CommandRelation::Before) {
            "before"
        } else {
            "after"
        },
        target_tick,
        where_,
        fast_forward_host_framerate(config),
        fix,
    ))
}

/// What a chain job's schedule needs to know about the job itself.
pub(super) struct ChainJob<'a> {
    /// The patched demo's stem, `dodstudio_chain_NN`: its aliases' prefix.
    pub demo_name: &'a str,
    /// 0-based place in the batch, and the batch's chain job count.
    pub index: usize,
    pub total: usize,
    /// How many blocks the job records.
    pub clip_count: usize,
    pub demo_fps: f32,
    /// `ds_spec_target <n>` for an HLTV demo, which follows no one by itself
    /// (#247): every clip puts the camera on the highlight's player.
    pub spectate: Option<String>,
}

/// The Initial Delay (`PatcherConfig::initial_delay`: how long a patched demo
/// plays before its first fast-forward), in demo ticks.
fn initial_delay_ticks(config: &PatcherConfig, demo_fps: f32) -> i32 {
    (config.initial_delay * demo_fps) as i32
}

/// A chain job's scheduled commands as they are built.
///
/// Commands are kept in the order they are pushed, and [`Self::into_sorted`]
/// sorts by tick only, stably: commands sharing a tick run in push order, so
/// the order of the `push_` calls is part of the schedule.
pub(super) struct JobSchedule<'a> {
    config: &'a PatcherConfig,
    job: ChainJob<'a>,
    /// Whether the demo opens with a fast-forward towards clip 1.
    fast_forwards_to_clip_1: bool,
    commands: Vec<(i32, String)>,
}

impl<'a> JobSchedule<'a> {
    /// Starts the schedule with what runs once the demo has loaded: the
    /// fast-forward towards clip 1, the camera on an HLTV demo's player, and
    /// the DEMO_START and first NEXT_CLIP markers.
    ///
    /// They run at the Initial Delay, or with clip 1's speed drop when that
    /// comes no later (`clip_1_speed_drop`, a kill in the recording's first
    /// seconds), and then without the fast-forward: there is nothing to skip,
    /// and one behind the speed drop would run on through clip 1's recording
    /// with nothing drawn. The markers never come after clip 1's own: a
    /// DEMO_START ends the clip recording as one that never stopped
    /// (goldsrc-hooks `clip_log.rs`).
    ///
    /// The Initial Delay is for patched demos. The hook waits for the demo
    /// itself, so in a seeking batch it never holds the fast-forward back:
    /// that starts a tick ahead of the speed drop at the latest, whenever
    /// there is anything ahead of it.
    pub fn start(config: &'a PatcherConfig, job: ChainJob<'a>, clip_1_speed_drop: i32) -> Self {
        let latest_opening = if config.hook_runs_batch {
            (clip_1_speed_drop - 1).max(0)
        } else {
            clip_1_speed_drop
        };
        let opening_tick = initial_delay_ticks(config, job.demo_fps).min(latest_opening);
        let mut schedule = JobSchedule {
            config,
            job,
            fast_forwards_to_clip_1: clip_1_speed_drop > opening_tick,
            commands: Vec::new(),
        };
        if schedule.fast_forwards_to_clip_1 {
            schedule.push(opening_tick, "sys_fast_forward");
        }
        schedule.push_spectate(opening_tick);

        // One marker per demo, at its very first scheduled tick — the engine's
        // own live signal that this demo has started playing. Read back by
        // `native/src/obs/log_tail.rs` as `MarkerKind::DemoStart`, carrying
        // (job_idx, total_jobs, clip_count) 1-based, and forwarded up as
        // `EngineEvent::DemoLoading` for the "loading demo N of M" OS
        // notification (issue #98).
        let demo_start = format!(
            "DEMO_START {} {} {}",
            schedule.job.index + 1,
            schedule.job.total,
            schedule.job.clip_count
        );
        schedule.push_echos(opening_tick, &demo_start);

        // The run-up to clip 1, if there is any, starts at the very same tick
        // as DEMO_START above — playback has nothing to do before it. Read back
        // as `MarkerKind::NextClip` for the "fast-forwarding to clip N of M"
        // OS notification (issue #98).
        schedule.push_next_clip(opening_tick, 1);
        schedule
    }

    fn push(&mut self, tick: i32, command: impl Into<String>) {
        self.commands.push((tick, command.into()));
    }

    /// `text` as `[dod-studio]` echoes, split to fit ConsoleCommand frames.
    fn push_echos(&mut self, tick: i32, text: &str) {
        self.commands.extend(build_safe_echos(tick, text));
    }

    /// First person on an HLTV demo's player (nothing on a POV demo).
    fn push_spectate(&mut self, tick: i32) {
        if let Some(target) = self.job.spectate.clone() {
            self.push(tick, IN_EYE);
            self.push(tick, target);
        }
    }

    /// Puts the camera on the player again for a clip 1 that nothing
    /// fast-forwards to. Its other lines may run on the demo's very first
    /// frame, where `ds_spec_target` does nothing while the spectator view or
    /// the player isn't up yet. Once before the kill (at the Initial Delay or
    /// the record start, else halfway to it), and at an Initial Delay after
    /// that: a Scheduled Command that moves the camera is left alone where it
    /// can be.
    ///
    /// A seeking batch goes without the Initial Delay's. Its hook waits for the
    /// demo to settle, but such a batch can fall back to patching without a new
    /// plan.
    fn push_spectate_again(&mut self, window: &ClipWindow) {
        let delay = if self.config.hook_runs_batch {
            0
        } else {
            initial_delay_ticks(self.config, self.job.demo_fps)
        };
        let speed_drop = window.speed_drop_tick;
        let kill = window.first_kill_frame as i32;
        let first = [delay, window.record_start_tick]
            .into_iter()
            .filter(|&tick| tick > speed_drop && tick < kill)
            .min()
            .unwrap_or((speed_drop + kill) / 2);
        if first > speed_drop {
            self.push_spectate(first);
        }
        if delay > first && delay < window.record_stop_tick {
            self.push_spectate(delay);
        }
    }

    /// The NEXT_CLIP marker announcing clip `clip_number` (1-based).
    fn push_next_clip(&mut self, tick: i32, clip_number: usize) {
        let text = format!(
            "NEXT_CLIP {} {} {} {}",
            self.job.index + 1,
            self.job.total,
            clip_number,
            self.job.clip_count
        );
        self.push_echos(tick, &text);
    }

    /// Every Scheduled Command for block `clip_index`, each after its CUSTOM_CMD
    /// marker, logging [`Self::off_speed_note`]'s note for any that has one.
    ///
    /// One that lands past the demo's last frame is left out, with its marker,
    /// and logged: the patcher could not write it anyway (#1192).
    /// `real_time` is the job's [`real_time_stretches`].
    pub fn push_custom_commands(
        &mut self,
        clip_index: usize,
        window: &ClipWindow,
        real_time: &[Range<i32>],
        frame_times: &[f32],
        streak: &CaptureStreak,
    ) {
        let config = self.config;
        for (idx, custom) in config.custom_commands.iter().enumerate() {
            let target_tick = custom_command_tick(custom, window, frame_times, self.job.demo_fps);
            if let Some(note) = past_demo_end_note(custom, target_tick, window, streak) {
                crate::log_markdown(&note);
                continue;
            }
            let marker = format!(
                "CUSTOM_CMD{}_{} - Tick {}",
                idx + 1,
                relation_label(&custom.relation),
                target_tick
            );
            self.push_echos(target_tick, &marker);
            if let Some(note) =
                self.off_speed_note(custom, target_tick, clip_index, window, real_time)
            {
                crate::log_markdown(&note);
            }
            self.push(target_tick, custom.command.clone());
        }
    }

    /// The note to log when block `clip_index`'s Scheduled Command at
    /// `target_tick` doesn't run in the clip's normal-speed stretch: that it
    /// never runs, once the demo's last block has handed over (the hook reads
    /// no line after its `next`, and a patched demo has made way for the next),
    /// else [`fast_forward_note`]'s. `None` when there is nothing to say, as
    /// in the batch's first demo ahead of a clip 1 that nothing fast-forwards
    /// to. A later patched demo still opens in the fast-forward that the one
    /// before it ended in. Nor is there in any other clip's part of `real_time`
    /// ([`real_time_stretches`]).
    pub(super) fn off_speed_note(
        &self,
        custom: &crate::patch::CustomCommand,
        target_tick: i32,
        clip_index: usize,
        window: &ClipWindow,
        real_time: &[Range<i32>],
    ) -> Option<String> {
        if self.is_last_clip(clip_index) && target_tick > self.hand_over_tick(window) {
            let command = crate::game_config::command_mask::masked(&custom.command);
            return Some(if window.cut_at_demo_end {
                // To a tick ahead of the hand-over: a command on the record
                // stop runs a tick later (`custom_command_tick`), and the
                // demo's end can put both on one tick.
                let held = self.hand_over_tick(window) - 1 - window.last_kill_frame as i32;
                crate::messages::schedule::never_runs_past_the_demos_end(
                    command,
                    custom.offset,
                    (held as f32 / self.job.demo_fps.max(1.0)).max(0.0),
                )
            } else {
                crate::messages::schedule::never_runs_after_the_last_clip(
                    command,
                    custom.offset,
                    self.config.record_stop_trail + self.config.post_roll_seconds,
                )
            });
        }
        if self.job.index == 0
            && clip_index == 0
            && !self.fast_forwards_to_clip_1
            && target_tick < window.speed_drop_tick
        {
            return None;
        }
        if real_time.iter().any(|part| part.contains(&target_tick)) {
            return None;
        }
        fast_forward_note(self.config, custom, target_tick, window)
    }

    fn is_last_clip(&self, clip_index: usize) -> bool {
        clip_index + 1 == self.job.clip_count
    }

    /// Block `clip_index`'s stages, from the drop out of fast-forward to the
    /// post-roll's end, and after the job's last block the hand-over to the
    /// next demo (or the batch's end).
    ///
    /// `chained_to_previous` is the job's whole list ([`Blocks`]): a block
    /// chained to the one before never left normal speed, and one followed by
    /// a chained block never returns to fast-forward.
    pub fn push_clip_stages(
        &mut self,
        clip_index: usize,
        window: &ClipWindow,
        chained_to_previous: &[bool],
        ramps: &[kill_gaps::Ramp],
    ) {
        let i = clip_index;
        let demo_name = self.job.demo_name;
        let speed_drop = window.speed_drop_tick;
        let sound_flush = window.sound_flush_tick;
        let record_start = window.record_start_tick;
        let record_stop = window.record_stop_tick;
        let post_roll_end = window.post_roll_end_tick;

        // Stages 1 and 1.5 are the exit from fast-forward. A block chained
        // to the one before it never left normal speed, so there's nothing
        // to drop back to and no fast-forward-induced audio drift to flush.
        let resumes_from_fast_forward = !chained_to_previous.get(i).copied().unwrap_or(false);

        if resumes_from_fast_forward {
            // Back on the player as playback drops to real time: the
            // camera may have been moved while fast-forwarding.
            self.push_spectate(speed_drop);

            // At Speed Flush (Stage 1)
            self.push(speed_drop, "sys_normal_speed");
            self.push(speed_drop + 1, "sys_normal_speed");
            self.push(speed_drop + 2, "sys_normal_speed");
            self.push_echos(speed_drop, &format!("SPEED_FLUSH - Tick {}", speed_drop));

            // At Sound Flush (Stage 1.5)
            self.push(sound_flush, "sys_sound");
        }

        if i == 0 && !self.fast_forwards_to_clip_1 {
            self.push_spectate_again(window);
        }

        // OBS starts each take's recording on its AUDIO_SYNC
        // (`obs::TRIGGER_MARKER`) and hands out take folders in that
        // order, so a chained block needs one too, without the sound
        // flush, which would cut the sound playing on from the clip
        // before (#1169). It lands at least a second after that clip's
        // STOP_RECORD: chained blocks sit OBS's take separation apart.
        if resumes_from_fast_forward || self.config.capture_mode == crate::patch::CaptureMode::Obs {
            self.push_echos(sound_flush, &format!("AUDIO_SYNC - Tick {}", sound_flush));
        }

        // At Start Frame (Stage 2)
        self.push(record_start, format!("{}_route_{}", demo_name, i));
        self.push(record_start, "sys_record_start");
        self.push_echos(
            record_start,
            &format!("START_RECORD - Tick {}", record_start),
        );

        for ramp in ramps {
            self.push(ramp.on_tick, kill_gaps::RAMP_ON);
            self.push(ramp.off_tick, kill_gaps::RAMP_OFF);
        }

        // At End Frame (Stage 3)
        self.push(record_stop, "sys_record_stop");
        self.push_echos(record_stop, &format!("STOP_RECORD - Tick {}", record_stop));

        // At Post-Roll End (Stage 4).
        // Skipped when the next block starts too soon for the round trip to
        // fit — playback just stays at normal speed into it instead.
        let next_block_chained = chained_to_previous.get(i + 1).copied().unwrap_or(false);
        if !next_block_chained {
            self.push(post_roll_end, "sys_fast_forward");
            self.push_echos(
                post_roll_end,
                &format!("FAST_FORWARD - Tick {}", post_roll_end),
            );
            // `chained_to_previous.get(i + 1)` also returns the "false"
            // default when there simply is no block i+1 (the last block
            // in the demo) -- that's not a real next clip to announce, so
            // this needs its own bounds check rather than reusing
            // `!next_block_chained` alone.
            if i + 1 < self.job.clip_count {
                self.push_next_clip(post_roll_end, i + 2);
            }
        }

        if self.is_last_clip(i) {
            self.push_hand_over(window);
        }
    }

    /// The echoes announcing the batch's end, after its last job's post-roll;
    /// empty for every other job.
    fn batch_complete_echos(&self, window: &ClipWindow) -> Vec<(i32, String)> {
        if self.job.index + 1 == self.job.total {
            build_safe_echos(window.post_roll_end_tick, "BATCH_COMPLETE")
        } else {
            Vec::new()
        }
    }

    /// Where the job's last block hands over to the next demo: its
    /// post-roll's end, once any BATCH_COMPLETE echoes have run.
    fn hand_over_tick(&self, window: &ClipWindow) -> i32 {
        if window.cut_at_demo_end {
            window.exit_frame
        } else {
            window.post_roll_end_tick + self.batch_complete_echos(window).len() as i32
        }
    }

    /// After the job's last block: its `<demo>_next` alias, which plays the
    /// next chain demo or ends the batch. The batch's last job announces
    /// BATCH_COMPLETE first and hands over once those echoes have run.
    fn push_hand_over(&mut self, window: &ClipWindow) {
        let echos = self.batch_complete_echos(window);
        self.commands.extend(echos);
        // At Absolute EOF
        self.push(
            self.hand_over_tick(window),
            format!("{}_next", self.job.demo_name),
        );
    }

    /// A BREADCRUMB echo every [`crate::patch::BREADCRUMB_INTERVAL_TICKS`]
    /// from tick 0 to short of `total_demo_frames`.
    pub fn push_breadcrumbs(&mut self, total_demo_frames: i32) {
        let mut step = 0;
        while step < total_demo_frames {
            self.push_breadcrumb(step);
            step += crate::patch::BREADCRUMB_INTERVAL_TICKS;
        }
    }

    /// The breadcrumbs inside one clip, [`crate::patch::CLIP_BREADCRUMB_SECS`]
    /// apart, between its first frame and its last. The game runs them with
    /// the frame they sit on, as it does a player's recorded key presses, so
    /// they take no frame of the clip.
    pub fn push_clip_breadcrumbs(&mut self, window: &ClipWindow) {
        let fps = if self.job.demo_fps > 0.0 {
            self.job.demo_fps
        } else {
            100.0
        };
        let step = ((fps * crate::patch::CLIP_BREADCRUMB_SECS) as i32).max(1);
        let mut tick = window.record_start_tick.saturating_add(step);
        while tick < window.record_stop_tick {
            // One is there already (`push_breadcrumbs`).
            if tick % crate::patch::BREADCRUMB_INTERVAL_TICKS != 0 {
                self.push_breadcrumb(tick);
            }
            tick += step;
        }
    }

    fn push_breadcrumb(&mut self, tick: i32) {
        self.push(
            tick,
            format!("echo \"[dod-studio] BREADCRUMB - Tick {tick}\""),
        );
    }

    /// The finished schedule, sorted by tick (stably, see [`JobSchedule`]).
    pub fn into_sorted(mut self) -> Vec<(i32, String)> {
        self.commands.sort_by_key(|(tick, _)| *tick);
        self.commands
    }
}
