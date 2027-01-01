// game_config/cfg_scan.rs
// What the game's own config files set behind the pipeline's back.
//
// STRICTLY READ-ONLY. This module never writes, edits, moves or deletes a
// config file. The user's configs are theirs; the most this does is say what it
// found and let them decide.
//
// The problem it solves is concrete. The flush sizes its sweep to `r_decals`
// and derives its on-screen test from `mirv_fov`, and both were assumed to come
// from the app's own init commands. They do not have to. A `config.cfg` ending
// in `exec movie.cfg`, and a `movie.cfg` setting `mirv_fov 105`, means the
// engine renders at a FOV the pipeline never hears about — and the only symptom
// is a slightly-too-narrow cone deciding what a camera can see.
//
// Two things this deliberately does not treat as settings:
//
//   * `bind "F7" "r_decals 4000"` — the cvar is a payload, not an execution.
//     Nothing happens until a key is pressed.
//   * `alias foo "r_decals 0"` — same.
//
// Both appear in real DoD configs, and counting them would raise a warning
// about a value the engine never applied.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Cvars the pipeline reads or depends on. Anything here, set anywhere but the
/// app's init commands, is worth telling the user about.
pub const WATCHED_CVARS: &[&str] = &["r_decals", "mirv_fov", "default_fov"];

/// The configs that run at start-up without an `exec` from another config,
/// in the order the game runs them; everything else is only reached by being
/// `exec`'d from one of these. Order matters: the last value for a cvar wins.
///
/// `valve.rc` first: it is the engine's own first `exec` (`Host_Init`), and
/// the stock one execs `autoexec.cfg` at boot. `autoexec.cfg` is listed too,
/// for a game none of whose folders has a `valve.rc` the scan can read (the
/// `valve` fallback folder is not modelled), and is an entry point only
/// there: a `valve.rc` that doesn't exec it leaves it unrun (#2273).
/// `config.cfg` last: it runs once the command line is done
/// (`ForceReloadProfile`), after `autoexec.cfg` (`docs/goldsrc_dod_quirks.md`,
/// "Command Precedence"), and runs again there even when a `valve.rc` exec'd
/// it. `userconfig.cfg` is not one of them: the game runs it only through an
/// `exec` line, so it is followed like any other `exec`. The usual one is the
/// `exec userconfig.cfg` the engine writes as the last line of each
/// `config.cfg` it saves (`Host_WriteConfiguration` in ReHLDS, a rebuild of
/// the engine). With no such line the game leaves it unrun: the #2214 test
/// run saw it not run by itself on both builds (#2273).
const ENTRY_POINTS: &[&str] = &["valve.rc", "autoexec.cfg", "config.cfg"];

/// Bounds on following `exec` chains, so a config that execs itself — or a
/// folder of hundreds — cannot turn a scan into a hang. `MAX_FILES` bounds
/// the different files reached; `MAX_READS` bounds every read, a config
/// exec'd again included, so many tiny reads stop there and not at
/// `MAX_FILES`. `MAX_PARSED_BYTES` bounds the text parsed in one scan, so a
/// large config exec'd over and over stops there: a read that would go past
/// it is not made. It is the most text the file bound alone lets in.
const MAX_DEPTH: usize = 8;
const MAX_FILES: usize = 64;
const MAX_READS: usize = 512;
const MAX_FILE_BYTES: u64 = 1024 * 1024;
const MAX_PARSED_BYTES: u64 = MAX_FILES as u64 * MAX_FILE_BYTES;
/// A full `config.cfg` is a couple of hundred assignments. This is a ceiling on
/// something pathological, not a working limit. It counts different lines, so
/// a config read again never fills it.
const MAX_SETTINGS: usize = 4096;

use super::console_line::{
    assignment, console_words, leading_number, name_and_value, without_comment,
};

/// Commands whose arguments are stored, not run.
const NOT_EXECUTED: &[&str] = &["bind", "unbind", "alias", "bindtoggle", "+bind"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CvarSetting {
    pub cvar: String,
    pub value: String,
    pub file: PathBuf,
    pub line: usize,
    /// Whether this file is reached from a config the engine runs by itself.
    /// A config nobody execs sets nothing.
    pub auto_executed: bool,
}

impl CvarSetting {
    pub fn file_name(&self) -> String {
        display_name(&self.file)
    }
}

/// A config's file name for a warning, or the whole path when it has none.
/// With its folder in front for one beside the game folder
/// ([`exec_search_dirs`]), whose own copy can have the same name.
pub(super) fn display_name(path: &Path) -> String {
    let name_of = |path: &Path| path.file_name().map(|n| n.to_string_lossy().to_string());
    let Some(name) = name_of(path) else {
        return path.to_string_lossy().to_string();
    };
    match path.parent().and_then(name_of) {
        Some(folder) if BESIDE_GAME_FOLDER.iter().any(|end| folder.ends_with(end)) => {
            format!("{folder}\\{name}")
        }
        _ => name,
    }
}

#[derive(Debug, Clone, Default)]
pub struct CfgScan {
    /// Every watched cvar assignment found, in the order the engine would reach
    /// them — so the last entry for a cvar is the one that wins.
    /// A config the game runs twice keeps only its last copy of each line, as
    /// that is the one that counts and a line listed twice reads like a fault.
    pub settings: Vec<CvarSetting>,
    /// Different config files read; one exec'd twice counts once.
    pub files_read: usize,
    /// Configs present in the folder that nothing execs. Reported separately:
    /// they set nothing today, but a `movie.cfg` is one `exec` away from doing
    /// so, and a user reading a warning deserves to know it is there.
    pub unreferenced: Vec<PathBuf>,
    /// Lines that use a renamed hook console name: a `dodstudio_*` one from
    /// before #555, which does nothing in the game, or a `ds_` one since,
    /// which still works as a deprecated name unless its meaning changed
    /// (`MEANING_CHANGED`, #1877). Reported, never rewritten.
    pub renamed: Vec<RenamedConsoleName>,
}

/// A config line using a renamed console name (#555's, or a `ds_` one
/// since): the old name as written, the name that replaced it, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenamedConsoleName {
    pub old: String,
    pub new: String,
    pub file: PathBuf,
    pub line: usize,
}

impl RenamedConsoleName {
    pub fn file_name(&self) -> String {
        display_name(&self.file)
    }
}

impl CfgScan {
    /// The value the engine would end up with for a cvar, considering only
    /// configs it actually executes. Last one wins, as the console does.
    pub fn effective(&self, cvar: &str) -> Option<&CvarSetting> {
        self.settings
            .iter()
            .rfind(|s| s.auto_executed && s.cvar.eq_ignore_ascii_case(cvar))
    }

    /// Every watched cvar that an executed config sets.
    pub fn effective_settings(&self) -> Vec<&CvarSetting> {
        WATCHED_CVARS
            .iter()
            .filter_map(|c| self.effective(c))
            .collect()
    }

    pub fn is_empty(&self) -> bool {
        self.settings.is_empty() && self.unreferenced.is_empty() && self.renamed.is_empty()
    }
}

