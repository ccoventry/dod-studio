pub fn calculate_raw_sequence_bytes(w: i32, h: i32, fps: i32, duration_secs: f32) -> u64 {
    (w * h * 3) as u64 * (fps as u64) * (duration_secs as f64).ceil() as u64
}

/// Bytes per pixel a lossless direct-to-video take (Ut Video, FFV1, x264
/// lossless) is billed at: two thirds of the raw frame's 3 (#1096). Measured
/// 2026-10-28 on three real Ut Video captures (two clips, 2560x1440 at
/// 300 fps): 1.18 and 1.66 bytes a pixel, so this is ~20% over the larger.
/// FFV1 is smaller than Ut Video on the same frames and x264 lossless is
/// about the size of FFV1: 681 MB against 705 (1.29 and 1.34 bytes a pixel)
/// on the 600-frame 1280x720 capture in `docs/direct_to_video_capture.md`, and
/// larger than both on noisy test frames (#1681). Real captures stay under
/// this bound; synthetic noise goes past it with every codec (2.1 to 2.6
/// bytes a pixel), so the bound is for real footage only.
pub const LOSSLESS_VIDEO_BYTES_PER_PIXEL: u64 = 2;

/// What a lossless direct-to-video take of `duration_secs` is expected to
/// need on disk: an upper bound, see [`LOSSLESS_VIDEO_BYTES_PER_PIXEL`].
pub fn calculate_lossless_video_bytes(w: i32, h: i32, fps: i32, duration_secs: f32) -> u64 {
    (w.max(0) as u64 * h.max(0) as u64 * LOSSLESS_VIDEO_BYTES_PER_PIXEL)
        * (fps.max(0) as u64)
        * (duration_secs as f64).ceil() as u64
}

/// What an OBS take is billed at, in MB (10^6 bytes) per minute, for each
/// OBS Quality setting (#1096): the largest take measured in #1060 at
/// 2560x1440 and 120 fps (`docs/obs_alternate_capture.md`, "Encoder and
/// quality") plus ~20% margin, so it stays an upper bound. The measured
/// ranges were Small 1,590-1,900, Standard 2,770-3,170, High 4,170-4,740,
/// Max 5,030-5,720 and OBS's own 2,880-3,340. Mirrored in
/// `capture_estimate.js`'s `OBS_MB_PER_MINUTE`.
pub fn obs_mb_per_minute(quality: crate::patch::ObsRecordingQuality) -> u64 {
    use crate::patch::ObsRecordingQuality as Q;
    match quality {
        Q::Small => 2_300,
        Q::Standard => 3_800,
        Q::High => 5_700,
        Q::Max => 6_900,
        Q::ObsSimple => 4_000,
    }
}

/// What an OBS take of `duration_secs` is expected to need on disk: an
/// upper bound. The rates above were measured at 2560x1440 and 120 fps; a
/// bigger picture or a faster capture scales them up, a smaller or slower
/// one does not scale them down (file size falls slower than the pixel or
/// frame count, so shrinking it would risk an under-count).
pub fn calculate_obs_bytes(
    quality: crate::patch::ObsRecordingQuality,
    w: i32,
    h: i32,
    obs_fps: i32,
    duration_secs: f32,
) -> u64 {
    let pixels = w.max(0) as f64 * h.max(0) as f64 / (2560.0 * 1440.0);
    let rate = obs_fps.max(0) as f64 / 120.0;
    let per_second = obs_mb_per_minute(quality) as f64 * 1_000_000.0 / 60.0;
    (per_second * pixels.max(1.0) * rate.max(1.0) * (duration_secs as f64).ceil()).ceil() as u64
}

/// Bytes one recorded `mirv_agr` frame costs, rounded up. Measured on #403's
/// test take: 7.3 MB for 32.6 s at 30 fps is ~7.5 KB a frame. It grows with
/// how many models are on screen, so this is a planning figure, not a bound.
pub const AGR_BYTES_PER_FRAME: u64 = 8 * 1024;

/// What an AGR take of `duration_secs` at `fps` is expected to need on disk.
pub fn calculate_agr_bytes(fps: i32, duration_secs: f32) -> u64 {
    AGR_BYTES_PER_FRAME * fps.max(1) as u64 * (duration_secs as f64).ceil() as u64
}

/// Minimum free space a capture drive must retain, shared by
/// `patch::builder::build_batch_queue`'s AOT allocation (the only place that
/// decides whether a drive has room) and `capture_engine`'s pre-launch
/// re-validation of that same decision — previously two independent 15 GiB
/// literals that could silently drift apart.
pub const MIN_DRIVE_HEADROOM_BYTES: u64 = 15 * 1024 * 1024 * 1024;

