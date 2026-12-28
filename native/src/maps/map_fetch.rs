// maps/map_fetch.rs
// Fetch a map the local library is missing, and refuse to install one that is
// not the build the demo asked for.
//
// The mirror lays out every file at the same path it occupies under `dod/`, so
// `dod/maps/dod_railyard_s9a.bsp` is `<base>/maps/dod_railyard_s9a.bsp`. That
// makes the URL a pure function of the map name — no index to consult, nothing
// to keep in step.
//
// The order here is the whole point: download to a scratch file, read the
// checksum out of what actually arrived, and only then move it into the map
// library. A wrong build installed by an updater is precisely the failure
// `map_check` exists to catch, so this must never be able to cause it. An
// existing file is moved aside rather than overwritten — a map that turned out
// to be the wrong build is still the map the user had, and it is not this
// code's call to destroy it.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::bsp;
use super::map_check::is_safe_map_name;
use crate::messages as msg;
use crate::messages::downloads;
use crate::utils::download::{Control, DownloadError};

/// KTP's mirror. Every file under `dod/` at the same relative path.
pub const DEFAULT_MIRROR: &str = "https://fastdl.ktpdod.com/dod/";

/// A GoldSrc BSP the engine will load is far below this. The cap exists so a
/// mirror serving something else — an error page, a redirect loop, the wrong
/// file entirely — cannot be read into memory indefinitely.
pub const MAX_MAP_BYTES: u64 = 96 * 1024 * 1024;

const SCRATCH_SUFFIX: &str = ".bsp.part";

#[derive(Debug, Clone)]
pub struct FetchOutcome {
    pub map_name: String,
    pub installed: PathBuf,
    pub checksum: u32,
    pub bytes: u64,
    /// Where an existing file was moved to, when one was in the way.
    pub replaced: Option<PathBuf>,
    /// True when the map was already present and already correct, so nothing
    /// was downloaded.
    pub already_correct: bool,
}

/// Why a map could not be fetched and installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchMapError {
    /// The name is not one that can go into a URL and a file path.
    BadName(String),
    /// The mirror is not an https URL.
    MirrorNotHttps,
    /// The mirror sent nothing for `after`.
    Stalled { url: String, after: Duration },
    /// The request or the read failed; the text names the URL.
    DownloadFailed(String),
    /// The cancel was pressed before anything was installed (#1616).
    Cancelled,
    /// What arrived has no readable BSP checksum.
    UnreadableBsp { url: String, error: String },
    /// What arrived does not parse as a map.
    UnparseableMap { url: String, error: String },
    /// The mirror's build is not the one the demo needs.
    WrongBuild { url: String, got: u32, want: u32 },
    /// A file or folder operation failed on `path`.
    Io { path: PathBuf, error: String },
    /// The user's existing map could not be moved aside.
    MoveAside { target: PathBuf, error: String },
}

impl FetchMapError {
    /// True when the user's Cancel ended the fetch, as opposed to a failure.
    pub fn is_cancelled(&self) -> bool {
        *self == Self::Cancelled
    }

    fn io(path: &Path, error: impl std::fmt::Display) -> Self {
        Self::Io {
            path: path.to_path_buf(),
            error: error.to_string(),
        }
    }
}

impl From<DownloadError> for FetchMapError {
    fn from(e: DownloadError) -> Self {
        match e {
            DownloadError::Failed(text) => Self::DownloadFailed(text),
            DownloadError::Stalled { url, after } => Self::Stalled { url, after },
            DownloadError::Cancelled => Self::Cancelled,
        }
    }
}

impl std::fmt::Display for FetchMapError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::BadName(name) => msg::not_a_usable_map_name(name),
            Self::MirrorNotHttps => msg::MAP_MIRRORS_MUST_BE_HTTPS.to_string(),
            Self::Stalled { url, after } => downloads::stalled(url, after.as_secs_f32()),
            Self::DownloadFailed(text) => text.clone(),
            Self::Cancelled => downloads::CANCELLED.to_string(),
            Self::UnreadableBsp { url, error } => msg::served_unreadable_bsp(url, error),
            Self::UnparseableMap { url, error } => msg::served_unparseable_map(url, error),
            Self::WrongBuild { url, got, want } => msg::served_wrong_build(url, *got, *want),
            Self::Io { path, error } => msg::labeled(path.display(), error),
            Self::MoveAside { target, error } => {
                msg::could_not_move_existing_aside(target.display(), error)
            }
        };
        f.write_str(&text)
    }
}