/// Where a value was stated, for the two value-warning rules (#216).
#[derive(Debug, Clone, PartialEq)]
pub enum ValueSource {
    /// A line in a config the engine executes.
    Config { file: PathBuf, line: usize },
    /// An Initial Command the user typed.
    Initial,
    /// An Initial Command the pipeline appends for itself
    /// (`game_config::final_init_commands`), e.g. `mirv_movie_fps` from Capture FPS.
    App,
    /// A line in a file an Initial Command `exec`s (a seeking batch only:
    /// the demo filter drops the `exec` in a patched batch).
    Exec { file: PathBuf, line: usize },
    /// A line of the in-game DoD Studio window's saved settings
    /// (`dodstudio_ui/settings.cfg`), which the hook applies after the
    /// configs, at the first frame (#478's values view only).
    StudioSettings { line: usize },
    /// A Scheduled Command, `offset_seconds` before each highlight.
    ScheduledBefore { offset_seconds: f32 },
    /// A Scheduled Command, `offset_seconds` after each highlight.
    ScheduledAfter { offset_seconds: f32 },
}

impl ValueSource {
    pub fn is_config(&self) -> bool {
        matches!(self, ValueSource::Config { .. })
    }

    /// A line in one of the user's own files: a config, or a file an
    /// Initial Command execs.
    pub fn is_users_file(&self) -> bool {
        matches!(self, ValueSource::Config { .. } | ValueSource::Exec { .. })
    }

    /// Run by every game as it starts, so an open game has certainly run it:
    /// a config line, or one of the in-game window's saved settings. Every
    /// other source is a capture batch's.
    pub fn runs_at_start(&self) -> bool {
        matches!(
            self,
            ValueSource::Config { .. } | ValueSource::StudioSettings { .. }
        )
    }

    pub fn is_scheduled(&self) -> bool {
        matches!(
            self,
            ValueSource::ScheduledBefore { .. } | ValueSource::ScheduledAfter { .. }
        )
    }
}

/// One value stated for a cvar, and where.
#[derive(Debug, Clone, PartialEq)]
pub struct StatedValue {
    pub value: String,
    pub source: ValueSource,
}

/// Rule 1: a cvar given two or more different values across the configs,
/// Initial Commands and Scheduled `Before` commands.
#[derive(Debug, Clone, PartialEq)]
pub struct ValueConflict {
    pub cvar: String,
    /// Every value stated, in the order the engine runs them: configs, then
    /// Initial Commands, then Scheduled `Before` commands furthest back first.
    pub values: Vec<StatedValue>,
    /// The last of `values`: the one in effect when the highlight plays.
    pub effective: StatedValue,
}

/// Rule 2: a Scheduled `After` command with no `Before` for the same cvar,
/// whose value differs from the baseline. Scheduled Commands fire around every
/// highlight, so nothing puts the value back: the first clip records at the
/// baseline and every later clip at the `After`'s value.
#[derive(Debug, Clone, PartialEq)]
pub struct AsymmetricAfter {
    pub cvar: String,
    /// The last unpaired `After` to fire, which is the value every later clip
    /// starts from.
    pub after: StatedValue,
    /// Rule 1's effective value, which the first clip records at.
    pub baseline: StatedValue,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ValueWarnings {
    pub conflicts: Vec<ValueConflict>,
    pub asymmetric: Vec<AsymmetricAfter>,
}

/// A Scheduled Command, as the value rules need it.
#[derive(Debug, Clone, Copy)]
pub struct ScheduledCommand<'a> {
    pub command: &'a str,
    pub after: bool,
    pub offset_seconds: f32,
}

/// Whether two stated values are the same setting. Case-insensitive, and
/// numeric where both sides are numbers, so `1` and `1.0` agree.
pub(crate) fn same_value(a: &str, b: &str) -> bool {
    match (a.parse::<f64>(), b.parse::<f64>()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a.eq_ignore_ascii_case(b),
    }
}

/// The name a value stated as `cvar` lands on: a renamed `ds_` name the hook
/// passes on sets its new name (#1877), so the two spellings pool together.
fn name_set(cvar: &str) -> &str {
    super::console_prefix::passed_on_to(cvar).unwrap_or(cvar)
}

/// The two value-conflict rules from #216, replacing the old override,
/// shadowed and "Scheduled Commands override earlier values" warnings.
///
/// **Rule 1, conflicting values.** Pool every value stated for a cvar in the
/// executed configs (duplicates included), `init_commands` and the
/// `Before` commands. If they all agree, however many there are, say nothing.
/// Otherwise report it once, naming every value and the effective one: the
/// last in firing order.
///
/// **Rule 2, asymmetric value.** An `After` command with no `Before` for the
/// same cvar ("unpaired"), whose value differs from Rule 1's effective value.
/// An `After`'s value is never part of Rule 1's pool, paired or not, so once
/// any `Before` pairs it neither rule looks at it again. That is the accepted
/// gap in #216: a paired `After` is presumed to be a deliberate restore.
///
/// `init_commands` is the list the engine receives (`final_init_commands`),
/// whose first `user_count` entries the user typed and the rest the pipeline
/// appends. `scheduled` must already be in firing order (`Before`s furthest
/// back first, then `After`s nearest first) and exclude anything reported
/// elsewhere as a hazard or banned.
///
/// A conflict made only of config lines is **not** reported: those are
/// between the user's own files, nothing the app sends is involved, and the
/// scanner records every `word value` line as an assignment, including
/// commands such as `echo`, which would make config-only "conflicts" noisy.
pub fn value_warnings(
    scan: &CfgScan,
    init_commands: &[String],
    user_count: usize,
    scheduled: &[ScheduledCommand],
) -> ValueWarnings {
    value_warnings_with_execs(scan, init_commands, user_count, scheduled, &[])
}

/// [`value_warnings`], with each Initial Command `exec` that `execs` has
/// followed (`follow_initial_exec`) adding its file's settings where the
/// `exec` stands. They count as the user's files, like configs: a conflict
/// made only of config and exec'd-file lines is not reported, for the same
/// `echo` noise reason, but one with an Initial, app or Scheduled value is.
pub fn value_warnings_with_execs(
    scan: &CfgScan,
    init_commands: &[String],
    user_count: usize,
    scheduled: &[ScheduledCommand],
    execs: &[InitialExec],
) -> ValueWarnings {
    let pool = stated_values(scan, &[], init_commands, user_count, scheduled, execs);
    let mut out = ValueWarnings::default();
    for (cvar, values) in &pool {
        #[expect(
            clippy::expect_used,
            reason = "a pool entry is created with its first value"
        )]
        let effective = values.last().expect("a pool entry has a value").clone();
        let disagree = values
            .iter()
            .any(|v| !same_value(&v.value, &effective.value));
        let app_side = values.iter().any(|v| !v.source.is_users_file());
        if disagree && app_side {
            out.conflicts.push(ValueConflict {
                cvar: cvar.clone(),
                values: values.clone(),
                effective,
            });
        }
    }

    // Rule 2. The last unpaired After per cvar is what later clips start from.
    let mut last_after: Vec<(String, StatedValue)> = Vec::new();
    for s in scheduled.iter().filter(|s| s.after) {
        if let Some((cvar, value)) = assigned_cvar(s.command) {
            let cvar = name_set(&cvar).to_string();
            let stated = StatedValue {
                value,
                source: ValueSource::ScheduledAfter {
                    offset_seconds: s.offset_seconds,
                },
            };
            match last_after
                .iter_mut()
                .find(|(c, _)| c.eq_ignore_ascii_case(&cvar))
            {
                Some((_, slot)) => *slot = stated,
                None => last_after.push((cvar, stated)),
            }
        }
    }
    for (cvar, after) in last_after {
        let Some((_, values)) = pool.iter().find(|(c, _)| c.eq_ignore_ascii_case(&cvar)) else {
            // Nothing states a baseline, so there is nothing known to differ
            // from. The old warnings were silent here too.
            continue;
        };
        let paired = values
            .iter()
            .any(|v| matches!(v.source, ValueSource::ScheduledBefore { .. }));
        #[expect(
            clippy::expect_used,
            reason = "a pool entry is created with its first value"
        )]
        let baseline = values.last().expect("a pool entry has a value");
        if !paired && !same_value(&after.value, &baseline.value) {
            out.asymmetric.push(AsymmetricAfter {
                cvar,
                after,
                baseline: baseline.clone(),
            });
        }
    }
    out
}

