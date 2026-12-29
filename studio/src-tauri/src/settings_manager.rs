use crate::capture_manager::CustomCommandPayload;
use crate::settings_migrations::MIGRATIONS;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// A named set of Initial and Scheduled Commands (#442). Same shape as
/// `AppSettings`' two lists; the frontend (`command_profiles.js`) trims them
/// and drops blank rows before saving.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandProfile {
    pub name: String,
    #[serde(default)]
    pub init_commands: Vec<String>,
    #[serde(default)]
    pub custom_commands: Vec<CustomCommandPayload>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub hlae_path: String,
    pub hl_path: String,
    /// The game folder beside `hl.exe`, the `<mod>` in `-game <mod>` (#402).
    /// `dod` for a file written before it existed. Mirrored into
    /// `native::shared::paths::set_game_folder` on load and on every save,
    /// which is where every path and the launch line read it from.
    #[serde(default = "default_game_folder")]
    pub game_folder: String,
    pub ffmpeg_path: Option<String>,
    /// Override for `dodstudio_goldsrc_hooks.dll` (see `native::patch::PatcherConfig`'s
    /// field of the same name). Blank/absent means "use the bundled default
    /// beside this app's own install" -- see
    /// `native::shared::paths::default_goldsrc_hooks_dll_path`.
    ///
    /// The key keeps its original spelling although the DLL was renamed to
    /// `dodstudio_goldsrc_hooks.dll`: it is persisted in the user's settings file
    /// and never shown, so renaming it would silently discard an existing
    /// override (the one a dev build relies on) to change a string nobody
    /// reads.
    #[serde(default)]
    pub goldsrc_hooks_dll_path: Option<String>,
    /// The hook DLL's in-game Demos tab reads this and `demo_folder_history`
    /// out of settings.json for its Go to list (#779): keep the key names.
    pub pinned_folders: Vec<String>,
    /// Analyzer sidebar's "Recent" quick-links tier — most-recent-first,
    /// capped at 10, pushed whenever a folder selection yields a non-empty
    /// demo listing, and by + Add Folder's scans (#533). Mirrors dev's
    /// `settings.demo_folder_history`.
    #[serde(default)]
    pub demo_folder_history: Vec<String>,
    /// File → Open Recent (#935): project files opened or saved, newest
    /// first, at most 10 (`recent_projects.js` keeps the list).
    #[serde(default)]
    pub recent_projects: Vec<String>,
    /// Where a `.dem` opened with DoD Studio from Explorer goes (#528):
    /// `analyzer` (the Demo Analyzer) or `queue` (Studio's queue).
    #[serde(default = "default_dem_open_target")]
    pub dem_open_target: String,
    /// `.json` projects whose "switch to .dodstudio?" offer was answered
    /// "Keep as .json" (#528, `project_convert.js`): never offered again.
    #[serde(default)]
    pub kept_json_projects: Vec<String>,
    /// Gates the Demo Analyzer Explorer tree's per-subfolder "(N)" demo-count
    /// badge (Quick Links counts are always shown, matching dev — see
    /// docs/archive/tauri_parity_audit.md Area 1). Defaults to `false`, matching
    /// dev's own `AppSettings::default()`.
    #[serde(default)]
    pub scan_folders_for_demos: bool,
    /// Demo Analyzer Explorer sidebar's drag-to-resize width, in pixels.
    #[serde(default = "default_analyzer_explorer_width")]
    pub analyzer_explorer_width: i32,
    /// Capture Studio's draggable split (#47): the Master Demo Queue pane's share
    /// of the window width, in tenths of a percent. `None` = the default layout.
    #[serde(default)]
    pub capture_split_left_permille: Option<i32>,
    /// Demo Analyzer's draggable split (#47): the Demos panel's height in pixels.
    /// `None` = the default layout.
    #[serde(default)]
    pub analyzer_demos_height_px: Option<i32>,
    /// Overviews page's draggable side panels (#46): the Maps and Edit panels'
    /// widths in pixels. `None` = the default 250 px.
    #[serde(default)]
    pub overviews_maps_width_px: Option<i32>,
    #[serde(default)]
    pub overviews_edit_width_px: Option<i32>,
    /// Render tab's queue table and the Demo Auditor's results table: their
    /// draggable heights in pixels. `None` = the default, which follows the window.
    #[serde(default)]
    pub render_table_height_px: Option<i32>,
    #[serde(default)]
    pub auditor_table_height_px: Option<i32>,
    pub language: String,
    #[serde(default = "default_capture_fps")]
    pub capture_fps: i32,
    /// OBS mode's own capture rate — see `PatcherConfig::obs_capture_fps`'s
    /// doc comment for why this is a separate field rather than sharing
    /// `capture_fps` with frame-sequence/direct-to-video.
    #[serde(default = "default_obs_capture_fps")]
    pub obs_capture_fps: i32,
    /// AGR mode's own rate — see `PatcherConfig::agr_fps`. 0 means
    /// `native::patch::DEFAULT_AGR_FPS`, which is also what a file written
    /// before it existed gets. A setting, so 0 takes the current meaning: no
    /// capture has been recorded with it yet.
    #[serde(default)]
    pub agr_fps: i32,
    pub pre_roll_seconds: f32,
    pub post_roll_seconds: f32,
    #[serde(default = "default_resolution_width")]
    pub resolution_width: i32,
    #[serde(default = "default_resolution_height")]
    pub resolution_height: i32,
    /// Whether the pipeline sweeps the decal ring between clips.
    ///
    /// Distinct from `r_decals` in `init_commands`, which says how many decals
    /// the engine keeps. Off here means "capture as the engine would, bullet
    /// holes and all" — which `r_decals 0` cannot express, since that turns
    /// decals off entirely and changes how the capture looks.
    ///
    /// A fresh install starts with it off, capturing the walls as the stock
    /// game shows them (#1820). A settings file written before the field
    /// existed captured with the flush on, so it keeps it on.
    #[serde(default = "decal_flush_when_missing")]
    pub decal_flush: bool,
    /// Whether HLAE pipes frames to FFmpeg instead of writing a BMP sequence.
    #[serde(default)]
    pub ffmpeg_capture: bool,
    /// Codec id for direct-to-video capture. Stored as the string id rather
    /// than the enum so a settings file naming a codec this build does not
    /// know still loads — `CaptureCodec::from_str_id` falls back to the
    /// default instead of failing the whole file.
    #[serde(default = "default_capture_codec")]
    pub ffmpeg_capture_codec: String,
    /// How this batch records: `frame_sequence`, `direct_to_video`, `obs` or
    /// `agr`.
    ///
    /// Stored as the string id for the same reason the codec is — a settings
    /// file naming a mode this build does not know loads and degrades to the
    /// path that always works, rather than failing the whole file.
    ///
    /// A file written before this existed has no value here and only
    /// `ffmpeg_capture`; `PatcherConfig::normalise_capture_mode` promotes that,
    /// so an upgrade keeps whatever the user had selected.
    #[serde(default = "default_capture_mode")]
    pub capture_mode: String,
    /// obs-websocket host, when `capture_mode` is `obs`.
    #[serde(default = "default_obs_host")]
    pub obs_host: String,
    #[serde(default = "default_obs_port")]
    pub obs_port: u16,
    /// The user's obs-websocket password. Empty when OBS has authentication
    /// switched off. Never logged — see `ObsConfig::redacted`.
    #[serde(default)]
    pub obs_password: String,
    /// OBS mode's recording quality, `ObsRecordingQuality`'s id (#1060).
    /// Empty (an older settings file) is the default, `standard`.
    #[serde(default)]
    pub obs_recording_quality: String,
    /// Path to `obs64.exe`/`obs.exe`, for the "Launch OBS" button. Spawn-and-
    /// forget, same as `launch_standalone_game` — OBS is the user's own
    /// software, not ours to manage, so nothing here tracks its lifecycle.
    #[serde(default)]
    pub obs_exe_path: String,
    #[serde(default)]
    pub auto_clear_logs: bool,
    /// On by default: keeping the patched demos is Save Local Patched Copy's
    /// job, so these are only leftovers.
    #[serde(default = "default_auto_clear_temp_demos")]
    pub auto_clear_temp_demos: bool,
    /// Recorded seconds before the first kill and after the last one. 0 gave
    /// a clip that starts on the kill shot.
    #[serde(default = "default_record_start_lead")]
    pub record_start_lead: f32,
    #[serde(default = "default_record_stop_trail")]
    pub record_stop_trail: f32,
    #[serde(default = "default_initial_delay")]
    pub initial_delay: f32,
    #[serde(default = "default_fast_forward_speed")]
    pub fast_forward_speed: f32,
    /// Capture Output pool — required, no fallback (see capture_pane.js's
    /// refreshLaunchGuard/buildCapturePayload). Doubles as Render Studio's
    /// scan-input locations (see render_pane.js's initRenderUI call) — the
    /// two used to be separately-configured lists (`render_folders`) until
    /// that redundancy was found to leave any capture written to a drive
    /// only in this list invisible to Render Studio's scan.
    #[serde(default)]
    pub target_drives: Vec<String>,
    #[serde(default)]
    pub init_commands: Vec<String>,
    #[serde(default)]
    pub custom_commands: Vec<CustomCommandPayload>,
    /// Named sets of both command lists (#442), applied from Configuration >
    /// Commands. Applying one only fills the two lists above, so the commands
    /// are checked exactly like typed ones.
    #[serde(default)]
    pub command_profiles: Vec<CommandProfile>,
    /// The profile the lists were last applied from or saved to, so the
    /// "(edited)" mark survives a restart. Empty when there is none.
    #[serde(default)]
    pub command_profile_active: String,
    /// The user's changed copies of a built-in profile that were renamed at
    /// load (`builtin_profiles::separate_builtin_copies`), e.g. "Clean clips
    /// (mine)", until the Commands tab has said so once (#911). The frontend
    /// empties it when the notice is closed.
    #[serde(default)]
    pub builtin_profile_notice: Vec<String>,
    #[serde(default)]
    pub save_local_patched_copy: bool,
    /// `PatcherConfig::hook_runs_batch` (#434): Seek Between Clips, the
    /// default route. The setting stays as the switch back to patching.
    #[serde(default = "native::patch::types::default_hook_runs_batch")]
    pub hook_runs_batch: bool,
    /// Which one-time changes to saved values have run (`MIGRATIONS`), so a
    /// new default can reach a settings file that saved the old one.
    #[serde(default)]
    pub settings_migrations: u32,
    /// Migration 3 turned a used table's POV fallback from "Their own spray"
    /// into "No spray", and Studio hasn't said so yet
    /// (`players_tab::take_pov_own_spray_notice`). The frontend doesn't
    /// carry this field; `save_settings` keeps the loaded value.
    #[serde(default)]
    pub pov_own_spray_notice: bool,
    /// Migration 5's hints notice (#1819), kept on save as above.
    #[serde(default)]
    pub hints_follow_ah_notice: bool,
    /// `PatcherConfig::keep_game_behind`.
    #[serde(default = "default_keep_game_behind")]
    pub keep_game_behind: bool,
    #[serde(default = "default_render_codec")]
    pub render_codec: String,
    /// Raw FFmpeg args, only meaningful when `render_codec == "custom"`.
    #[serde(default)]
    pub render_custom_codec_args: String,
    #[serde(default = "default_render_fps")]
    pub render_fps: i32,
    #[serde(default = "default_render_max_concurrent")]
    pub render_max_concurrent: i32,
    /// Configuration > Render's "Resumable renders" (#1451), read as each
    /// render batch starts (`RenderConfig::resumable_renders`). On for a
    /// settings file from before it, as `resumable_renders_setting.js`.
    #[serde(default = "default_true")]
    pub render_resumable: bool,
    /// Named render setups (#108), applied from Configuration > Render
    /// Output. Each carries a codec, its custom args, source FPS and
    /// concurrency; the frontend owns the shape (`render_presets.js`).
    #[serde(default)]
    pub render_presets: Vec<serde_json::Value>,
    /// How many demos a scan parses at once (#246). Each worker holds a
    /// whole analysis, roughly 1.2 GB at peak; see `SCAN_CONCURRENCY`.
    #[serde(default = "default_scan_workers")]
    pub scan_workers: i32,
    /// JIT multi-drive export pool for Render Studio.
    #[serde(default)]
    pub render_export_dirs: Vec<String>,
    /// OS toast notification toggles (issue #98) — each stage independently
    /// switchable, not one global mute. The three that fire once per demo or
    /// per clip default off: a 40-clip batch was 40+ toasts.
    #[serde(default = "default_notify_patching")]
    pub notify_patching: bool,
    #[serde(default = "default_notify_demo_loading")]
    pub notify_demo_loading: bool,
    #[serde(default = "default_notify_between_clips")]
    pub notify_between_clips: bool,
    #[serde(default = "default_notify_captures_done")]
    pub notify_captures_done: bool,
    #[serde(default = "default_notify_renders_done")]
    pub notify_renders_done: bool,
    #[serde(default = "default_notify_error")]
    pub notify_error: bool,
    #[serde(default = "default_notify_updates")]
    pub notify_updates: bool,
    /// Which release channel `check_for_update` polls: `"stable"` (built from
    /// `main`) or `"experimental"` (built from `dev`, on-demand). See issue #133.
    #[serde(default = "default_update_channel")]
    pub update_channel: String,
    #[serde(default = "default_auto_check_updates")]
    pub auto_check_updates: bool,
    /// Whether Studio looks once a day for a newer HLAE (#1492). `None` in a
    /// file from before the setting: the Setup page then goes by
    /// `auto_check_updates`, so someone who turned Studio's own checks off
    /// isn't given a new one.
    #[serde(default)]
    pub auto_check_hlae: Option<bool>,
    /// "When a batch finishes" (#440): `true` queues and starts a Render
    /// Studio job for every take the batch verified, so each clip ends up as
    /// one video with audio in the export folder without a Render tab visit.
    /// On for a fresh install, so a first batch ends in videos, not only
    /// takes. Off for every settings file written before it existed, so an
    /// update never starts encoding on a PC that didn't before.
    #[serde(default)]
    pub finish_clips_after_batch: bool,
    /// The codec each capture mode's clips are finished with, as a
    /// `RenderCodec` string id, plus `"render_tab"` for "whatever Render
    /// Settings' own codec is". Strings for the same reason `render_codec` is
    /// one: a value this build does not know still loads.
    #[serde(default = "default_finish_codec_obs")]
    pub finish_codec_obs: String,
    #[serde(default = "default_finish_codec_render_tab")]
    pub finish_codec_video: String,
    #[serde(default = "default_finish_codec_render_tab")]
    pub finish_codec_frames: String,
    /// "After a clip is finished" (#644): `"keep"`, `"recycle"` (the Recycle
    /// Bin) or `"delete"` (for good). A string so a value this build does not
    /// know still loads, and reads as `"keep"`
    /// (`native::hlcr::take_cleanup::AfterFinish::from_setting`). Keep by
    /// default, and for every settings file written before it existed.
    #[serde(default = "default_take_after_finish")]
    pub take_after_finish: String,
    /// "Only when space is needed" (#644), read only with `"delete"`: takes
    /// stay until a capture or finish job is short of room.
    #[serde(default)]
    pub take_delete_only_when_space_needed: bool,
    /// "Render while capturing" (#861): each take renders as soon as the
    /// batch has recorded it, and a batch short of room holds between clips
    /// until renders free enough. Off by default: how much a render slows the
    /// capture depends on the machine.
    #[serde(default)]
    pub render_while_capturing: bool,
    /// How many of those renders run at once beside the capture, 1 to 4.
    /// One by default, and for every settings file written before it
    /// existed: more renders finish sooner but take more of the CPU from the
    /// game.
    #[serde(default = "default_renders_while_capturing")]
    pub renders_while_capturing: usize,
    /// Configuration > Destinations' "Keep free on the Windows drive" (#1430),
    /// in GB: captures and renders never write to the drive Windows is on
    /// when that would leave less free. 50 by default, and for every
    /// settings file written before it existed. Handed to `native` on load
    /// and on every save ([`apply_windows_drive_keep_free`]).
    #[serde(default = "default_windows_drive_keep_free_gb")]
    pub windows_drive_keep_free_gb: u64,
    /// Configuration > Timing's "Gaps between kills over N s" (#831): kept,
    /// or recorded sped up. Kept by default, and for every settings file
    /// written before it existed.
    #[serde(default)]
    pub kill_gaps: native::patch::types::KillGaps,
    /// How a highlight's clip name is built (#441), in the placeholder syntax
    /// of `studio/src/clip_name.js`. Configuration > Render Output.
    #[serde(default = "default_clip_name_template")]
    pub clip_name_template: String,
    /// The Demo Auditor's rename templates (#469), one per demo type, in the
    /// same syntax with `studio/src/demo_rename.js`'s placeholders.
    #[serde(default = "default_demo_rename_pov_template")]
    pub demo_rename_pov_template: String,
    #[serde(default = "default_demo_rename_hltv_template")]
    pub demo_rename_hltv_template: String,
    /// Lower-cases every new demo name, so a template needs no `:lower`
    /// on each placeholder.
    #[serde(default)]
    pub demo_rename_lowercase: bool,
    /// Demo Auditor > Duplicates' "Show demos backed up in archives" (#929,
    /// .zip, .7z and .rar): off by default, since a first scan of big
    /// archives decompresses the demos in them that a loose demo shares a
    /// size with.
    #[serde(default)]
    pub audit_look_in_zips: bool,
    /// "Skip setup for now" in the Setup window (#599): it stops opening by
    /// itself at launch. Finishing setup clears it, so a required path that
    /// goes missing later opens the window again.
    #[serde(default)]
    pub setup_dismissed: bool,
    /// This PC's id (#1085): a project keeps its folders under it, so a
    /// project opened on another PC uses that PC's. Made by the frontend
    /// (project_settings.js) the first time a PC has none, and kept in a
    /// file of its own too, which wins over this field (`pc_id.rs`, #1530).
    #[serde(default)]
    pub pc_id: String,
    /// This PC started with no settings file, or one that couldn't be read
    /// (#1820), so what older projects start
    /// from (`project_settings_snapshot.rs`) waits for the first of them to
    /// open: at the first starts Configuration holds a new install's
    /// defaults. The frontend doesn't carry it; `save_settings` does.
    #[serde(default)]
    pub snapshot_waits_for_project: bool,
    /// What Studio is used for, Setup's first question in the new look
    /// (`studio/src/setup_use.js`): "" until it is answered, which only a
    /// fresh install is. A file from before it reads as "capture": someone
    /// who already uses Studio is never asked. A string because Rust never
    /// reads it, and an answer a newer build adds still loads.
    #[serde(default = "setup_use_of_existing_install")]
    pub setup_use: String,
    /// Setup was finished, skipped or left in the new look, which then never
    /// opens it by itself again. `setup_dismissed` stays today's look's.
    #[serde(default)]
    pub setup_closed: bool,
    /// The one-time look at the pinned folders ran (#533): older builds
    /// pinned every folder + Add Folder scanned, and Studio lists them once
    /// so the user can unpin the ones they never chose.
    #[serde(default)]
    pub pinned_folders_reviewed: bool,
    /// "Include subfolders" beside + Add Folder (#531): a folder scan also
    /// reads its subfolders' demos. On by default, today's behaviour.
    #[serde(default = "default_scan_include_subfolders")]
    pub scan_include_subfolders: bool,
    /// "Show Test Demos" (#2135): folder scans also list the demos DoD
    /// Studio's own tests made ([`apply_show_test_demos`]).
    #[serde(default)]
    pub show_test_demos: bool,
    /// Configuration > Players (#428): the spray and crosshair each player
    /// gets in a demo, what everyone else gets, and whether the game uses it.
    /// Mirrored for the hook DLL by `players_tab::mirror_table` on load and
    /// on every save.
    #[serde(default)]
    pub players: native::player_overrides::PlayerTable,
    /// Configuration > Paths' install list (#931): the folders of installs
    /// "Hide from this list" took off it. Only the list reads it.
    #[serde(default)]
    pub hidden_installs: Vec<String>,
    /// The Highlights page's Review controls (#623, #661, #665), kept across
    /// restarts (`studio/src/review_settings.js`): which Review marks a
    /// review plays, the order, whether Yes also ticks the highlight for
    /// capture, and the fast-forward over long gaps.
    #[serde(default = "default_review_covers")]
    pub review_covers: String,
    #[serde(default = "default_review_order")]
    pub review_order: String,
    #[serde(default = "default_true")]
    pub review_tick_yes: bool,
    #[serde(default = "default_true")]
    pub review_fast_forward: bool,
    #[serde(default = "default_review_fast_forward_gap")]
    pub review_fast_forward_gap: i32,
    /// What Likely Keeps plays (`studio/src/likely_keeps.js`): the kinds
    /// ticked by id, the fewest kills the first of them takes, and the weapon
    /// the last one is for.
    #[serde(default = "default_review_likely_kinds")]
    pub review_likely_kinds: Vec<String>,
    #[serde(default = "default_review_likely_min_kills")]
    pub review_likely_min_kills: u32,
    #[serde(default = "default_review_likely_weapon")]
    pub review_likely_weapon: String,
    /// This PC's full-read rate in bytes per second, learned from its own
    /// scans (`studio/src/rescan_estimate.js`, #937); 0 until a scan has read
    /// a demo in full, and the rescan prompt then assumes 3 s per demo.
    #[serde(default)]
    pub scan_read_bytes_per_sec: f64,
    /// The folder each Browse button last picked from, keyed by the field's
    /// id in `studio/src/pick_path.js` (#936), so an empty field's dialog
    /// starts there instead of wherever any other picker last was.
    #[serde(default)]
    pub pick_folders: BTreeMap<String, String>,
    /// Where demos on Google Drive are copied to on this PC (#1993,
    /// `studio/src/local_copies.js`); empty until the first copy, when the
    /// game folder is suggested.
    #[serde(default)]
    pub local_copy_folder: String,
    /// The update Rescan Recent Sessions' start-up offer last ran for
    /// (`studio/src/rescan_recent.js`'s `offerStamp`, #938): the app version
    /// plus the highlight detection version. Empty until it has run once.
    #[serde(default)]
    pub rescan_offered_for: String,
    /// The unfinished new look (`studio/src/new_ui_switch.js`). Only a debug
    /// build or one made on this PC draws it; any other keeps the value.
    #[serde(default)]
    pub new_ui: bool,
    /// The file as loaded, so a save keeps what this build can't read: a
    /// newer build's fields and values (#1580, `settings_keep.rs`). Never
    /// sent to the frontend; `save_settings` carries the loaded one over.
    #[serde(skip)]
    pub kept: crate::settings_keep::KeptFields,
}