impl std::error::Error for FetchMapError {}

/// Where a map would be fetched from. Exposed so a prompt can show the user the
/// exact URL before anything reaches the network.
pub fn map_url(mirror: &str, map_name: &str) -> Result<String, FetchMapError> {
    if !is_safe_map_name(map_name) {
        return Err(FetchMapError::BadName(map_name.to_string()));
    }
    if !is_https_mirror(mirror) {
        return Err(FetchMapError::MirrorNotHttps);
    }
    let base = mirror.trim_end_matches('/');
    Ok(format!("{}/maps/{}.bsp", base, map_name))
}

/// Whether `mirror` is an https base URL, the only kind a map or a WAD is
/// fetched from (`map_url`, `wad_fetch::wad_url`, #2162). The file is going
/// into the folder the game loads code-adjacent data from. Fetching it over a
/// channel anyone can rewrite in flight is not a trade worth offering, even
/// with the checksum check behind it — demos that state no checksum, and
/// every WAD, would have nothing behind it at all.
pub(crate) fn is_https_mirror(mirror: &str) -> bool {
    mirror.starts_with("https://")
}

/// Where a fetch is, for a progress line (#957).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchStep {
    /// `chunk` more bytes arrived; `total` is the size the mirror stated.
    Downloaded { chunk: u64, total: Option<u64> },
    /// Everything arrived: reading the checksum and installing it.
    Checking,
}

/// Download one map into `maps_dir`, verifying before it lands.
///
/// `expected` is the checksum the demo asked for. `None` — a demo that states
/// none, such as a local single-player recording — means the download can only be checked for being a
/// readable BSP at all.
pub fn fetch_map(
    map_name: &str,
    expected: Option<u32>,
    maps_dir: &Path,
    mirror: &str,
) -> Result<FetchOutcome, FetchMapError> {
    let request = MapRequest {
        map_name,
        expected,
        maps_dir,
        mirror,
    };
    fetch_map_with_progress(&request, Control::uncancellable(), &mut |_| {})
}

/// One map to fetch: its name, the build the demo wants (see [`fetch_map`]),
/// the folder it goes into and the mirror's base URL.
#[derive(Debug, Clone, Copy)]
pub struct MapRequest<'a> {
    pub map_name: &'a str,
    pub expected: Option<u32>,
    pub maps_dir: &'a Path,
    pub mirror: &'a str,
}

/// [`fetch_map`], telling `on_step` about every chunk read and when the check
/// starts. Unthrottled: the caller decides how often to show it. Gives up
/// when the mirror sends nothing for `control.stall`, and stops when
/// `control` is cancelled, before anything is written (#1616).
pub fn fetch_map_with_progress(
    request: &MapRequest<'_>,
    control: Control<'_>,
    on_step: &mut dyn FnMut(FetchStep),
) -> Result<FetchOutcome, FetchMapError> {
    let url = map_url(request.mirror, request.map_name)?;
    fetch_from(&url, request, control, on_step)
}