/// Every value stated for each cvar, pooled per cvar in firing order:
/// the executed configs' lines, then Initial Commands (the user's first
/// `user_count`, then the pipeline's own), with the settings of each file an
/// Initial `exec` reaches (`execs`) where it stands, then the Scheduled
/// `Before` commands in `scheduled`. `studio_settings` (`name, value, line`
/// of the in-game window's saved settings) go between the configs and
/// Initial Commands, where the hook applies them. Cvars in first-seen order
/// and spelling; a renamed `ds_` name pools under the name it sets. What both
/// value rules (#216) and the setting values view (#478) read.
pub fn stated_values(
    scan: &CfgScan,
    studio_settings: &[(String, String, usize)],
    init_commands: &[String],
    user_count: usize,
    scheduled: &[ScheduledCommand],
    execs: &[InitialExec],
) -> Vec<(String, Vec<StatedValue>)> {
    // A Vec rather than a map: a config is a couple of hundred lines.
    let mut pool: Vec<(String, Vec<StatedValue>)> = Vec::new();
    let mut add = |cvar: &str, value: String, source: ValueSource| {
        let cvar = name_set(cvar);
        let stated = StatedValue { value, source };
        match pool.iter_mut().find(|(c, _)| c.eq_ignore_ascii_case(cvar)) {
            Some((_, values)) => values.push(stated),
            None => pool.push((cvar.to_string(), vec![stated])),
        }
    };

    for setting in scan.settings.iter().filter(|s| s.auto_executed) {
        add(
            &setting.cvar,
            setting.value.clone(),
            ValueSource::Config {
                file: setting.file.clone(),
                line: setting.line,
            },
        );
    }
    for (cvar, value, line) in studio_settings {
        add(
            cvar,
            value.clone(),
            ValueSource::StudioSettings { line: *line },
        );
    }
    for (index, command) in init_commands.iter().enumerate() {
        // `exec x.cfg` reads as an assignment too; it is a file to follow.
        if exec_target(command).is_none()
            && let Some((cvar, value)) = assigned_cvar(command)
        {
            let source = if index < user_count {
                ValueSource::Initial
            } else {
                ValueSource::App
            };
            add(&cvar, value, source);
        } else if let Some(followed) = execs.iter().find(|e| e.command == command.trim()) {
            for s in &followed.settings {
                add(
                    &s.cvar,
                    s.value.clone(),
                    ValueSource::Exec {
                        file: s.file.clone(),
                        line: s.line,
                    },
                );
            }
        }
    }
    for s in scheduled.iter().filter(|s| !s.after) {
        if let Some((cvar, value)) = assigned_cvar(s.command) {
            add(
                &cvar,
                value,
                ValueSource::ScheduledBefore {
                    offset_seconds: s.offset_seconds,
                },
            );
        }
    }
    pool
}

/// Cvars that must not change once a demo is playing.
///
/// `r_decals` is the reason this list exists. It bounds how far the engine's
/// rotating decal index may travel before it wraps; it evicts nothing.
/// Lowering it mid-demo strands every decal sitting above the new limit —
/// permanently, for the rest of playback — and the decal flush's design
/// rests on the ring being set once at demo load and never touched again.
///
/// `mirv_fov` is the same shape of problem: `game_config::capture_fov_resolved`
/// reads it once, from `init_commands`/the detected game config, as a pre-pass
/// before the demo plays, and sizes the whole sweep's on-screen test against
/// that single value. A Scheduled Command changing it mid-demo does not
/// retroactively resize anything — the flush already decided what counts as
/// on screen for the entire clip.
///
/// `gl_widescreenfov` widens the effective on-screen FOV for a wide aspect
/// ratio the same way `mirv_fov`/`default_fov` do, but `capture_fov_resolved`
/// never reads it at all — the pipeline has no idea it exists, let alone that
/// it changed. A mid-demo toggle is strictly worse than a mid-demo `mirv_fov`:
/// the flush's sizing goes wrong with nothing anywhere that could have caught it.
///
/// The rest are `builder::write_helper_cfg`'s own recording mechanics —
/// `mirv_movie_filename` is what the `<demo>_route_N` aliases set once per
/// block to route that block's frames to the right take folder, and a
/// scheduled one firing mid-clip would silently write frames into whatever
/// folder it named instead, with nothing to notice the manifest and the disk
/// have diverged. `mirv_recordmovie_start`/`_stop` are what `sys_record_start`/
/// `sys_record_stop` schedule at the block's own record bounds — a stray one
/// races that and can start or end a take at the wrong tick. `mirv_movie_fps`
/// is pinned once at load (see `game_config::final_init_commands`) and everything
/// downstream — the fps stamped into take metadata, Render Studio's own
/// expectation — assumes that never changes mid-batch. `mirv_movie_ffmpeg`
/// configures the direct-to-video encoder pipe the same way, once, before
/// anything records into it. `mirv_agr` is AGR capture mode's recorder: the
/// route aliases start it into each block's own file and `sys_record_stop`
/// ends it, so a scheduled one would end a take early or start one into a file
/// nobody planned.
///
/// `mirv_movie_separate_hud` deliberately is NOT here. It used to be, but the
/// only reason was that the pipeline always re-appended its own value to
/// Initial Commands after the user's, making anything the user set — Initial
/// or Scheduled — moot. That checkbox is gone (#214; typing the
/// command into Initial Commands directly is the only way to use it now), and
/// with it the one confirmed reason to flag this cvar at all. Nothing in this
/// codebase has actually tested what a mid-demo toggle does — unlike
/// `r_decals`/`mirv_fov`, which are measured, this would be a guess by
/// analogy, so it stays untracked rather than asserting a mechanism nobody
/// has verified.
/// `host_framerate` is `sys_fast_forward`/`sys_normal_speed`'s own mechanism
/// for the real-time run-up before recording (`docs/goldsrc_dod_quirks.md`'s
/// audio-resync entry) — a scheduled one races that timing, not the record
/// itself (recording pins its own timestep regardless). `r_norefresh` is the
/// same pair's other switch (#724): the fast-forward draws nothing, and the
/// pre-roll turns drawing back on; a scheduled `1` inside a clip records
/// frames with no world in them.
///
/// All of these share the same failure mode: the capture still completes and
/// still looks plausible.
pub const MID_DEMO_HAZARDS: &[&str] = &[
    "r_decals",
    "mirv_fov",
    "gl_widescreenfov",
    "mirv_movie_filename",
    "mirv_recordmovie_start",
    "mirv_recordmovie_stop",
    "mirv_movie_fps",
    "mirv_movie_ffmpeg",
    "host_framerate",
    "r_norefresh",
    "mirv_agr",
];