fn default_true() -> bool {
    true
}
fn default_review_covers() -> String {
    "all".to_string()
}
fn default_review_order() -> String {
    "time".to_string()
}
/// Keep in step with `index.html`'s `#review-fast-forward-gap`.
fn default_review_fast_forward_gap() -> i32 {
    8
}

/// The next three keep in step with `studio/src/likely_keeps.js`'s `DEFAULT_LIKELY`.
fn default_review_likely_kinds() -> Vec<String> {
    ["kills", "melee", "noscope"].map(String::from).to_vec()
}
fn default_review_likely_min_kills() -> u32 {
    3
}
fn default_review_likely_weapon() -> String {
    "BAR".to_string()
}

fn default_game_folder() -> String {
    native::shared::paths::DEFAULT_GAME_FOLDER.to_string()
}
/// 1920x1080 when the primary screen holds it, else 1280x720
/// (`native::sys::screen`). Only a new install or a file missing the field
/// gets it; a saved size is never changed. Read once, so the two halves agree.
fn default_resolution() -> (i32, i32) {
    static SIZE: std::sync::OnceLock<(i32, i32)> = std::sync::OnceLock::new();
    *SIZE.get_or_init(|| {
        native::sys::screen::default_capture_resolution(native::sys::screen::primary_screen_size())
    })
}
fn default_resolution_width() -> i32 {
    default_resolution().0
}
fn default_obs_capture_fps() -> i32 {
    120
}
fn default_resolution_height() -> i32 {
    default_resolution().1
}
fn default_initial_delay() -> f32 {
    3.0
}
fn default_fast_forward_speed() -> f32 {
    0.05
}
/// A fresh install's codec. A saved `"prores"` is HQ and stays HQ; only a
/// settings file without the field gets 422.
fn default_render_codec() -> String {
    "prores_422".to_string()
}
fn default_render_fps() -> i32 {
    300
}
fn default_render_max_concurrent() -> i32 {
    2
}
fn default_scan_workers() -> i32 {
    crate::scan_manager::SCAN_CONCURRENCY as i32
}
fn default_analyzer_explorer_width() -> i32 {
    260
}
fn decal_flush_when_missing() -> bool {
    true
}
fn default_capture_codec() -> String {
    native::patch::CaptureCodec::default()
        .to_str_id()
        .to_string()
}
fn default_capture_mode() -> String {
    native::patch::CaptureMode::default()
        .to_str_id()
        .to_string()
}
/// 120 rather than 300: 1280x720 frames at 300 fps are ~50 GB per minute of
/// clip and more than a SATA SSD writes.
fn default_capture_fps() -> i32 {
    120
}
fn default_auto_clear_temp_demos() -> bool {
    true
}
fn default_record_start_lead() -> f32 {
    5.0
}
fn default_record_stop_trail() -> f32 {
    5.0
}
fn default_obs_host() -> String {
    "127.0.0.1".to_string()
}
fn default_obs_port() -> u16 {
    4455
}
fn default_notify_patching() -> bool {
    false
}
fn default_notify_demo_loading() -> bool {
    false
}
fn default_notify_between_clips() -> bool {
    false
}
fn default_notify_captures_done() -> bool {
    true
}
fn default_notify_renders_done() -> bool {
    true
}
fn default_notify_error() -> bool {
    true
}
fn default_notify_updates() -> bool {
    true
}
fn default_update_channel() -> String {
    "stable".to_string()
}
/// Keep in step with `DEFAULT_TEMPLATE` in `studio/src/clip_name.js`.
fn default_clip_name_template() -> String {
    "{map}_{name}_{kills}k_{weapons}_{time}".to_string()
}
/// Keep in step with `DEFAULT_POV_TEMPLATE` in `studio/src/demo_rename.js`.
fn default_demo_rename_pov_template() -> String {
    "{name}_{kills}k_v_{opponent}_{map}".to_string()
}
/// Keep in step with `DEFAULT_HLTV_TEMPLATE` in `studio/src/demo_rename.js`.
fn default_demo_rename_hltv_template() -> String {
    "{allies}_v_{axis}_{map}_{date}".to_string()
}
fn default_auto_check_updates() -> bool {
    true
}
fn default_scan_include_subfolders() -> bool {
    true
}
pub(crate) fn default_keep_game_behind() -> bool {
    true
}
/// An OBS take already is a finished file with its audio in it, so the
/// default finish is a plain copy (`RenderCodec::SourceCopy`).
fn default_finish_codec_obs() -> String {
    "source_copy".to_string()
}
fn default_finish_codec_render_tab() -> String {
    "render_tab".to_string()
}
fn default_take_after_finish() -> String {
    "keep".to_string()
}
fn default_renders_while_capturing() -> usize {
    1
}
fn default_windows_drive_keep_free_gb() -> u64 {
    native::sys::windows_drive::DEFAULT_KEEP_FREE_GB
}
pub(crate) fn setup_use_of_existing_install() -> String {
    "capture".to_string()
}