/// The volume a path is on, lowercased: its `\\?\volume{guid}\` name when
/// Windows can tell, so a disk mounted as a folder inside another drive
/// (`D:\Captures`) keys apart from `D:` itself (#1041); else the drive
/// (`c:`) or share (`\\server\share`). `None` for a path with no prefix.
/// A `subst` drive has the key of the folder it stands for (#2274).
/// Folders with the same key share one drive's free space, so planners budget
/// per key, not per folder (#774).
pub fn volume_key(path: &std::path::Path) -> Option<String> {
    let behind = super::subst_drive::path_behind(path);
    let path = behind.as_deref().unwrap_or(path);
    let std::path::Component::Prefix(prefix) = path.components().next()? else {
        return None;
    };
    #[cfg(windows)]
    if on_a_drive_letter(path)
        && let Some(name) = win_volume::volume_name(path)
    {
        return Some(name.to_lowercase());
    }
    Some(prefix.as_os_str().to_string_lossy().to_lowercase())
}

/// Whether `path` starts with a drive letter (`C:`, `\\?\C:`), the only
/// paths Windows is asked which volume they are on: asking about a share
/// that's offline waits on the network.
#[cfg(windows)]
fn on_a_drive_letter(path: &std::path::Path) -> bool {
    matches!(
        path.components().next(),
        Some(std::path::Component::Prefix(prefix)) if matches!(
            prefix.kind(),
            std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)
        )
    )
}

/// `GetVolumePathNameW` (the mount point a path is under, its nearest
/// existing folder deciding) then `GetVolumeNameForVolumeMountPointW`.
/// `None` for a drive that isn't there.
#[cfg(windows)]
mod win_volume {
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetVolumePathNameW(file_name: *const u16, volume_path: *mut u16, len: u32) -> i32;
        fn GetVolumeNameForVolumeMountPointW(
            mount_point: *const u16,
            volume_name: *mut u16,
            len: u32,
        ) -> i32;
    }

    /// The mount point `path` is under (`GetVolumePathNameW`, a drive's
    /// root or the folder a disk is mounted at), nul-terminated. Windows
    /// follows a junction on the way, so a folder behind one is under the
    /// mount of the drive the junction points at (#2056).
    fn volume_path(path: &std::path::Path) -> Option<Vec<u16>> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut mount = vec![0u16; wide.len().max(4) + 1];
        if unsafe { GetVolumePathNameW(wide.as_ptr(), mount.as_mut_ptr(), mount.len() as u32) } == 0
        {
            return None;
        }
        Some(mount)
    }

    /// The folder `path`'s volume is mounted at: `C:\`, or `D:\Captures\`
    /// for a disk mounted in a folder. Windows names the mount folder from
    /// what is written on the drive holding it, so it answers for a disk
    /// that has gone too. `None` when Windows can't tell.
    pub fn mount_folder(path: &std::path::Path) -> Option<std::path::PathBuf> {
        use std::os::windows::ffi::OsStringExt;
        let mount = volume_path(path)?;
        let len = mount.iter().position(|&c| c == 0).unwrap_or(mount.len());
        Some(std::ffi::OsString::from_wide(&mount[..len]).into())
    }

    pub fn volume_name(path: &std::path::Path) -> Option<String> {
        let mount = volume_path(path)?;
        // A volume name is `\\?\Volume{GUID}\`: 49 characters and the nul.
        let mut name = [0u16; 64];
        if unsafe {
            GetVolumeNameForVolumeMountPointW(mount.as_ptr(), name.as_mut_ptr(), name.len() as u32)
        } == 0
        {
            return None;
        }
        let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        Some(String::from_utf16_lossy(&name[..len]))
    }
}

/// Groups `dirs` by volume: returns the index of each dir's budget and one
/// starting budget per volume, from `free_of` (the smallest answer among the
/// volume's dirs). A dir with no volume key gets a budget of its own. A
/// volume whose free space is unknown (`None`) gets an unbounded budget
/// (`u64::MAX`), so the planner treats it as having room, as it always has.
pub fn group_by_volume(
    dirs: &[std::path::PathBuf],
    mut free_of: impl FnMut(&std::path::Path) -> Option<u64>,
) -> (Vec<usize>, Vec<u64>) {
    let mut budget_of_dir = Vec::with_capacity(dirs.len());
    let mut budgets: Vec<u64> = Vec::new();
    let mut keys: Vec<Option<String>> = Vec::new();
    for dir in dirs {
        let key = volume_key(dir);
        let free = free_of(dir).unwrap_or(u64::MAX);
        let existing = key
            .is_some()
            .then(|| keys.iter().position(|k| *k == key))
            .flatten();
        match existing {
            Some(i) => {
                budgets[i] = budgets[i].min(free);
                budget_of_dir.push(i);
            }
            None => {
                budget_of_dir.push(budgets.len());
                budgets.push(free);
                keys.push(key);
            }
        }
    }
    (budget_of_dir, budgets)
}

/// Free bytes across `paths`, counting each volume once and skipping paths
/// whose free space is unknown (`None`). The drives' real free space, as
/// Explorer shows it: the "Capture Output Free" figures and the setup window
/// show this, and a drive that is there never reads as empty or missing just
/// because "Keep free on the Windows drive" holds it back (#1430).
pub fn pool_free_bytes(paths: &[std::path::PathBuf]) -> u64 {
    pool_free_bytes_with(paths, get_available_bytes)
}