/// The cvars `sys_fast_forward` sets to run uncapped between clips and
/// `sys_normal_speed` puts back at every pre-roll (#724; the values are
/// `builder::speed`'s). Not a tier of their own: in Initial Commands they are
/// honoured exactly — that value is what every clip gets back — and scheduled
/// they are reported with `mid_demo_hazards`, because a scheduled one lasts
/// only until the next clip's pre-roll restores the Initial value.
pub const FAST_FORWARD_CVARS: &[&str] = &["fps_override", "fps_max", "gl_vsync"];

/// Commands refused wherever a command can be typed (Initial Commands and
/// Scheduled Commands alike), not merely shadowed or flagged as a mid-demo
/// hazard the way the rest of `MID_DEMO_HAZARDS` is. Two different reasons
/// land a command here:
///
///   * **the pipeline owns it outright** — no dedicated setting exists, and no
///     scenario has been found where a user typing one is anything but a
///     misunderstanding (`mirv_recordmovie_start`/`_stop`, `mirv_movie_ffmpeg`,
///     `host_framerate`, `r_norefresh`);
///   * **DoD's own client has no legitimate non-default value for it at
///     all** — `r_drawentities`, `cl_lw`.
///
/// Distinct from `mirv_movie_fps`, which the pipeline also always pins but
/// which corresponds to a real setting (Output Format → Capture FPS) —
/// typing that is redundant, not dangerous, so it stays shadowed-with-a-
/// warning rather than refused. `mirv_movie_separate_hud` is not here either,
/// and not in `MID_DEMO_HAZARDS`: no setting exists behind it any more
/// (#214), Initial Commands is simply the intended way to use
/// it, and typing it in Scheduled Commands instead is untracked rather than
/// flagged — see `MID_DEMO_HAZARDS`'s own doc comment for why. Also distinct
/// from `mirv_movie_filename`, which used to be here too — see
/// `SCHEDULED_BANNED_COMMANDS` for why it moved.
///
/// - `mirv_recordmovie_start` / `mirv_recordmovie_stop` — the pipeline's own
///   `sys_record_start`/`sys_record_stop` scheduling relies on being the only
///   thing calling these, at exactly the block's own record bounds.
/// - `mirv_movie_ffmpeg` — the direct-to-video encoder pipe, configured once
///   before anything records into it.
/// - `host_framerate` — `sys_fast_forward`/`sys_normal_speed`'s own mechanism
///   for the real-time run-up before recording. Floated as possibly having a
///   legitimate creative use (frame-by-frame stepping, per
///   `docs/goldsrc_dod_quirks.md`'s High-Precision Frame Pacing entry) and
///   rejected: "It's dangerous and nobody uses that."
/// - `r_norefresh` — the same pair's drawing switch (#724): `sys_fast_forward`
///   sets it so the fast-forward skips the 3D pass, `sys_normal_speed` clears
///   it at every pre-roll. A user's `1` is either undone before any clip
///   records (Initial Commands) or records clips with no world drawn
///   (scheduled); there is no value of it a capture can want.
/// - `r_drawentities` / `cl_lw` — DoD 1.3's `client.dll` runs a cvar-enforcement
///   check inside `CHud::Redraw`: if either is not `1`, it forces the correct
///   value back, prints an error, and calls `quit` — the process exits
///   outright rather than merely correcting course. Refused here for both,
///   because Initial/Scheduled Commands are cheap to restrict and this module
///   cannot see whether a user's own configs also turned cheats on.
///
///   The two are *not* equally reachable, though, and `FATAL_CVARS` draws the
///   distinction that matters when scanning a user's config files. `cl_lw` is
///   an ordinary client cvar and simply takes the value it is given.
///   `r_drawentities` is on GoldSrc's own hardcoded clamp list: while
///   `sv_cheats` is `0` the engine resets it to `1.0` and the value never
///   survives long enough for DoD's client to see it. Verified live and in
///   the binaries — `hw.dll` `0x1d455c9`, gated on `sv_cheats` at `0x1e56404`.
/// - `ds_capture_batch` / `ds_capture_schedule` — the hook DLL's runners for a
///   batch run without patched demos (#434). One started from a batch's own
///   commands would replace the batch that is running.
/// - `ds_player_spray` — writes the game's own spray file (`tempdecal.wad`)
///   (#428). A demo draws the sprays it recorded (or Configuration > Players'),
///   never that file, so from a batch it would change the user's spray on
///   disk and nothing on screen.
/// - `ds_debug_hang_test` — stops the game on purpose to check the hang
///   reporter (#1406). A batch can want no value of it: at demo load it
///   freezes every demo, scheduled it records a frozen picture. The hook
///   refuses it during playback too, so this only says so up front.
pub const BANNED_COMMANDS: &[&str] = &[
    "mirv_recordmovie_start",
    "mirv_recordmovie_stop",
    "mirv_movie_ffmpeg",
    "host_framerate",
    "r_norefresh",
    "ds_capture_batch",
    "ds_capture_schedule",
    "ds_player_spray",
    "ds_debug_hang_test",
    "r_drawentities",
    "cl_lw",
];

/// A cvar DoD's own client quits the game over, plus what it takes for that to
/// actually be reachable.
///
/// A command typed into Initial or Scheduled Commands is refused outright via
/// `BANNED_COMMANDS` — but a config file the user already has is a different
/// problem: nothing here writes to it (STRICTLY READ-ONLY, module-level
/// doc), so the most this can do is detect and warn. See `fatal_cvar_hazards`.
///
/// Both cvars are checked inside `CHud::Redraw` (`client.dll` RVA `0x1936e20`),
/// so the failure is not confined to start-up: a config that only sets one
/// after the HUD is already drawing is exactly as fatal as setting it before
/// launch. The check runs when the HUD *draws*, which is also why it does not
/// fire while the console is open — see `docs/goldsrc_dod_quirks.md`.
pub struct FatalCvar {
    pub cvar: &'static str,
    /// The only value that does not quit the game.
    pub required: &'static str,
    /// Whether reaching DoD's client requires cheats to be on.
    ///
    /// GoldSrc clamps some renderer cvars itself, on a hardcoded list gated on
    /// `sv_cheats` (`hw.dll` `0x1d455c9`). While `sv_cheats` is `0` the engine
    /// resets `r_drawentities` to `1.0` and the value never survives to be
    /// read, so a config setting it is inert — reporting that as fatal would
    /// block a capture over a harmless line. `cl_lw` has no such clamp and is
    /// always fatal.
    pub needs_sv_cheats: bool,
}

pub const FATAL_CVARS: &[FatalCvar] = &[
    FatalCvar {
        cvar: "r_drawentities",
        required: "1",
        needs_sv_cheats: true,
    },
    FatalCvar {
        cvar: "cl_lw",
        required: "1",
        needs_sv_cheats: false,
    },
];

/// Whether an executed config turns cheats on, which is what decides if a
/// `needs_sv_cheats` entry can reach DoD's client at all. Any non-zero number
/// the value starts with counts ([`leading_number`]); a value that starts with
/// no number is treated as off, matching the engine's own float coercion of a
/// cvar string.
fn sv_cheats_enabled(scan: &CfgScan) -> bool {
    scan.effective("sv_cheats")
        .is_some_and(|s| leading_number(&s.value).is_some_and(|v| v != 0.0))
}