fn default_dem_open_target() -> String {
    "analyzer".to_string()
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            hlae_path: String::new(),
            hl_path: String::new(),
            game_folder: default_game_folder(),
            ffmpeg_path: None,
            goldsrc_hooks_dll_path: None,
            pinned_folders: Vec::new(),
            demo_folder_history: Vec::new(),
            recent_projects: Vec::new(),
            dem_open_target: default_dem_open_target(),
            kept_json_projects: Vec::new(),
            scan_folders_for_demos: false,
            analyzer_explorer_width: default_analyzer_explorer_width(),
            capture_split_left_permille: None,
            analyzer_demos_height_px: None,
            overviews_maps_width_px: None,
            overviews_edit_width_px: None,
            render_table_height_px: None,
            auditor_table_height_px: None,
            language: "en".to_string(),
            capture_fps: default_capture_fps(),
            obs_capture_fps: default_obs_capture_fps(),
            agr_fps: 0,
            pre_roll_seconds: 5.0,
            post_roll_seconds: 1.0,
            resolution_width: default_resolution_width(),
            resolution_height: default_resolution_height(),
            // Off on a fresh install (#1820): see the field.
            decal_flush: false,
            ffmpeg_capture: false,
            ffmpeg_capture_codec: default_capture_codec(),
            capture_mode: default_capture_mode(),
            obs_host: default_obs_host(),
            obs_port: default_obs_port(),
            obs_password: String::new(),
            obs_recording_quality: String::new(),
            obs_exe_path: String::new(),
            auto_clear_logs: false,
            auto_clear_temp_demos: default_auto_clear_temp_demos(),
            record_start_lead: default_record_start_lead(),
            record_stop_trail: default_record_stop_trail(),
            initial_delay: default_initial_delay(),
            fast_forward_speed: default_fast_forward_speed(),
            target_drives: Vec::new(),
            // Empty, so a fresh install plays demos as the stock game does
            // (#1820, docs/hook_setting_rules.md "Stock look by default"). `Default` stands in
            // only when there is no settings file Studio can read (or for a
            // saved value that no longer parses), so a saved list, the
            // `r_decals 256` and `mirv_fov 90` older installs started with
            // included, is never touched. With neither line the game's
            // configs and the engine's own values stand, and the pipeline
            // reads them in that order (`decal_ring::ring_limit`,
            // `capture_fov::capture_fov_resolved`).
            init_commands: Vec::new(),
            custom_commands: Vec::new(),
            command_profiles: Vec::new(),
            command_profile_active: String::new(),
            builtin_profile_notice: Vec::new(),
            save_local_patched_copy: false,
            hook_runs_batch: native::patch::types::default_hook_runs_batch(),
            settings_migrations: MIGRATIONS,
            pov_own_spray_notice: false,
            hints_follow_ah_notice: false,
            keep_game_behind: default_keep_game_behind(),
            render_codec: default_render_codec(),
            render_custom_codec_args: String::new(),
            render_fps: default_render_fps(),
            render_max_concurrent: default_render_max_concurrent(),
            render_resumable: true,
            render_presets: Vec::new(),
            scan_workers: default_scan_workers(),
            render_export_dirs: Vec::new(),
            notify_patching: default_notify_patching(),
            notify_demo_loading: default_notify_demo_loading(),
            notify_between_clips: default_notify_between_clips(),
            notify_captures_done: default_notify_captures_done(),
            notify_renders_done: default_notify_renders_done(),
            notify_error: default_notify_error(),
            notify_updates: default_notify_updates(),
            update_channel: default_update_channel(),
            auto_check_updates: default_auto_check_updates(),
            auto_check_hlae: None,
            // On for a fresh install only: see the field.
            finish_clips_after_batch: true,
            finish_codec_obs: default_finish_codec_obs(),
            finish_codec_video: default_finish_codec_render_tab(),
            finish_codec_frames: default_finish_codec_render_tab(),
            take_after_finish: default_take_after_finish(),
            take_delete_only_when_space_needed: false,
            render_while_capturing: false,
            renders_while_capturing: default_renders_while_capturing(),
            windows_drive_keep_free_gb: default_windows_drive_keep_free_gb(),
            kill_gaps: native::patch::types::KillGaps::default(),
            clip_name_template: default_clip_name_template(),
            demo_rename_pov_template: default_demo_rename_pov_template(),
            demo_rename_hltv_template: default_demo_rename_hltv_template(),
            demo_rename_lowercase: false,
            audit_look_in_zips: false,
            setup_dismissed: false,
            pc_id: String::new(),
            snapshot_waits_for_project: false,
            setup_use: String::new(),
            setup_closed: false,
            pinned_folders_reviewed: false,
            scan_include_subfolders: default_scan_include_subfolders(),
            show_test_demos: false,
            players: native::player_overrides::PlayerTable::default(),
            hidden_installs: Vec::new(),
            review_covers: default_review_covers(),
            review_order: default_review_order(),
            review_tick_yes: true,
            review_fast_forward: true,
            review_fast_forward_gap: default_review_fast_forward_gap(),
            review_likely_kinds: default_review_likely_kinds(),
            review_likely_min_kills: default_review_likely_min_kills(),
            review_likely_weapon: default_review_likely_weapon(),
            scan_read_bytes_per_sec: 0.0,
            pick_folders: BTreeMap::new(),
            local_copy_folder: String::new(),
            rescan_offered_for: String::new(),
            new_ui: false,
            kept: crate::settings_keep::KeptFields::default(),
        }
    }
}