/// [`pool_free_bytes`], and how much of it captures may use: the Windows
/// drive counts only above what "Keep free on the Windows drive" keeps there
/// (#1430), since no capture writes below it. Start Capture Batch's check
/// compares the two to tell the user when the setting is what's short.
pub fn pool_room(paths: &[std::path::PathBuf]) -> PoolRoom {
    pool_room_with(paths, get_available_bytes, |path, free| {
        super::windows_drive::free_for(path, 0, free)
    })
}

/// What [`pool_room`] returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct PoolRoom {
    /// The drives' real free space.
    pub free_bytes: u64,
    /// The part of it captures may use.
    pub usable_bytes: u64,
}

fn pool_room_with(
    paths: &[std::path::PathBuf],
    mut free_of: impl FnMut(&std::path::Path) -> Option<u64>,
    mut usable_of: impl FnMut(&std::path::Path, u64) -> u64,
) -> PoolRoom {
    let mut usable_bytes = 0;
    let free_bytes = pool_free_bytes_with(paths, |path| {
        let free = free_of(path)?;
        usable_bytes += usable_of(path, free);
        Some(free)
    });
    PoolRoom {
        free_bytes,
        usable_bytes,
    }
}

fn pool_free_bytes_with(
    paths: &[std::path::PathBuf],
    mut free_of: impl FnMut(&std::path::Path) -> Option<u64>,
) -> u64 {
    let mut seen = std::collections::HashSet::new();
    let mut total: u64 = 0;
    for p in paths {
        let key = volume_key(p);
        if key.as_ref().is_some_and(|key| seen.contains(key)) {
            continue;
        }
        // Only an answer counts the volume: a folder on a subst drive whose
        // own folder is gone has none, though the disk behind it does.
        if let Some(free) = free_of(p) {
            total += free;
            seen.extend(key);
        }
    }
    total
}

// Disk query results are cached for TTL_MS milliseconds to avoid
// issuing blocking kernel disk-enumeration syscalls on every frame.
const TTL_MS: u128 = 2_000;

/// Bumped by [`forget_free_space`]; a cached answer or disk list from an
/// older epoch is re-read.
static FREE_SPACE_EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Drops every cached free-space answer, so the next [`get_available_bytes`]
/// asks the OS again. Call it after deleting files on purpose to make room:
/// the take cleanup (#644) deletes a take and `build_batch_queue` reads the
/// drive within the 2 s cache, which then still reported the space as taken.
pub fn forget_free_space() {
    FREE_SPACE_EPOCH.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
}

/// Free bytes on the volume `path` is on, or `None` when that can't be told:
/// a malformed, relative or non-directory path, or one under no known mount.
/// A path on a `subst` drive is on the volume of the folder behind it (#2274),
/// and on none once that folder is gone. A folder behind a junction is on the
/// volume the junction points at (#2056).
pub fn get_available_bytes(path: &std::path::Path) -> Option<u64> {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    use std::time::Instant;
    use sysinfo::Disks;

    // Shared sysinfo disk list and when it was last re-listed — only
    // refreshed when older than TTL_MS.
    static DISKS: OnceLock<Mutex<(Disks, Instant, u64)>> = OnceLock::new();

    // Per-path TTL cache: path_key → (last_refresh, available_bytes, epoch)
    static CACHE: OnceLock<Mutex<HashMap<String, (Instant, Option<u64>, u64)>>> = OnceLock::new();

    let epoch = FREE_SPACE_EPOCH.load(std::sync::atomic::Ordering::SeqCst);

    // The path as given, not the one behind a `subst` drive: the folder can be
    // there, or be made, by its own path while a drive over it is dead.
    let cache_key = match_key(path);

    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));

    // Fast path: return cached value if within TTL.
    if let Ok(guard) = cache.lock()
        && let Some(&(last, bytes, cached_epoch)) = guard.get(&cache_key)
        && cached_epoch == epoch
        && last.elapsed().as_millis() < TTL_MS
    {
        return bytes;
    }

    // Slow path: refresh disk list and update cache. A mount-point prefix
    // match alone isn't enough — "C:/real/folder|garbage" prefix-matches
    // "c:/" just fine, which used to report all of C:'s free space for a
    // path that can never actually be written to. Reject anything that can
    // never resolve to a real writable directory (malformed syntax, a
    // relative path, or an existing non-directory file) before trusting the
    // mount match; a NotFound path still passes through, since many
    // capture/render output folders are legitimately auto-created at write
    // time — "doesn't exist yet" alone isn't disqualifying.
    let result = match diagnose_path(path) {
        PathStatus::Malformed | PathStatus::NotAbsolute | PathStatus::NotADirectory => None,
        // A folder under a disk mounted in a folder that went: the mount
        // match below would fall through to the free space of the drive
        // holding the mount folder (#2014, the owner's step 26).
        PathStatus::NotFound if !drive_is_there(path) => None,
        // Windows lists no disk for a `subst` drive, so the folder behind it is
        // matched instead. With that folder gone the drive is one that isn't
        // there, not a folder still to be made on a disk with room.
        PathStatus::NotFound if super::subst_drive::is_dead(path) => None,
        PathStatus::Ok | PathStatus::NotFound => {
            let path_key = match_key(&mount_lookup_path(path));
            let disks_mutex = DISKS.get_or_init(|| {
                Mutex::new((Disks::new_with_refreshed_list(), Instant::now(), epoch))
            });

            if let Ok(mut guard) = disks_mutex.lock() {
                let (disks, refreshed_at, listed_epoch) = &mut *guard;
                // Callers that queued on the lock behind a refresh use its list
                // instead of each re-listing every volume again (#853).
                if !list_is_fresh(*refreshed_at, Instant::now()) || *listed_epoch != epoch {
                    // Re-lists too, so a drive plugged in since the last call counts.
                    disks.refresh(true);
                    *refreshed_at = Instant::now();
                    *listed_epoch = epoch;
                }

                let mut best_bytes = None;
                let mut best_len = 0usize;

                for disk in disks.list() {
                    let mount_key = match_key(disk.mount_point());

                    if path_key.starts_with(&mount_key) && mount_key.len() > best_len {
                        best_len = mount_key.len();
                        best_bytes = Some(disk.available_space());
                    }
                }
                best_bytes
            } else {
                None
            }
        }
    };

    // Store result in cache.
    if let Ok(mut guard) = cache.lock() {
        guard.insert(cache_key, (Instant::now(), result, epoch));
    }

    result
}