/// One cvar a config sets to a value DoD's own client will quit the game over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FatalCvarSetting {
    pub cvar: String,
    pub value: String,
    /// The only value that does not crash — always `"1"` today, but named
    /// rather than hardcoded so a caller's message stays correct if
    /// `FATAL_CVARS` ever gains an entry with a different one.
    pub required: String,
    pub file: PathBuf,
    pub line: usize,
}

impl FatalCvarSetting {
    pub fn file_name(&self) -> String {
        display_name(&self.file)
    }
}

/// Every `FATAL_CVARS` entry an executed config sets to something other than
/// its required value.
///
/// Uses `CfgScan::effective`, the same last-one-wins resolution as everything
/// else here — a `movie.cfg` that first sets `r_drawentities 0` and later
/// corrects it back to `1` is not a hazard, because that is genuinely the
/// value the engine ends up with.
pub fn fatal_cvar_hazards(scan: &CfgScan) -> Vec<FatalCvarSetting> {
    let cheats = sv_cheats_enabled(scan);
    FATAL_CVARS
        .iter()
        .filter_map(|entry| {
            if entry.needs_sv_cheats && !cheats {
                // The engine clamps it back before anything downstream reads
                // it, so the config line is inert rather than fatal.
                return None;
            }
            let setting = scan.effective(entry.cvar)?;
            (setting.value != entry.required).then(|| FatalCvarSetting {
                cvar: setting.cvar.clone(),
                value: setting.value.clone(),
                required: entry.required.to_string(),
                file: setting.file.clone(),
                line: setting.line,
            })
        })
        .collect()
}

/// Listed commands in `commands` as (matched cvar, whole trimmed line) pairs,
/// in order, matching each `;` command the game runs ([`commands_in`], #2233).
fn commands_matching(list: &[&str], commands: &[String]) -> Vec<(String, String)> {
    commands
        .iter()
        .flat_map(|raw| {
            let trimmed = raw.trim();
            commands_in(trimmed).into_iter().filter_map(move |command| {
                let head = command.split_whitespace().next()?;
                list.iter()
                    .find(|h| head.eq_ignore_ascii_case(h))
                    .map(|h| ((*h).to_string(), trimmed.to_string()))
            })
        })
        .collect()
}

/// Commands from `MID_DEMO_HAZARDS` that must not be run during playback, and
/// the `FAST_FORWARD_CVARS` the next pre-roll would put back. Only meaningful
/// against Scheduled Commands: the latter are honoured in Initial Commands.
pub fn mid_demo_hazards(commands: &[String]) -> Vec<(String, String)> {
    let mut hits = commands_matching(MID_DEMO_HAZARDS, commands);
    hits.extend(commands_matching(FAST_FORWARD_CVARS, commands));
    hits
}

/// Commands from `BANNED_COMMANDS` present anywhere in `commands` — Initial
/// or Scheduled alike. Refused outright, not merely shadowed or flagged.
pub fn banned_commands(commands: &[String]) -> Vec<(String, String)> {
    commands_matching(BANNED_COMMANDS, commands)
}

/// Cvars that are fine — expected, even — in Initial Commands, but must be
/// refused outright rather than merely flagged as a `MID_DEMO_HAZARDS`
/// warning when they show up in Scheduled Commands instead.
///
/// `r_decals`, `mirv_fov` and `gl_widescreenfov` all feed the decal flush's
/// one-time sizing pre-pass: `r_decals` bounds the decal ring, `mirv_fov`
/// sizes the on-screen sweep test against `game_config::capture_fov_resolved`'s
/// single read of it before the demo plays, and `gl_widescreenfov` widens the
/// effective FOV the same way without the flush even knowing the cvar exists.
/// A Scheduled Command changing any of them mid-demo does not retroactively
/// resize anything — the flush already decided what counts as on screen for
/// the entire clip — so a warning banner isn't enough here the way it is for
/// the rest of `MID_DEMO_HAZARDS`: the capture would complete and look
/// plausible while quietly being wrong, hence refused rather than a hazard.
///
/// `mirv_movie_filename` is a different shape of exception, moved here from
/// `BANNED_COMMANDS`: in Initial Commands (or a config) it is
/// not merely safe, it is inert — `build_batch_queue` schedules a fresh
/// `<demo>_route_N` alias (which sets it) at the same tick as every block's
/// own `sys_record_start`, for every block including the first, so a value
/// stated at demo load never survives to any actual recording (see
/// `NOOP_IN_INIT_COMMANDS`, which reports exactly that). Scheduled instead,
/// it fires mid-clip — between one block's route alias and the next — and
/// genuinely misroutes that block's frames, which is the danger it was
/// originally banned everywhere for.
///
/// `mirv_agr` (#450) is here rather than in `BANNED_COMMANDS`, a deliberate
/// call. Scheduled, it collides with AGR capture mode's own start/stop at each
/// block's bounds. Outside that mode a scheduled `mirv_agr start` names one
/// fixed file for every highlight, so each clip overwrites the last; AGR mode
/// is the way to get one file per clip. In Initial Commands it is not a collision: a
/// `mirv_agr start` there opens a file at demo load, and in AGR mode the first
/// block's own start simply closes it and opens the planned one (HLAE's start
/// closes any recording already open). So it is refused only where it can
/// actually misplace a take — the same shape as `mirv_movie_filename`.
///
/// `dem_speed` (#831) is the demo player's speed, which the pipeline sets
/// itself: Fast-forward gaps between kills schedules `dem_speed <N>` and
/// `dem_speed 1` around each long gap (`builder::kill_gaps`). A scheduled one
/// would fight those, and one that outlasts its clip speeds up the next
/// clip's whole recording. In Initial Commands it does nothing harmful: the
/// hook's batch puts the speed back to 1 after each demo's init lines.
pub const SCHEDULED_BANNED_COMMANDS: &[&str] = &[
    "r_decals",
    "mirv_fov",
    "gl_widescreenfov",
    "mirv_movie_filename",
    "mirv_agr",
    "dem_speed",
];

// ── The demo command filter (#679) ──────────────────────────────────────────
//
// Every type-3 `ConsoleCommand` frame a demo carries goes through the same
// filter as `svc_stufftext` before it reaches the command buffer (`hw+0x1dce0`
// pre-Anniversary, `hw+0x1aaa30` on the 25th Anniversary build;
// `docs/goldsrc_hw_dll_survey.md` §13.3). A command it matches is dropped with
// nothing printed. A patched batch (one that can't seek) writes Initial and
// Scheduled Commands into the demo as `ConsoleCommand` frames (`engine.rs`),
// so both are filtered there. A seeking batch doesn't: the hook DLL runs both
// lists through `ClientCmd` (`runtime_batch.rs`, goldsrc-hooks `batch.rs`),
// which skips the filter, so the Commands tab reports this tier only for a
// patched batch. A config the engine execs at start-up is a different path and is not
// filtered either. The lists below are the filter's own, read offline from
// `hw.dll`.
//
// This is the tier `exec` and `quit` used to have to themselves: `dod-studio`
// once planned to `exec` a per-demo config and to inject `quit` at batch end,
// and neither ever did anything (`docs/hlae_protocols.md`, "Sandbox Escape").
// Both are just two cases of this filter.
//
// The third stage of the filter, which runs only when `cl_filterstuffcmd` is
// non-zero (default `0`), is not modelled.