pub fn settings_path() -> PathBuf {
    // One implementation of "where this app's %APPDATA% folder is", shared with
    // the activity log. It used to be spelled out again here, which is how the
    // two could have disagreed after #257 renamed the folder.
    native::shared::paths::get_appdata_dir().join("settings.json")
}

/// Whether the settings file says the one-time look at the pinned folders
/// (#533) has run. An installed Studio and a dev one open at once share the
/// file, and each saves its whole copy: one that loaded the file before the
/// look was answered in the other wrote `false` back, and the look came up
/// again at the next start (after each update). Once it has run in either,
/// a save keeps it run.
pub fn pinned_review_done_on_disk() -> bool {
    pinned_review_done_in(&fs::read_to_string(settings_path()).unwrap_or_default())
}

fn pinned_review_done_in(text: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(text)
        .is_ok_and(|v| v["pinned_folders_reviewed"] == true)
}

impl AppSettings {
    pub fn load_or_default() -> Self {
        let path = settings_path();
        use crate::settings_load::{Loaded, fresh_after_unreadable, read_file};
        let mut settings = match read_file(&path) {
            Loaded::Missing => return crate::settings_load::fresh_install(),
            Loaded::Unreadable(line) => {
                native::log_markdown(&line);
                return fresh_after_unreadable();
            }
            Loaded::Read(settings) => *settings,
        };
        let unread = settings.kept.unread_paths();
        if !unread.is_empty() {
            native::log_markdown(&crate::messages::settings::values_kept_unread(&unread));
        }
        if settings.migrate_and_log(native::log_markdown) {
            // Saved at once, so the file on disk matches what Studio
            // shows, and a one-time change is only ever said once. A
            // failed save runs it again next start, which is harmless.
            let _ = settings.save();
        }
        settings
    }