/// The download, check and install behind [`fetch_map_with_progress`], from
/// `url` (already checked to be https there; the tests give a local one).
fn fetch_from(
    url: &str,
    request: &MapRequest<'_>,
    control: Control<'_>,
    on_step: &mut dyn FnMut(FetchStep),
) -> Result<FetchOutcome, FetchMapError> {
    let MapRequest {
        map_name,
        expected,
        maps_dir,
        ..
    } = *request;
    let target = maps_dir.join(format!("{}.bsp", map_name));

    // Already here and already right: say so and touch nothing.
    if target.is_file()
        && let (Some(want), Ok(found)) = (expected, bsp::map_checksum_of_file(&target))
        && want == found
    {
        return Ok(FetchOutcome {
            map_name: map_name.to_string(),
            installed: target,
            checksum: found,
            bytes: 0,
            replaced: None,
            already_correct: true,
        });
    }

    std::fs::create_dir_all(maps_dir).map_err(|e| FetchMapError::io(maps_dir, e))?;

    let body = download(url, control, on_step)?;
    if (control.is_cancelled)() {
        return Err(FetchMapError::Cancelled);
    }
    on_step(FetchStep::Checking);

    // What arrived, not what was asked for. A mirror can serve an error page
    // with a 200, and an error page is not a map.
    let checksum = bsp::map_checksum(&body).map_err(|e| FetchMapError::UnreadableBsp {
        url: url.to_string(),
        error: e.to_string(),
    })?;
    bsp::Bsp::parse(&body).map_err(|e| FetchMapError::UnparseableMap {
        url: url.to_string(),
        error: e.to_string(),
    })?;

    if let Some(want) = expected
        && checksum != want
    {
        return Err(FetchMapError::WrongBuild {
            url: url.to_string(),
            got: checksum,
            want,
        });
    }

    // Write beside the target so the rename cannot cross a volume, then move
    // the old file aside before putting the new one in place.
    let scratch = maps_dir.join(format!("{}{}", map_name, SCRATCH_SUFFIX));
    {
        let mut file =
            std::fs::File::create(&scratch).map_err(|e| FetchMapError::io(&scratch, e))?;
        file.write_all(&body)
            .and_then(|_| file.sync_all())
            .map_err(|e| {
                let _ = std::fs::remove_file(&scratch);
                FetchMapError::io(&scratch, e)
            })?;
    }

    let mut replaced = None;
    if target.is_file() {
        let previous = bsp::map_checksum_of_file(&target).unwrap_or(0);
        let aside = maps_dir.join(format!("{}.{:08x}.bsp.bak", map_name, previous));
        std::fs::rename(&target, &aside).map_err(|e| {
            let _ = std::fs::remove_file(&scratch);
            FetchMapError::MoveAside {
                target: target.clone(),
                error: e.to_string(),
            }
        })?;
        replaced = Some(aside);
    }

    std::fs::rename(&scratch, &target).map_err(|e| {
        let _ = std::fs::remove_file(&scratch);
        FetchMapError::io(&target, e)
    })?;

    Ok(FetchOutcome {
        map_name: map_name.to_string(),
        installed: target,
        checksum,
        bytes: body.len() as u64,
        replaced,
        already_correct: false,
    })
}