/// Dropped when the command's name contains one of these, any case. A
/// substring test, so HLAE's `mirv_matte_setcolor` is dropped for `_set`.
pub const DEMO_FILTER_NAME_CONTAINS: &[&str] = &[
    "bind",
    "_set",
    "unbind",
    "retry",
    "quit",
    "_restart",
    "motd_write",
    "motdfile",
    "kill",
    "exit",
    "writecfg",
    "cl_filterstuffcmd",
    "unbindall",
];

/// Dropped when the command's name starts with one of these, any case.
pub const DEMO_FILTER_NAME_STARTS_WITH: &[&str] = &["connect"];

/// Dropped when the whole line starts with one of these.
pub const DEMO_FILTER_LINE_STARTS_WITH: &[&str] = &["alias "];

/// Dropped when one of these appears anywhere on the line, arguments
/// included. `exec` is exempt only in the `tfc` game directory, never in DoD.
pub const DEMO_FILTER_LINE_CONTAINS: &[&str] = &[
    "bind ",
    "unbind ",
    "_restart",
    "exit",
    "writecfg",
    "cl_filterstuffcmd",
    "unbindall",
    "exec",
];

/// Dropped when one of these starts a word anywhere on the line: at the
/// start, or after a space, `;` or newline. So `reconnect ` is not caught by
/// `connect `, but `echo got a kill` is caught by `kill`.
pub const DEMO_FILTER_WORD_STARTS_WITH: &[&str] = &[
    "connect ",
    "motd_write",
    "motdfile",
    "retry",
    "_set",
    "quit",
    "kill",
];

/// Which of the filter's rules dropped a command, and the text it matched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DemoFilterRule {
    NameContains(&'static str),
    NameStartsWith(&'static str),
    LineStartsWith(&'static str),
    LineContains(&'static str),
    WordStartsWith(&'static str),
}

impl DemoFilterRule {
    /// The rule's kind, as the frontend's strings key it.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::NameContains(_) => "nameContains",
            Self::NameStartsWith(_) => "nameStartsWith",
            Self::LineStartsWith(_) => "lineStartsWith",
            Self::LineContains(_) => "lineContains",
            Self::WordStartsWith(_) => "wordStartsWith",
        }
    }

    /// The text the rule matched, without the trailing space some carry.
    pub fn pattern(&self) -> &'static str {
        match self {
            Self::NameContains(p)
            | Self::NameStartsWith(p)
            | Self::LineStartsWith(p)
            | Self::LineContains(p)
            | Self::WordStartsWith(p) => p.trim_end(),
        }
    }
}

/// The first of the filter's rules `command` matches, in the engine's order
/// (name first, then the whole line), or `None` when the command gets
/// through. The name is the first word, as `Cmd_Argv(0)` sees it.
///
/// The name stage is case-insensitive in the engine. Whether the line stage
/// is was not read, so it is matched case-insensitively too: a false "this is
/// dropped" costs a glance, a missed one costs a clip.
pub fn demo_filter_rule(command: &str) -> Option<DemoFilterRule> {
    let line = command.trim().to_ascii_lowercase();
    let name = line.split_whitespace().next()?.trim_matches('"');

    if let Some(p) = DEMO_FILTER_NAME_CONTAINS.iter().find(|p| name.contains(*p)) {
        return Some(DemoFilterRule::NameContains(p));
    }
    if let Some(p) = DEMO_FILTER_NAME_STARTS_WITH
        .iter()
        .find(|p| name.starts_with(*p))
    {
        return Some(DemoFilterRule::NameStartsWith(p));
    }
    if let Some(p) = DEMO_FILTER_LINE_STARTS_WITH
        .iter()
        .find(|p| line.starts_with(*p))
    {
        return Some(DemoFilterRule::LineStartsWith(p));
    }
    if let Some(p) = DEMO_FILTER_LINE_CONTAINS.iter().find(|p| line.contains(*p)) {
        return Some(DemoFilterRule::LineContains(p));
    }
    let starts_a_word = |p: &str| {
        line.match_indices(p)
            .any(|(i, _)| i == 0 || matches!(line.as_bytes()[i - 1], b' ' | b';' | b'\n'))
    };
    DEMO_FILTER_WORD_STARTS_WITH
        .iter()
        .find(|p| starts_a_word(p))
        .map(|p| DemoFilterRule::WordStartsWith(p))
}

/// A command the demo filter drops, and the rule that drops it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DemoFiltered {
    /// The whole command, trimmed.
    pub command: String,
    pub rule: DemoFilterRule,
}

/// Every command in `commands` the demo filter drops, in order. Applies to
/// Initial and Scheduled Commands alike, in a patched batch only: there both
/// reach the game as demo frames.
pub fn demo_filtered_commands(commands: &[String]) -> Vec<DemoFiltered> {
    commands
        .iter()
        .filter_map(|raw| {
            demo_filter_rule(raw).map(|rule| DemoFiltered {
                command: raw.trim().to_string(),
                rule,
            })
        })
        .collect()
}

/// Commands that do nothing specifically in Initial Commands (or a config
/// the engine executes) — not because the engine drops them, but because the
/// pipeline itself always overwrites the value before anything downstream
/// could read it, or never reads it (`SEEK_SKIP_CVAR`). Scheduling one instead
/// is a different, genuinely dangerous story — see `SCHEDULED_BANNED_COMMANDS`.
/// `ds_capture_run_in_background` and `ds_capture_stay_behind` are set by every
/// batch after the user's own commands, the second from
/// `PatcherConfig::keep_game_behind`.
pub const NOOP_IN_INIT_COMMANDS: &[&str] = &[
    "mirv_movie_filename",
    "ds_capture_run_in_background",
    "ds_capture_stay_behind",
    "ds_demo_seek_skip_between",
];

/// A batch's own seeks ignore it (`goldsrc-hooks` `demo_seek::seek_running_between`):
/// it is for the ones the user types. So in a config it does what it is there
/// for, and only in Initial Commands is it reported.
pub const SEEK_SKIP_CVAR: &str = "ds_demo_seek_skip_between";

/// `NOOP_IN_INIT_COMMANDS` checked against Initial Commands. What the demo
/// filter drops is reported separately, by `demo_filtered_commands`.
pub fn noop_commands_in_init(commands: &[String]) -> Vec<(String, String)> {
    commands_matching(NOOP_IN_INIT_COMMANDS, commands)
}

/// Renamed hook console names (#555's, or a `ds_` one since) in Initial or
/// Scheduled Commands, as
/// (old name, new name, whole trimmed command). Studio moves its saved lists
/// to the new names when settings load, so this only finds one typed or
/// pasted since. A `dodstudio_` name does nothing in the game; a `ds_` one
/// still works as a deprecated name, except the `MEANING_CHANGED` rows,
/// which set nothing (#1877). Either way the line should move to the new
/// name.
pub fn renamed_commands(commands: &[String]) -> Vec<(String, String, String)> {
    commands
        .iter()
        .flat_map(|raw| {
            let trimmed = raw.trim();
            super::console_prefix::old_names_in(trimmed)
                .into_iter()
                .map(move |(old, new)| (old, new, trimmed.to_string()))
        })
        .collect()
}