/// The path whose text is matched against the disk list's mount points for
/// `path`'s free space. On a drive letter it is the folder Windows says the
/// volume is mounted at, as [`volume_key`] asks: matched on its own text, a
/// folder behind a junction on `G:` to a folder on `C:` read `G:`'s free space
/// while the files landed on `C:` (#2056). A share, or a path Windows can't
/// place, is matched on its own text. A `subst` drive is first swapped for
/// the folder behind it (#2274).
fn mount_lookup_path(path: &std::path::Path) -> std::path::PathBuf {
    let path = super::subst_drive::path_behind(path).unwrap_or_else(|| path.to_path_buf());
    mount_of(&path).unwrap_or(path)
}

/// The folder the volume `path`'s files land on is mounted at (`F:\`, or
/// `D:\Captures\` for a disk mounted in a folder), past a `subst` drive
/// (#2274) and a junction (#2056): the drive [`get_available_bytes`] reads the
/// free space of, for a line that names it. `None` for a share or a path
/// Windows can't place, which are named by their own text.
pub fn landing_mount(path: &std::path::Path) -> Option<std::path::PathBuf> {
    let behind = super::subst_drive::path_behind(path);
    mount_of(behind.as_deref().unwrap_or(path))
}

/// The mount Windows gives a drive-letter `path`; `None` for any other.
fn mount_of(path: &std::path::Path) -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    if on_a_drive_letter(path) {
        return win_volume::mount_folder(path);
    }
    #[cfg(not(windows))]
    let _ = path;
    None
}

/// `path` lowercased with forward slashes, so two spellings of one path match.
fn match_key(path: &std::path::Path) -> String {
    path.to_string_lossy()
        .chars()
        .map(|c| {
            if c == '\\' {
                '/'
            } else {
                c.to_ascii_lowercase()
            }
        })
        .collect()
}

/// Whether a disk list re-listed at `refreshed_at` is still young enough at
/// `now` to answer from without re-listing every volume.
fn list_is_fresh(refreshed_at: std::time::Instant, now: std::time::Instant) -> bool {
    now.saturating_duration_since(refreshed_at).as_millis() < TTL_MS
}

/// Why a configured output path can't be used, for surfacing a specific
/// reason to the user instead of a generic "not configured" message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathStatus {
    Ok,
    /// No drive letter or UNC root (e.g. "a", "foo\\bar") — a relative path
    /// would silently resolve against the process's own working directory,
    /// not where the user thinks, so it's rejected before ever touching disk.
    NotAbsolute,
    /// The OS rejected the path syntax itself (illegal characters, malformed
    /// UNC, etc.) rather than reporting "not found".
    Malformed,
    /// Well-formed and absolute, but nothing exists there (or the drive
    /// letter isn't mounted).
    NotFound,
    /// Exists, but is a file, not a directory.
    NotADirectory,
}

/// Whether the drive `path` is on is there: its root (`H:\`, or a share's
/// `\\server\share\`) is a folder. False for a drive letter that was
/// unplugged or `subst`ed away, or a share that went (#2014); `path` itself
/// need not exist. A relative path names no drive and counts as there. Asks
/// the drive, not the free-space cache, so it may wait on one that is asleep.
///
/// A disk mounted in a folder (`D:\Captures`) that went leaves that folder
/// on `D:`, still naming its volume: the root reads and [`volume_key`]
/// answers the same as before it went (#2014, the owner's step 26). So the
/// folder its volume is mounted at must read too ([`mount_folder_reads`]).
/// A folder behind a junction is on the drive the junction points at
/// (#2056), and once that drive has gone Windows can only place it on the one
/// holding the junction, which is there: so no junction on the way may lead
/// nowhere either.
pub fn drive_is_there(path: &std::path::Path) -> bool {
    if !path.is_absolute() {
        return true;
    }
    path.ancestors().last().is_some_and(std::path::Path::is_dir)
        && !path.ancestors().any(is_dead_link)
        && mount_folder_reads(path)
}