    pub fn save(&mut self) -> Result<(), String> {
        self.save_to(&settings_path(), &crate::settings_backup::this_version())
    }

    /// Writes the file at `path` as `version`, whole (temp file and rename),
    /// with what the load kept that this build can't read (#1580), and the
    /// copies beside it (`settings_backup.rs`). What was written becomes
    /// what later saves keep from.
    pub(crate) fn save_to(&mut self, path: &std::path::Path, version: &str) -> Result<(), String> {
        use crate::messages::settings as msg;
        use crate::settings_backup as backup;
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let on_disk = fs::read(path).unwrap_or_default();
        let text = std::str::from_utf8(&on_disk).unwrap_or_default();
        let mut out = crate::settings_keep::to_value(self, text)
            .map_err(crate::messages::failed_to_serialize_settings)?;
        backup::stamp(&mut out, version);
        let json = serde_json::to_string_pretty(&out)
            .map_err(crate::messages::failed_to_serialize_settings)?;
        // A failed copy is logged and the save goes ahead: losing the copy
        // is better than losing the change.
        let set_aside = backup::set_aside_if_dropped(path, &on_disk, version);
        if let Err(e) = &set_aside {
            native::log_markdown(&msg::backup_failed(e));
        }
        if let Err(e) = backup::before_save(path, &on_disk) {
            native::log_markdown(&msg::backup_failed(e));
        }
        crate::file_replace::replace_file(path, &json)?;
        // A copy that couldn't be set aside is the full one: this save
        // leaves it as it is.
        if set_aside.is_ok()
            && let Err(e) = backup::after_save(path, &json, version)
        {
            native::log_markdown(&msg::backup_failed(e));
        }
        self.kept.saved(&out);
        Ok(())
    }
}

