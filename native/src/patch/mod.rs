// patch/mod.rs
// Demo rewriting: scanning a demo for highlights, building the batch that
// records them, and patching frames into the copies it plays. Decal flushing
// is `decals`, the game's configs `game_config`, map files `maps` (#604).

// Engine & Memory Limits

/// The width of a Type-3 `ConsoleCommand` frame's `char command[64]` field.
///
/// This is a **demo file format** property, not an engine one, so it cannot be
/// raised: `dem-patch`'s `parse_console_command` reads exactly 64 bytes, and a
/// longer string would run into the next frame. GoldSrc's own command buffer is
/// 16,384 bytes (`Cbuf_Init`, `hw.dll+0x272b0`) and imposes nothing here — see
/// `docs/goldsrc_hw_dll_survey.md` §3.1. A command too long for one frame has to
/// be staggered across several ticks.
pub const MAX_CONSOLE_CMD_LEN: usize = 64;
/// The longest command that still leaves room for the field's NUL terminator.
pub const MAX_CONSOLE_CMD_SAFE_LEN: usize = 63;

pub const MAX_DIRECTOR_STUFFTEXT_LEN: usize = 253;
pub const IO_BUFFER_CAPACITY: usize = 262_144;
pub const MAX_PAYLOAD_LIMIT_BYTES: usize = 2_097_152;

// Binary Frame & Header Sizes
pub const DEMO_HEADER_SIZE: usize = 544;
pub const DIRECTORY_OFFSET_POS: usize = 540;
pub const FRAME_HEADER_SIZE: usize = 9;
pub const NETMSG_INFO_SIZE: usize = 464;
pub const NETWORK_HEADER_ALIGNMENT: usize = 468;
pub const DIR_ENTRY_SIZE: usize = 92;
/// The most directory entries the patcher reads: a real demo has two or three,
/// so a count past this is garbage, and reading it entry by entry would spin
/// the batch's preparation for minutes (#2148). The parser's own limit, as the
/// count's `i32` on disk; `demo_split`'s quick walk refuses the same.
pub const MAX_DIR_ENTRIES: i32 = dem::demo_parser::MAX_DIRECTORY_ENTRIES as i32;
pub const SCANNER_SECTION_BOUNDARY: u8 = 5;

// Frame Type Payload Sizes
pub const CMD_FRAME_SIZE: usize = 64;
pub const CLIENT_DATA_FRAME_SIZE: usize = 32;
pub const EVENT_FRAME_SIZE: usize = 84;

// Command Injection Logic
pub const MAX_ECHO_CHUNK_SIZE: usize = 55;
/// How long the primer demo plays before `playdemo dodstudio_chain_01`. Only a
/// batch launched without the hook DLL has a primer (#365).
pub const PRIMER_DELAY_TICKS: i32 = 500;

pub const BREADCRUMB_INTERVAL_TICKS: i32 = 5000;
/// How far apart breadcrumbs are inside a clip, in demo time by the demo's
/// average frame rate. A game that writes frames plays far slower than real
/// time, and this is how the capture loop knows it from one that stopped.
pub const CLIP_BREADCRUMB_SECS: f32 = 0.5;

pub mod types;

/// A seeking batch in the game that is already open (#725).
pub mod batch_reuse;
pub mod builder;
/// The capture folders a batch can record to (#2446).
pub mod capture_folders;
pub mod copy_cache;
/// Which demo a copy the game plays was made from.
pub mod copy_origin;
pub mod damaged_playable;
pub mod engine;
pub mod entity_counts;
pub mod entity_trim;
pub mod game_dir;
pub mod handed_demos;
pub mod highlevel;
pub mod launch_settings;
pub mod le_bytes;
pub mod map_text;
pub mod prepared_demos;
pub mod protocol47;
pub mod protocol47_files;
pub mod protocol48_copies;
pub mod runtime_batch;
pub mod scanner;
pub mod seek_route;
pub mod settled_demo;
pub mod sound_mute;
pub mod source_copies;
pub mod trimmed_copies;
pub mod viewdemo_clock;
pub mod viewdemo_refresh;
pub mod watch_batch;
pub mod zero_tail_copies;

// ── Re-export wall ────────────────────────────────────────────────────────────
// All items below were previously at the top level of patch.rs.
// Every existing `native::patch::*` call site resolves here unchanged.

pub use types::{
    CaptureBlock, CaptureCodec, CaptureMode, CaptureStreak, CommandRelation, CustomCommand,
    DEFAULT_AGR_FPS, DriveHeadroom, HighlightRules, HighlightStatus, MAX_PAYLOAD_SIZE, ObsConfig,
    ObsRecordingQuality, PatchJob, PatchOptions, PatcherConfig,
};

pub use types::{CaptureWorker, PatchEvent};

pub use highlevel::patch_demo_highlights;

pub use sound_mute::{MapSounds, MuteSelection, MuteStats, map_sounds, mute_sounds};

pub use map_text::{MapText, TextSelection, TextStats, hide_map_text, map_text};

pub use engine::{PatchStage, StreamPatcher};

pub use builder::{
    SignalFolder, TakeLinksGuard, WorkspaceGuard, batch_capture_links, build_batch_queue,
    build_watch_queue, clear_signal_folder, estimate_batch_capture_blocks, playdemo_safe_stem,
    remove_signal_folder, spawn_patch_batch, unlink_batch_link,
};

pub use scanner::{
    SourceWouldBeOverwritten, check_sources_not_overwritten, check_sources_unchanged, is_hltv_demo,
    is_hltv_head, rows_to_show, scan_demo_for_highlights, scan_demo_for_highlights_with_analysis,
};