/// Whether `path` is a link (a junction, a disk's mount folder or a
/// symlink) that leads nowhere. A listing refused is no sign of that
/// ([`listing_says_there`]).
fn is_dead_link(path: &std::path::Path) -> bool {
    path.symlink_metadata()
        .is_ok_and(|m| m.file_type().is_symlink())
        && !listing_says_there(std::fs::metadata(path).map(drop))
}

/// Whether the folder `path`'s volume is mounted at can be read: a drive's
/// root, or the folder a disk is mounted in, which can't once that disk has
/// gone. True when Windows names no such folder (a share, a `subst` letter
/// it can't follow): only a drive letter is asked, as in [`volume_key`].
fn mount_folder_reads(path: &std::path::Path) -> bool {
    #[cfg(windows)]
    if on_a_drive_letter(path)
        && let Some(mount) = win_volume::mount_folder(path)
    {
        return listing_says_there(std::fs::read_dir(mount).map(drop));
    }
    true
}

/// Whether a mount folder's listing says its volume is there: it listed, or
/// listing was refused. A user may be denied "List folder" on a drive's
/// root and still write to a capture folder below it, so a refusal is no
/// sign the drive went; anything else (not found, the device gone) is.
fn listing_says_there(listed: std::io::Result<()>) -> bool {
    match listed {
        Ok(()) => true,
        Err(e) => e.kind() == std::io::ErrorKind::PermissionDenied,
    }
}