fn download(
    url: &str,
    control: Control<'_>,
    on_step: &mut dyn FnMut(FetchStep),
) -> Result<Vec<u8>, DownloadError> {
    crate::utils::download::download(url, MAX_MAP_BYTES, control, &mut |chunk, total| {
        on_step(FetchStep::Downloaded { chunk, total })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    #[test]
    fn the_url_mirrors_the_path_under_dod() {
        assert_eq!(
            map_url(DEFAULT_MIRROR, "dod_railyard_s9a").unwrap(),
            "https://fastdl.ktpdod.com/dod/maps/dod_railyard_s9a.bsp"
        );
    }

    #[test]
    fn a_trailing_slash_on_the_mirror_does_not_double_up() {
        assert_eq!(
            map_url("https://example.com/dod/", "dod_anzio").unwrap(),
            "https://example.com/dod/maps/dod_anzio.bsp"
        );
    }

    #[test]
    fn a_map_name_that_could_escape_the_url_is_refused() {
        // The name comes out of a demo header, which is a file anyone can hand
        // over. It reaches a URL and a file path, so it is checked at both.
        assert!(map_url(DEFAULT_MIRROR, "../../etc/passwd").is_err());
        assert!(map_url(DEFAULT_MIRROR, "dod anzio").is_err());
        assert!(map_url(DEFAULT_MIRROR, "").is_err());
    }

    #[test]
    fn a_mirror_that_is_not_https_is_refused() {
        // The file lands in the folder the engine loads maps from, and a demo
        // that records no checksum has nothing else standing behind it.
        assert!(map_url("http://fastdl.ktpdod.com/dod/", "dod_anzio").is_err());
    }

    #[test]
    fn a_map_already_present_and_already_correct_is_left_alone() {
        // No download, no rename, and no backup file left behind — the common
        // case must be free and must not touch the library.
        let dir = Scratch::new("map_fetch");

        // A map whose checksum we can state without a real BSP: an empty lump
        // table checksums to the CRC's initial value.
        let mut bytes = vec![0u8; 4 + 15 * 8];
        bytes[0] = 30;
        let sum = bsp::map_checksum(&bytes).unwrap();
        std::fs::write(dir.join("dod_test.bsp"), &bytes).unwrap();

        let outcome = fetch_map("dod_test", Some(sum), &dir, DEFAULT_MIRROR).unwrap();
        assert!(outcome.already_correct);
        assert_eq!(outcome.bytes, 0);
        assert!(outcome.replaced.is_none());
    }

    /// The smallest map the check reads: version 30 and fifteen empty lumps.
    fn empty_map() -> Vec<u8> {
        let mut bytes = vec![0u8; 4 + 15 * 8];
        bytes[0] = 30;
        bytes
    }

    /// A mirror on this PC: headers stating `length`, then `body`, then the
    /// connection held open and silent (a stall when `body` is short).
    fn local_mirror(length: usize, body: Vec<u8>) -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let body = body.clone();
                std::thread::spawn(move || {
                    let mut request = [0u8; 2048];
                    let _ = stream.read(&mut request);
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Length: {length}\r\n\r\n"
                    );
                    let _ = stream.write_all(&body);
                    std::thread::sleep(std::time::Duration::from_secs(10));
                });
            }
        });
        format!("http://127.0.0.1:{port}/maps/dod_test.bsp")
    }

    /// A maps folder holding the user's own `dod_test.bsp` (a different build).
    fn folder_with_own_map(name: &str) -> (Scratch, Vec<u8>) {
        let dir = Scratch::new(name);
        let mut own = empty_map();
        own.push(1);
        std::fs::write(dir.join("dod_test.bsp"), &own).unwrap();
        (dir, own)
    }

    /// Only the user's own map, untouched: no new map, no scratch file, no backup.
    fn assert_untouched(dir: &Path, own: &[u8]) {
        let names: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["dod_test.bsp"]);
        assert_eq!(std::fs::read(dir.join("dod_test.bsp")).unwrap(), own);
    }

    fn request(dir: &Path) -> MapRequest<'_> {
        MapRequest {
            map_name: "dod_test",
            expected: None,
            maps_dir: dir,
            mirror: DEFAULT_MIRROR,
        }
    }

    fn stall_of(ms: u64, is_cancelled: &dyn Fn() -> bool) -> Control<'_> {
        Control {
            stall: std::time::Duration::from_millis(ms),
            is_cancelled,
        }
    }

    #[test]
    fn a_mirror_that_stalls_installs_nothing_and_says_so() {
        let (dir, own) = folder_with_own_map("map_fetch_stall");
        let url = local_mirror(100_000, vec![0u8; 100]);
        let err =
            fetch_from(&url, &request(&dir), stall_of(300, &|| false), &mut |_| {}).unwrap_err();
        assert!(matches!(err, FetchMapError::Stalled { .. }), "{err:?}");
        assert!(err.to_string().contains("sent nothing"), "{err}");
        assert_untouched(&dir, &own);
    }

    #[test]
    fn a_cancel_mid_download_installs_nothing() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let (dir, own) = folder_with_own_map("map_fetch_cancel");
        let url = local_mirror(100_000, vec![0u8; 100]);
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let flip = std::sync::Arc::clone(&cancel);
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(150));
            flip.store(true, Ordering::SeqCst);
        });
        let is_cancelled = || cancel.load(Ordering::SeqCst);
        let started = std::time::Instant::now();
        let err = fetch_from(
            &url,
            &request(&dir),
            stall_of(30_000, &is_cancelled),
            &mut |_| {},
        )
        .unwrap_err();
        assert_eq!(err, FetchMapError::Cancelled);
        assert!(started.elapsed() < std::time::Duration::from_secs(3));
        assert_untouched(&dir, &own);
    }

    /// A body that arrived whole but is cancelled before the check: nothing
    /// is installed. A cancel once the check has begun is too late, and the
    /// whole, checked map goes in with the user's moved aside, never half.
    #[test]
    fn a_cancel_after_the_body_installs_nothing_and_one_during_the_check_installs_it_whole() {
        use std::cell::Cell;
        let map = empty_map();
        let (dir, own) = folder_with_own_map("map_fetch_cancel_late");
        let url = local_mirror(map.len(), map.clone());
        let after_body = Cell::new(false);
        let is_cancelled = || after_body.get();
        let err = fetch_from(
            &url,
            &request(&dir),
            stall_of(5_000, &is_cancelled),
            &mut |step| {
                if let FetchStep::Downloaded { .. } = step {
                    after_body.set(true);
                }
            },
        )
        .unwrap_err();
        assert_eq!(err, FetchMapError::Cancelled);
        assert_untouched(&dir, &own);

        let in_check = Cell::new(false);
        let is_cancelled = || in_check.get();
        let outcome = fetch_from(
            &url,
            &request(&dir),
            stall_of(5_000, &is_cancelled),
            &mut |step| {
                if step == FetchStep::Checking {
                    in_check.set(true);
                }
            },
        )
        .unwrap();
        assert_eq!(std::fs::read(&outcome.installed).unwrap(), map);
        assert!(outcome.replaced.is_some());
        assert!(!dir.join("dod_test.bsp.part").exists());
    }

    #[test]
    fn each_error_kind_reads_exactly_as_its_catalog_text() {
        let url = "https://example.com/dod/maps/dod_test.bsp";
        let path = PathBuf::from("maps/x.bsp");
        let after = Duration::from_secs(20);
        let cases = [
            (
                FetchMapError::BadName("a b".into()),
                msg::not_a_usable_map_name("a b"),
            ),
            (
                FetchMapError::MirrorNotHttps,
                msg::MAP_MIRRORS_MUST_BE_HTTPS.to_string(),
            ),
            (
                FetchMapError::Stalled {
                    url: url.into(),
                    after,
                },
                DownloadError::Stalled {
                    url: url.into(),
                    after,
                }
                .to_string(),
            ),
            (
                FetchMapError::DownloadFailed("boom: 404".into()),
                "boom: 404".to_string(),
            ),
            (
                FetchMapError::Cancelled,
                DownloadError::Cancelled.to_string(),
            ),
            (
                FetchMapError::UnreadableBsp {
                    url: url.into(),
                    error: "short".into(),
                },
                msg::served_unreadable_bsp(url, "short"),
            ),
            (
                FetchMapError::UnparseableMap {
                    url: url.into(),
                    error: "bad lump".into(),
                },
                msg::served_unparseable_map(url, "bad lump"),
            ),
            (
                FetchMapError::WrongBuild {
                    url: url.into(),
                    got: 0xaa,
                    want: 0xbb,
                },
                msg::served_wrong_build(url, 0xaa, 0xbb),
            ),
            (
                FetchMapError::Io {
                    path: path.clone(),
                    error: "denied".into(),
                },
                msg::labeled(path.display(), "denied"),
            ),
            (
                FetchMapError::MoveAside {
                    target: path.clone(),
                    error: "busy".into(),
                },
                msg::could_not_move_existing_aside(path.display(), "busy"),
            ),
        ];
        for (err, want) in cases {
            assert_eq!(err.to_string(), want, "{err:?}");
        }
        assert_eq!(FetchMapError::Cancelled.to_string(), "cancelled");
    }

    #[test]
    fn only_a_cancel_counts_as_cancelled() {
        assert!(FetchMapError::Cancelled.is_cancelled());
        assert!(!FetchMapError::MirrorNotHttps.is_cancelled());
        assert!(FetchMapError::from(DownloadError::Cancelled).is_cancelled());
        let stalled = DownloadError::Stalled {
            url: "u".into(),
            after: Duration::from_secs(1),
        };
        assert!(!FetchMapError::from(stalled).is_cancelled());
    }

    #[test]
    fn a_refused_name_and_mirror_are_typed() {
        assert_eq!(
            map_url(DEFAULT_MIRROR, "../x").unwrap_err(),
            FetchMapError::BadName("../x".into())
        );
        assert_eq!(
            map_url("http://x/dod/", "dod_anzio").unwrap_err(),
            FetchMapError::MirrorNotHttps
        );
    }
}
