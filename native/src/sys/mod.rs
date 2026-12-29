/// Studio analyses demos for the game's Highlights tab (#565).
#[cfg(windows)]
pub mod analysis_server;
/// Brings a game started through WMI to the front, as a child of Studio's
/// would come.
pub mod bring_forward;
/// A job object that ends the processes put in it when Studio exits (#1439).
pub mod child_job;
/// The checksum Google Drive keeps of a file, told without a download (#1331).
mod cloud_checksum;
/// Whether reading a file would download it from a cloud drive (#992).
pub mod cloud_file;
/// Releases the mouse a killed game left confined (#1095).
pub mod cursor_clip;
pub mod dialogs;
pub mod disk;
/// Whether an install's engine DLLs are builds goldsrc-hooks was checked
/// against, for the unsupported-build warning.
pub mod engine_build;
/// Whether two paths lead to the same file or folder (#1331).
pub mod file_identity;
/// A remove refused because another program has the file open (#2013).
pub mod file_in_use;
/// Moving a file without replacing one at the new name (#1553).
pub mod file_move;
/// Which files are there, asking a drive that is gone only once (#1964).
pub mod file_presence;
/// A file's version resource, read without loading it (#1492).
pub mod file_version;
/// The capture batch's folder links beside `hl.exe`, made without `cmd`
/// (#1846, #1915).
pub mod folder_link;
/// Every folder scan goes through this walker: it skips junctions and
/// symlinks and stops at a depth cap (#376).
pub mod folder_walk;
pub mod foreground_lock;
/// The game asks Studio, over the same pipe, for a protocol-48 copy of a
/// protocol-47 demo (#1549).
pub mod game_convert_requests;
/// Every cvar's value, asked from a running game over its cvars pipe (#478).
pub mod game_cvars;
/// The game tells Studio, over the same pipe, a demo it plays is damaged
/// (#1373).
pub mod game_damage_notices;
/// Opening a game's pipe only when that game serves it (#1959).
pub mod game_pipe;
pub mod game_remote;
/// The game asks Studio, over the same pipe, to review its demo (#1142).
pub mod game_review_requests;
/// Which hook DLL and build a running game has, against the file on disk
/// (#1143).
pub mod hook_build;
/// The game launches from a per-build copy of the hook DLL, so the file
/// Studio ships or a test build is never locked by it (#1146).
pub mod hook_copy;
/// The Half-Life installs on this PC and their engine builds (#931).
pub mod installs;
/// Whether Studio's job object ends its processes when it closes (#545).
pub mod job;
/// Directory junctions, made and unlinked through Win32 (#376).
#[cfg(windows)]
pub mod junction;
/// Which `hl.exe` a launch of Studio's started, by pid and start time
/// (#1213, #1627).
pub mod launched_game;
/// Starts the HLAE launcher outside a dev Studio's job and tracks it (#545).
pub mod launcher;
pub mod minimize;
/// The DLLs a running process has loaded: which hook DLL a game has (#725).
pub mod modules;
/// Whether two folders are one, by a file made in one and looked for in the other.
pub mod one_folder;
pub mod packet_limit;
pub mod pe;
pub mod process;
pub mod recycle_bin;
/// The primary screen's size, for a new install's capture resolution.
pub mod screen;
pub mod steam;
/// Whether a folder is on Google Drive's streaming drive (#1964).
pub mod streaming_drive;
/// Which Studio's pipe a game asks, so two Studios don't answer each other's
/// game (#1235).
#[cfg(windows)]
pub mod studio_pipe;
/// Which folder a `subst` drive letter stands for (#2274).
pub mod subst_drive;
/// Whether two paths are surely two files, before one is deleted (#844).
pub mod two_files;
/// Which volume a folder is on, by its serial number: another USB stick at
/// the same drive letter is another volume (#1553).
pub mod volume;
/// Another process's top-level windows: which it owns, which are visible.
#[cfg(windows)]
pub mod window_list;
/// "Keep free on the Windows drive" (#1430): what captures and renders leave
/// free on the drive Windows is installed on.
pub mod windows_drive;
/// Ends a launcher a cancelled WMI call starts late (#1243).
pub mod wmi_late_start;
/// Starts a process through WMI, outside every job of Studio's (#545).
pub mod wmi_launch;

/// `CREATE_NO_WINDOW`: a console program Studio runs opens no window of its
/// own (#2148).
#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;