/// Commands from `SCHEDULED_BANNED_COMMANDS` present in `commands`. Only
/// meaningful against Scheduled Commands — these three are exactly how the
/// decal flush is meant to be configured when used as Initial Commands, so
/// callers must not run this against `init_commands`.
pub fn scheduled_banned_commands(commands: &[String]) -> Vec<(String, String)> {
    commands_matching(SCHEDULED_BANNED_COMMANDS, commands)
}

/// What a list of commands leaves a cvar set to, last one winning.
pub fn effective_in(commands: &[String], cvar: &str) -> Option<String> {
    commands.iter().rev().find_map(|raw| {
        let (name, value) = name_and_value(raw)?;
        name.eq_ignore_ascii_case(cvar).then_some(value)
    })
}

/// The cvar a command assigns to, if it assigns to one at all: a quoted
/// value with spaces is one value, and a known command (`echo`, `connect`)
/// assigns nothing.
pub fn assigned_cvar(command: &str) -> Option<(String, String)> {
    assignment(command)
}

/// Scan the configs the game runs as it starts. Never writes anything.
///
/// `game_dir` is the folder holding the configs — for DoD, `<hl.exe dir>/dod`.
/// Each config is looked for there first, then in the folders beside it that
/// the game also reads ([`exec_search_dirs`]).
pub fn scan(game_dir: &Path) -> CfgScan {
    let mut out = CfgScan::default();
    if !game_dir.is_dir() {
        return out;
    }

    let mut walk = Walk::default();
    let dirs = exec_search_dirs(game_dir);
    for entry in ENTRY_POINTS {
        // Only a valve.rc runs autoexec.cfg: the game's own, which has been
        // followed by now if it could be read, else the stock one, which
        // execs it.
        if *entry == "autoexec.cfg" && out.files_read > 0 {
            continue;
        }
        if let Some(path) = resolve_exec(&dirs, entry) {
            read_config(&path, &dirs, &mut walk, &mut out, true);
        }
    }
    walk.keep_last_copies(&mut out);

    // Configs sitting in the folder that nothing reached.
    if let Ok(dir) = std::fs::read_dir(game_dir) {
        let mut loose: Vec<PathBuf> = dir
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.is_file()
                    && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("cfg"))
                    && !walk.visited.contains(&normalise(p))
            })
            .collect();
        loose.sort();
        out.unreferenced = loose;
    }

    out
}

type ScanCache = std::sync::RwLock<std::collections::HashMap<PathBuf, std::sync::Arc<CfgScan>>>;

fn scan_cache() -> &'static ScanCache {
    static CACHE: std::sync::OnceLock<ScanCache> = std::sync::OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// Makes `scan` what [`scan_cached`] answers for `game_dir` from here on.
pub(super) fn keep_scan(game_dir: &Path, scan: std::sync::Arc<CfgScan>) {
    if let Ok(mut write) = scan_cache().write() {
        write.insert(normalise(game_dir), scan);
    }
}

/// `scan`, as it was last kept for the folder; read now when it never was.
///
/// The pipeline asks per demo — once to resolve the capture FOV and once to
/// report — so a batch of forty demos would otherwise re-read and re-parse the
/// same configs eighty times. Each batch and each config report reads them
/// afresh first (`init_stated`), so a config edited while Studio is open counts.
pub fn scan_cached(game_dir: &Path) -> std::sync::Arc<CfgScan> {
    let cache = scan_cache();
    let key = normalise(game_dir);

    if let Ok(read) = cache.read()
        && let Some(hit) = read.get(&key)
    {
        return std::sync::Arc::clone(hit);
    }

    let scanned = std::sync::Arc::new(scan(game_dir));
    if let Ok(mut write) = cache.write() {
        // Another thread may have inserted while this one was scanning. Either
        // result is correct; keeping the stored one keeps them all identical.
        return std::sync::Arc::clone(write.entry(key).or_insert(scanned));
    }
    scanned
}

// ── Following an Initial Command's `exec` ────────────────────────────────────
//
// `exec_search_dirs` and `resolve_exec` serve the start-up scan above too.
//
// In a seeking batch the hook DLL runs Initial Commands through
// `ClientCmd`, which skips the demo filter, so an `exec movie.cfg` there runs
// the file. Its settings then join the value rules at the place of the `exec`.
// Read-only, like the rest of this module.

/// What the names of the folders beside the game folder end in that the game
/// runs configs from too.
const BESIDE_GAME_FOLDER: [&str; 2] = ["_addon", "_downloads"];

/// The folders the game looks in for a file an `exec` names, in order.
/// `Cmd_Exec_f` (both builds; `hw+0x1b5bde` on the 25th Anniversary one)
/// opens the file under the `GAMECONFIG` path ID, which is the game folder
/// alone, then `GAME`, which adds the `_addon` folder (every game Studio
/// starts has `-addons` on its launch line, `types.rs`), then every search
/// path, which adds `_downloads` (`GAMEDOWNLOAD`). So the game folder's copy
/// wins over `_addon`'s. The `valve` fallback folders are not modelled.
pub fn exec_search_dirs(game_dir: &Path) -> Vec<PathBuf> {
    let Some(name) = game_dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
    else {
        return vec![game_dir.to_path_buf()];
    };
    let sibling = |suffix: &str| game_dir.with_file_name(format!("{name}{suffix}"));
    std::iter::once(game_dir.to_path_buf())
        .chain(BESIDE_GAME_FOLDER.map(sibling))
        .collect()
}

/// The file an `exec` command names, or `None` when `command` is not one.
pub fn exec_target(command: &str) -> Option<String> {
    let mut words = console_words(command).into_iter();
    if !words.next()?.eq_ignore_ascii_case("exec") {
        return None;
    }
    words
        .next()
        .map(|target| target.trim().to_string())
        .filter(|target| !target.is_empty())
}

/// An Initial Command `exec <file>`, followed into the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InitialExec {
    /// The command, trimmed.
    pub command: String,
    /// The file the game would run, or `None` when the game refuses the name
    /// or no folder in [`exec_search_dirs`] has it ("couldn't exec").
    pub file: Option<PathBuf>,
    /// Every assignment in it, and in the files it execs in turn, in the
    /// order the game runs them. Bounded like the start-up scan: depth, file
    /// count and size, and no `exec` of a file already open up the chain, so
    /// an exec loop ends.
    pub settings: Vec<CvarSetting>,
    /// Every renamed console name in those files, as the start-up scan
    /// lists them (#1819: a project's own cfg is often exec'd only here).
    pub renamed: Vec<RenamedConsoleName>,
}

/// Follows `command` when it is an `exec`, reading only. `game_dir` is the
/// game folder (`<hl.exe dir>/dod`).
pub fn follow_initial_exec(game_dir: &Path, command: &str) -> Option<InitialExec> {
    let target = exec_target(command)?;
    let dirs = exec_search_dirs(game_dir);
    let file = resolve_exec(&dirs, &target);
    let mut out = CfgScan::default();
    if let Some(path) = &file {
        let mut walk = Walk::default();
        read_config(path, &dirs, &mut walk, &mut out, true);
        walk.keep_last_copies(&mut out);
    }
    Some(InitialExec {
        command: command.trim().to_string(),
        file,
        settings: out.settings,
        renamed: out.renamed,
    })
}