pub struct SettingsManager {
    pub inner: Arc<Mutex<AppSettings>>,
}

impl SettingsManager {
    pub fn new() -> Self {
        let mut settings = AppSettings::load_or_default();
        settings.pc_id =
            crate::pc_id::keep_in(&native::shared::paths::get_appdata_dir(), &settings.pc_id);
        apply_game_folder(&settings);
        apply_windows_drive_keep_free(&settings);
        apply_show_test_demos(&settings);
        // At start too, so the hook's copy follows a settings.json edited or
        // restored while Studio was closed.
        crate::players_tab::mirror_table(&settings);
        Self {
            inner: Arc::new(Mutex::new(settings)),
        }
    }
}

/// Hands the Game folder setting to `native` (#402). A file someone edited
/// by hand to an unusable name falls back to `dod` and says so, rather than
/// launching the game at a folder Studio cannot name.
pub fn apply_game_folder(settings: &AppSettings) {
    if let Err(e) = native::shared::paths::set_game_folder(&settings.game_folder) {
        native::log_markdown(&crate::messages::settings::game_folder_fell_back(
            e,
            native::shared::paths::DEFAULT_GAME_FOLDER,
        ));
        let _ = native::shared::paths::set_game_folder("");
    }
}

/// Hands "Keep free on the Windows drive" to `native` (#1430), where every
/// capture and render drive choice reads it, so a change reaches a running
/// batch's next clip or render. Logged only when it changes.
pub fn apply_windows_drive_keep_free(settings: &AppSettings) {
    let gb = settings.windows_drive_keep_free_gb;
    let before = native::sys::windows_drive::keep_free_bytes();
    native::sys::windows_drive::set_keep_free_gb(gb);
    if native::sys::windows_drive::keep_free_bytes() != before {
        native::log_markdown(&crate::messages::settings::windows_drive_keep_free(
            native::sys::windows_drive::keep_free_bytes(),
        ));
    }
}