pub fn diagnose_path(path: &std::path::Path) -> PathStatus {
    if !path.is_absolute() {
        return PathStatus::NotAbsolute;
    }
    match std::fs::metadata(path) {
        Ok(meta) => {
            if meta.is_dir() {
                PathStatus::Ok
            } else {
                PathStatus::NotADirectory
            }
        }
        Err(e) => match e.raw_os_error() {
            // ERROR_INVALID_NAME, ERROR_INVALID_PARAMETER, ERROR_BAD_PATHNAME
            Some(123) | Some(87) | Some(161) => PathStatus::Malformed,
            // ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_INVALID_DRIVE, or unknown
            _ => PathStatus::NotFound,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder on a drive that is there counts, whether or not the folder
    /// exists; one on a drive letter nothing is mounted at doesn't (#2014).
    #[test]
    fn only_a_folder_on_a_missing_drive_is_on_no_drive() {
        let dir = crate::test_support::Scratch::new("drive_is_there");
        assert!(drive_is_there(&dir));
        assert!(drive_is_there(&dir.join("not made yet").join("b1")));
        assert!(drive_is_there(std::path::Path::new("relative/folder")));
        #[cfg(windows)]
        {
            let missing = (b'D'..=b'Z')
                .map(|letter| format!("{}:\\", letter as char))
                .find(|root| !std::path::Path::new(root).exists())
                .expect("a drive letter nothing is mounted at");
            let folder = std::path::Path::new(&missing).join("capture").join("s");
            assert!(!drive_is_there(&folder), "{}", folder.display());
        }
    }

    /// #2014, the owner's step 26: a disk mounted in a folder that was
    /// unplugged leaves the folder naming its volume, so the root reads and
    /// the volume key is the same as before. The drive is gone all the same,
    /// and its free space is unknown, not the space of the drive holding the
    /// folder. A volume that isn't there stands in for the unplugged disk.
    #[cfg(windows)]
    #[test]
    fn a_disk_mounted_in_a_folder_that_went_is_not_there() {
        let dir = crate::test_support::Scratch::new("drive_is_there_mount");
        let volume = r"\\?\Volume{00000000-2014-2014-2014-000000000026}\";
        let mount = dir.join("mnt");
        crate::sys::junction::create_volume_mount(&mount, volume).unwrap();
        let folder = mount.join("cap");
        assert_eq!(volume_key(&folder), Some(volume.to_lowercase()));
        assert!(!drive_is_there(&folder), "{}", folder.display());
        assert!(!drive_is_there(&mount));
        assert_eq!(get_available_bytes(&folder), None);
        // The drive holding the mount folder is there, with its own space.
        assert!(drive_is_there(&dir.join("cap")));
        assert!(get_available_bytes(&dir.join("cap")).is_some());
        crate::sys::junction::remove(&mount).unwrap();
    }

    /// #2014 with #2056: a capture folder behind a junction whose target went
    /// with its drive is not there, though the drive holding the junction is,
    /// and that drive's free space is not its own.
    #[test]
    fn a_folder_behind_a_link_that_leads_nowhere_is_not_there() {
        let dir = crate::test_support::Scratch::new("drive_is_there_link");
        let target = dir.join("target");
        std::fs::create_dir_all(&target).unwrap();
        let link = dir.join("captures");
        #[cfg(windows)]
        crate::sys::junction::create(&link, &target).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let take = link.join("not made yet").join("b0");
        assert!(drive_is_there(&take), "{}", take.display());
        std::fs::remove_dir(&target).unwrap();
        assert!(!drive_is_there(&link));
        assert!(!drive_is_there(&take), "{}", take.display());
        assert_eq!(get_available_bytes(&take), None);
        assert!(drive_is_there(&dir.join("captures 2")));
        #[cfg(windows)]
        crate::sys::junction::remove(&link).unwrap();
    }

    /// #2014: a root the user may not list is there; a
    /// mount folder whose volume is missing is not.
    #[test]
    fn a_mount_folder_refused_a_listing_is_there() {
        use std::io::{Error, ErrorKind};
        assert!(listing_says_there(Ok(())));
        assert!(listing_says_there(Err(Error::from(
            ErrorKind::PermissionDenied
        ))));
        assert!(!listing_says_there(Err(Error::from(ErrorKind::NotFound))));
        // ERROR_PATH_NOT_FOUND, what the stand-in for an unplugged disk gives.
        assert!(!listing_says_there(Err(Error::from_raw_os_error(3))));
    }

    /// A real, existing folder resolves to its drive's free space; a path that
    /// can never be written to reports "unknown" (`None`) instead of the
    /// free space of whatever drive it prefix-matches.
    #[test]
    fn free_space_of_a_real_folder_and_a_bad_path() {
        let dir = std::env::temp_dir();
        let bytes = get_available_bytes(&dir);
        assert!(bytes.is_some_and(|b| b > 0), "{}: {bytes:?}", dir.display());
        assert_eq!(
            get_available_bytes(std::path::Path::new("relative/folder")),
            None
        );
        // The unknown answer is cached too.
        assert_eq!(
            get_available_bytes(std::path::Path::new("relative/folder")),
            None
        );
    }

    /// An answer is kept for TTL_MS, so a second call within it gives the first
    /// one's. A file is put where the folder would be between the two: a fresh
    /// look would answer `None`. Another test may drop every kept answer
    /// meanwhile ([`forget_free_space`]), and a busy PC may take longer than
    /// TTL_MS, so only a try with neither is judged. Each try asks about a
    /// folder of its own, whose answer is no older than the try.
    #[test]
    fn a_second_call_within_the_ttl_gives_the_first_ones_answer() {
        use std::sync::atomic::Ordering::SeqCst;
        let scratch = crate::test_support::Scratch::new("disk_free_space_kept");
        let judged = (0..20).any(|n| {
            let folder = scratch.join(format!("try {n}"));
            let epoch = FREE_SPACE_EPOCH.load(SeqCst);
            let started = std::time::Instant::now();
            let first = get_available_bytes(&folder);
            std::fs::write(&folder, b"").unwrap();
            let second = get_available_bytes(&folder);
            let kept = started.elapsed().as_millis() < TTL_MS;
            let judged = kept && FREE_SPACE_EPOCH.load(SeqCst) == epoch;
            if judged {
                assert!(first.is_some_and(|b| b > 0), "{}", folder.display());
                assert_eq!(second, first, "{}", folder.display());
            }
            judged
        });
        assert!(judged, "the kept answer was dropped in every try");
    }

    /// #2274: a folder on a `subst` drive read as on no known drive, so Studio
    /// refused it. One not made yet counts too, as on any drive.
    #[cfg(windows)]
    #[test]
    fn a_folder_on_a_subst_drive_has_the_free_space_of_the_disk_behind_it() {
        let folder = crate::test_support::Scratch::new("subst_free_space");
        let drive = crate::sys::subst_drive::test_drive::TestDrive::over(&folder);
        for path in [drive.root(), drive.root().join("not made yet").join("b1")] {
            let bytes = get_available_bytes(&path);
            assert!(bytes.is_some_and(|b| b > 0), "{}", path.display());
        }
    }

    /// #2274: a drive over a deleted folder is no place to capture to, though
    /// the disk that folder was on has room.
    #[cfg(windows)]
    #[test]
    fn a_subst_drive_whose_folder_was_deleted_has_no_free_space() {
        let folder = crate::test_support::Scratch::new("subst_dead");
        let behind = folder.join("captures");
        std::fs::create_dir(&behind).unwrap();
        let drive = crate::sys::subst_drive::test_drive::TestDrive::over(&behind);
        std::fs::remove_dir(&behind).unwrap();
        for path in [drive.root(), drive.root().join("takes").join("b1")] {
            assert_eq!(get_available_bytes(&path), None, "{}", path.display());
        }
        // By its own path the folder is only not made yet.
        assert!(get_available_bytes(&behind.join("takes").join("b1")).is_some_and(|b| b > 0));
    }

    /// #2274: counted apart, the disk's free space was planned with twice.
    #[cfg(windows)]
    #[test]
    fn a_subst_drive_shares_the_budget_of_the_disk_behind_it() {
        let folder = crate::test_support::Scratch::new("subst_budget");
        let drive = crate::sys::subst_drive::test_drive::TestDrive::over(&folder);
        assert_eq!(volume_key(&drive.root()), volume_key(&folder));
        let (budget_of_dir, _) = group_by_volume(&[folder.to_path_buf(), drive.root()], |_| None);
        assert_eq!(budget_of_dir, vec![0, 0]);
    }

    /// An unknown volume gets an unbounded budget, a known one the smallest
    /// answer among its folders (an unknown folder doesn't shrink it).
    #[cfg(windows)]
    #[test]
    fn an_unknown_volume_gets_an_unbounded_budget() {
        use std::path::PathBuf;
        let dirs: Vec<PathBuf> = [r"C:\a", r"Z:\gone", r"c:\b"]
            .iter()
            .map(PathBuf::from)
            .collect();
        let free = |p: &std::path::Path| {
            p.to_string_lossy()
                .to_lowercase()
                .starts_with("c:")
                .then_some(70)
        };
        let (budget_of_dir, budgets) = group_by_volume(&dirs, free);
        assert_eq!(budget_of_dir, vec![0, 1, 0]);
        assert_eq!(budgets, vec![70, u64::MAX]);
    }

    #[cfg(windows)]
    #[test]
    fn pool_counts_each_drive_once_and_skips_unknown() {
        use std::path::PathBuf;
        let free = |p: &std::path::Path| match p.to_string_lossy().to_lowercase().chars().next() {
            Some('c') => Some(100),
            Some('d') => Some(40),
            _ => None,
        };
        let paths: Vec<PathBuf> = [r"C:\a", r"c:\b", r"D:\x", r"Z:\gone"]
            .iter()
            .map(PathBuf::from)
            .collect();
        assert_eq!(pool_free_bytes_with(&paths, free), 140);
        let reversed: Vec<PathBuf> = paths.iter().rev().cloned().collect();
        assert_eq!(pool_free_bytes_with(&reversed, free), 140);
        assert_eq!(pool_free_bytes_with(&[], free), 0);
    }

    /// Two folders on one volume, the first with no answer (a subst drive
    /// whose folder was deleted): the volume still counts, once.
    #[cfg(windows)]
    #[test]
    fn a_volume_counts_though_one_of_its_folders_has_no_answer() {
        use std::path::PathBuf;
        let free = |p: &std::path::Path| (!p.ends_with("gone")).then_some(40);
        let mut paths: Vec<PathBuf> = [r"D:\gone", r"D:\caps", r"D:\more"]
            .iter()
            .map(PathBuf::from)
            .collect();
        assert_eq!(pool_free_bytes_with(&paths, free), 40);
        paths.reverse();
        assert_eq!(pool_free_bytes_with(&paths, free), 40);
    }

    /// #1430's live test: C: below the setting read "Drive not found" in the
    /// setup window and "0.0 GB" free. The free figure stays the drive's own;
    /// only the usable one drops.
    #[cfg(windows)]
    #[test]
    fn a_drive_held_back_by_the_setting_keeps_its_real_free_space() {
        use std::path::PathBuf;
        let free = |p: &std::path::Path| match p.to_string_lossy().to_lowercase().chars().next() {
            Some('c') => Some(30),
            Some('d') => Some(40),
            _ => None,
        };
        // C: plays the Windows drive, keeping 50 free.
        let usable = |p: &std::path::Path, free: u64| {
            if p.to_string_lossy().to_lowercase().starts_with('c') {
                free.saturating_sub(50)
            } else {
                free
            }
        };
        let paths: Vec<PathBuf> = [r"C:\a", r"c:\b", r"D:\x", r"Z:\gone"]
            .iter()
            .map(PathBuf::from)
            .collect();
        let room = pool_room_with(&paths, free, usable);
        assert_eq!(
            room,
            PoolRoom {
                free_bytes: 70,
                usable_bytes: 40
            }
        );
        let only_c = pool_room_with(&paths[..2], free, usable);
        assert_eq!(
            only_c,
            PoolRoom {
                free_bytes: 30,
                usable_bytes: 0
            }
        );
    }

    #[cfg(windows)]
    #[test]
    fn folders_on_one_drive_share_a_key() {
        use std::path::Path;
        assert_eq!(
            volume_key(Path::new(r"C:\captures")),
            volume_key(Path::new(r"c:\Programs\HLAE"))
        );
        assert_ne!(
            volume_key(Path::new(r"C:\captures")),
            volume_key(Path::new(r"D:\captures"))
        );
        assert_eq!(
            volume_key(Path::new(r"\\nas\movies\a")),
            volume_key(Path::new(r"\\NAS\Movies\b"))
        );
        assert_eq!(volume_key(Path::new("relative")), None);
    }

    /// #1041: a real drive keys by its volume name, which a disk mounted as a
    /// folder has of its own; a folder that isn't there yet keys by the
    /// volume it will be on.
    #[cfg(windows)]
    #[test]
    fn a_drive_keys_by_its_volume_name() {
        use std::path::Path;
        let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        let key = volume_key(&Path::new(&system).join("Windows")).unwrap();
        assert!(key.starts_with(r"\\?\volume{"), "{key}");
        assert_eq!(
            volume_key(&Path::new(&system).join("no-such-folder-1041").join("x")),
            Some(key)
        );
        // No such drive: the letter, as before.
        let missing = (b'A'..=b'Z')
            .map(|c| format!("{}:", c as char))
            .find(|d| !Path::new(&format!("{d}\\")).exists());
        if let Some(d) = missing {
            let path = Path::new(&d).join("x");
            assert_eq!(volume_key(&path), Some(d.to_lowercase()));
            // Its free space is unknown, never another drive's (#2056).
            let lookup = match_key(&mount_lookup_path(&path));
            assert!(lookup.starts_with(&d.to_lowercase()), "{lookup}");
            assert_eq!(get_available_bytes(&path), None);
        }
        // A share is named by its own text: Windows is never asked about it.
        assert_eq!(landing_mount(Path::new(r"\\server\share\caps")), None);
    }

    /// #774: two folders on C: get one budget, D: its own, and folders with
    /// no drive never merge.
    #[cfg(windows)]
    #[test]
    fn folders_on_one_drive_share_one_budget() {
        use std::path::PathBuf;
        let dirs: Vec<PathBuf> = [r"C:\a", r"D:\x", r"c:\b", "rel1", "rel2"]
            .iter()
            .map(PathBuf::from)
            .collect();
        let (budget_of_dir, budgets) = group_by_volume(&dirs, |p| {
            Some(if p.starts_with(r"D:\") { 50 } else { 100 })
        });
        assert_eq!(budget_of_dir, vec![0, 1, 0, 2, 3]);
        assert_eq!(budgets, vec![100, 50, 100, 100]);
    }

    /// #2056: a capture folder behind a junction to another drive has the
    /// free space of the drive the files land on, not of the drive holding
    /// the junction. Needs two volumes: the test binary's folder and the temp
    /// folder, on D: and C: on the Windows CI runner.
    #[cfg(windows)]
    #[test]
    fn a_folder_behind_a_junction_to_another_drive_has_that_drives_free_space() {
        let target = crate::test_support::Scratch::new("junction_free_space");
        let exe = std::env::current_exe().unwrap();
        let build_dir = exe.parent().unwrap();
        if volume_key(build_dir) == volume_key(&target) {
            assert!(
                std::env::var_os("CI").is_none(),
                "{} and {} are on one volume: CI must run this test across two",
                build_dir.display(),
                target.display()
            );
            eprintln!("skipped: the build folder and the temp folder are on one volume");
            return;
        }
        let holder = crate::test_support::Scratch::at(
            build_dir.join(format!("dod_junction_holder_{}", std::process::id())),
        );
        let link = holder.join("captures");
        crate::sys::junction::create(&link, &target).unwrap();

        let target_mount = match_key(&mount_lookup_path(&target));
        for path in [link.clone(), link.join("not made yet").join("b1")] {
            assert_eq!(
                match_key(&mount_lookup_path(&path)),
                target_mount,
                "{}",
                path.display()
            );
            // The drive a line names for it is the target's too, not the
            // drive holding the link (the Setup window's "free on").
            assert_eq!(
                landing_mount(&path).map(|m| match_key(&m)),
                Some(target_mount.clone()),
                "{}",
                path.display()
            );
        }
        assert_ne!(
            landing_mount(&link).map(|m| match_key(&m)),
            landing_mount(&holder).map(|m| match_key(&m))
        );
        // Read from one disk list, the link and its target agree. Another
        // test may drop the list between the reads, so a few tries.
        let agreed = (0..5).find_map(|_| {
            forget_free_space();
            let through_link = get_available_bytes(&link.join("not made yet"));
            let at_target = get_available_bytes(&target);
            (through_link == at_target).then_some(through_link)
        });
        let Some(through_link) = agreed else {
            panic!(
                "{} never read {}'s free space",
                link.display(),
                target.display()
            );
        };
        assert!(through_link.is_some_and(|b| b > 0));
        crate::sys::junction::remove(&link).unwrap();
    }

    /// A list re-listed within TTL_MS serves the next caller; an older one
    /// is re-listed.
    #[test]
    fn disk_list_freshness_follows_the_ttl() {
        use std::time::{Duration, Instant};
        let t0 = Instant::now();
        assert!(list_is_fresh(t0, t0));
        assert!(list_is_fresh(t0, t0 + Duration::from_millis(1_999)));
        assert!(!list_is_fresh(t0, t0 + Duration::from_millis(2_000)));
        // A refresh stamped after `now` (another thread raced ahead) counts
        // as fresh rather than underflowing.
        assert!(list_is_fresh(t0 + Duration::from_millis(5), t0));
    }
}