/// `dirs::canonicalize` would resolve symlinks and fail on missing files; all
/// this needs is a stable key so an `exec` cycle is recognised.
fn normalise(path: &Path) -> PathBuf {
    PathBuf::from(path.to_string_lossy().to_lowercase().replace('\\', "/"))
}

/// The file an `exec` line names, looked for in `dirs` in order, or `None`
/// when the game would not run one. `Cmd_Exec_f`'s own checks come first:
/// it refuses a name containing a backslash, `:`, `~` or `..`, or starting
/// with `/` ("invalid path"), one with more than one `.` ("invalid
/// filename"), and one not ending in `.cfg` or `.rc` ("not a .cfg or .rc
/// file"); it adds no extension.
fn resolve_exec(dirs: &[PathBuf], target: &str) -> Option<PathBuf> {
    let name = unquote(target);
    if name.is_empty()
        || ['\\', ':', '~'].iter().any(|c| name.contains(*c))
        || name.contains("..")
        || name.starts_with('/')
        || name.matches('.').count() > 1
    {
        return None;
    }
    let ext = name.rsplit_once('.').map(|(_, ext)| ext)?;
    if !ext.eq_ignore_ascii_case("cfg") && !ext.eq_ignore_ascii_case("rc") {
        return None;
    }
    dirs.iter().find_map(|dir| {
        let next = dir.join(&name);
        next.is_file().then_some(next)
    })
}

/// One scan's way through the `exec` lines.
#[derive(Default)]
struct Walk {
    /// The files open above the current one: an `exec` of one of them is a
    /// loop and is not followed.
    chain: Vec<PathBuf>,
    /// Every file reached, read or not, for the configs nothing runs.
    visited: HashSet<PathBuf>,
    /// Every read, a repeat and a file that would not read included.
    reads: usize,
    /// Bytes of text parsed, a repeat included, against `MAX_PARSED_BYTES`.
    parsed: u64,
    /// Where each of the scan's `settings` is written: file, line and the
    /// command's place on the line.
    origins: Vec<(PathBuf, usize, usize)>,
    /// The different `origins`, which `MAX_SETTINGS` counts.
    lines: HashSet<(PathBuf, usize, usize)>,
}

impl Walk {
    /// Keeps only the last copy of each line a config read twice set, so it
    /// is listed once, at the place it counts. The last setting of every
    /// cvar is a last copy, so the value that applies does not change. It
    /// also runs mid-walk, so copies never pile up: running it early keeps
    /// the same rows.
    fn keep_last_copies(&mut self, out: &mut CfgScan) {
        let mut seen = HashSet::new();
        let mut kept: Vec<(CvarSetting, (PathBuf, usize, usize))> =
            std::mem::take(&mut out.settings)
                .into_iter()
                .zip(std::mem::take(&mut self.origins))
                .rev()
                .filter(|(_, origin)| seen.insert(origin.clone()))
                .collect();
        kept.reverse();
        (out.settings, self.origins) = kept.into_iter().unzip();
    }
}

/// `dirs` are the folders an `exec` inside the file is looked for in. A file
/// exec'd from two places is read at each, as the game runs it at each, and
/// a renamed name is listed on a file's first read.
fn read_config(
    path: &Path,
    dirs: &[PathBuf],
    walk: &mut Walk,
    out: &mut CfgScan,
    auto_executed: bool,
) {
    let key = normalise(path);
    let new_file = !walk.visited.contains(&key);
    if walk.chain.len() > MAX_DEPTH
        || walk.chain.contains(&key)
        || walk.reads >= MAX_READS
        || (new_file && walk.visited.len() >= MAX_FILES)
    {
        return;
    }
    walk.visited.insert(key.clone());
    walk.reads += 1;
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if size > MAX_FILE_BYTES || walk.parsed + size > MAX_PARSED_BYTES {
        return;
    }
    let Ok(bytes) = std::fs::read(path) else {
        return;
    };
    walk.parsed += bytes.len() as u64;
    // The game reads bytes, whatever their encoding: one that is no UTF-8 (an
    // accented letter in a player's name) becomes `\u{FFFD}`, and every line
    // still counts.
    let text = String::from_utf8_lossy(&bytes);
    if new_file {
        out.files_read += 1;
    }
    walk.chain.push(key.clone());

    for (index, raw) in text.lines().enumerate() {
        for (place, command) in commands_in(raw).into_iter().enumerate() {
            let words = console_words(&command);
            let Some(head) = words.first() else { continue };
            let head_lower = head.to_lowercase();

            // Ahead of the bind/alias skip: an old name in a bind matters
            // just the same, only later, when the key is pressed.
            for (old, new) in super::console_prefix::old_names_in(&command) {
                if new_file && out.renamed.len() < MAX_SETTINGS {
                    out.renamed.push(RenamedConsoleName {
                        old,
                        new,
                        file: path.to_path_buf(),
                        line: index + 1,
                    });
                }
            }

            if NOT_EXECUTED.contains(&head_lower.as_str()) {
                continue;
            }

            if head_lower == "exec" {
                if let Some(next) = words.get(1).and_then(|t| resolve_exec(dirs, t)) {
                    read_config(&next, dirs, walk, out, auto_executed);
                }
                continue;
            }

            // Every assignment is recorded, not just the ones the pipeline
            // reads, so an init command can be checked against whatever the
            // user actually has — most people's configs do not mention
            // `r_decals` at all, and the ones that surprise you are the ones
            // nobody thought to watch for.
            //
            // Exactly a name and one argument, split as the console splits
            // (a quoted `con_color "255 155 50"` is one value). No argument
            // is a command (`+mlook`, `stopsound`), and more than one is a
            // sub-command: `mirv_fov handleZoom enabled 1` appears in real
            // movie configs and sets no FOV. Known commands (`echo`) set
            // nothing either.
            let Some((cvar, value)) = assignment(&command) else {
                continue;
            };
            // A line read again always counts, at its new place.
            let origin = (key.clone(), index + 1, place);
            if !walk.lines.contains(&origin) {
                if walk.lines.len() >= MAX_SETTINGS {
                    continue;
                }
                walk.lines.insert(origin.clone());
            }
            out.settings.push(CvarSetting {
                cvar,
                value,
                file: path.to_path_buf(),
                line: index + 1,
                auto_executed,
            });
            walk.origins.push(origin);
            if walk.origins.len() >= 2 * MAX_SETTINGS {
                walk.keep_last_copies(out);
            }
        }
    }
    walk.chain.pop();
}

/// Split one config line into the commands the engine would run, in the
/// engine's order (#1960): `Cbuf_Execute` splits at `;` outside quotes with no
/// look at comments, and `COM_Parse` then ends a command at a `//` only where
/// a word would start ([`without_comment`]). So `// old; fps_max 60` runs
/// `fps_max 60`, `name a//b` sets `a//b`, and a command that is only a comment
/// is no command. Each command comes back trimmed, its comment cut off.
pub fn commands_in(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;

    for c in line.chars() {
        match c {
            '"' => {
                in_quotes = !in_quotes;
                current.push(c);
            }
            ';' if !in_quotes => {
                out.push(std::mem::take(&mut current));
            }
            _ => current.push(c),
        }
    }
    out.push(current);

    out.iter()
        .map(|s| without_comment(s).trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

pub(crate) fn unquote(token: &str) -> String {
    token.trim().trim_matches('"').to_string()
}

#[cfg(test)]
#[path = "cfg_scan_tests.rs"]
mod tests;