/// Hands "Show Test Demos" to the folder scans (#2135), on load and on every
/// save. Logged only when it changes.
pub fn apply_show_test_demos(settings: &AppSettings) {
    use hl_demo_auditor::test_demos;
    let before = test_demos::shown();
    test_demos::set_shown(settings.show_test_demos);
    if settings.show_test_demos != before {
        native::log_markdown(native::messages::test_demos::shown_turned(
            settings.show_test_demos,
        ));
    }
}

/// The folders beside `hl.exe` that the Game folder setting can name: those
/// holding a `liblist.gam` (#402). Empty when `game_path` has no folder or
/// it can't be read.
#[tauri::command]
pub async fn list_game_folders(game_path: String) -> Result<Vec<String>, String> {
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        Ok(std::path::Path::new(&game_path)
            .parent()
            .map(native::shared::paths::list_game_folders)
            .unwrap_or_default())
    }))
    .await
}

/// Whether the game folder `folder` beside `hl.exe` lacks the
/// `resource\<folder>_<language>.txt` its in-game text needs, in the language
/// Steam runs in (#925); `None` when it has it, or it is `dod`.
#[tauri::command]
pub async fn game_folder_language_file(
    game_path: String,
    folder: String,
) -> Result<Option<native::shared::paths::MissingLanguageFile>, String> {
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let language = native::sys::steam::steam_language().unwrap_or_else(|| "english".into());
        Ok(std::path::Path::new(&game_path).parent().and_then(|root| {
            native::shared::paths::missing_language_file(root, &folder, &language)
        }))
    }))
    .await
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
#[path = "settings_manager_tests.rs"]
mod tests;
