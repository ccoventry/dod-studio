//! Whether HLAE can reach an FFmpeg, which is a different question from whether
//! *we* can.
//!
//! `mirv_movie_ffmpeg` makes HLAE spawn FFmpeg itself, and HLAE does not consult
//! the app's own resolution chain (User Override → Bundled → System Path). Per
//! `<HLAE>/ffmpeg/readme.advancedfx.txt` it looks in exactly two places:
//!
//!   - the path named by `[Ffmpeg] Path=` in `<HLAE>/ffmpeg/ffmpeg.ini`, and
//!   - when the ini gives no path, `<HLAE>/ffmpeg/bin/ffmpeg.exe`.
//!
//! In that order: `COutFFMPEGVideoStream` in HLAE's `shared/AfxOutStreams.cpp`
//! reads the ini first, so a stale ini beats a working bundled binary (#1571).
//!
//! With neither present the feature fails in the least helpful way available: a
//! capture that runs to completion and produces no video. So the state is worth
//! reporting before a batch, not after.
//!
//! **Linking writes a two-line ini rather than copying the binary.** A copy
//! duplicates ~100 MB and creates a second FFmpeg to keep in step with the one
//! Render Studio uses; they drift, and then the two halves of the pipeline
//! encode with different builds.
//!
//! **Somebody else's ini is never overwritten.** HLAE is shared with Source work
//! and other projects, so silently repointing it would break someone else's
//! workflow to fix ours. Where one exists and disagrees, that is reported and
//! left alone — the same discipline `game_config::cfg_scan` applies to the game's own
//! `.cfg` files.
//!
//! What is protected is a *configuration*, not a filename. An ini with no
//! `Path=` in it — empty, or comments only — states nothing, holds no data to
//! lose, and is written over. Refusing there would strand someone behind a file
//! that does nothing, in a folder they usually cannot edit without
//! administrator rights.
//!
//! A file *this app* wrote is a different matter, and is rewritten on request.
//! Treating those as untouchable too would make the first link permanent: change
//! the app's FFmpeg afterwards and HLAE stays pointed at the old one, with no
//! way back through the UI and a folder that usually needs administrator rights
//! to edit by hand. See `docs/direct_to_video_capture.md`.

use std::path::{Path, PathBuf};

const FFMPEG_DIR: &str = "ffmpeg";
const INI_NAME: &str = "ffmpeg.ini";
const BUNDLED_RELATIVE: &str = "bin/ffmpeg.exe";

/// The GoldSrc hook DLL a real HLAE install carries beside its executable, and
/// which `PatcherConfig::build_hlae_process` passes as `-hookDllPath`.
const HOOK_DLL: &str = "AfxHookGoldSrc.dll";

/// The header `link` writes, and the marker `authored_by_us` looks for.
const AUTHORED_MARKER: &str = "Written by dod-studio";
/// The header builds before the rename to DoD Studio (#260) wrote: a file
/// carrying it is ours just the same (#357).
const AUTHORED_MARKER_BEFORE_RENAME: &str = "Written by dod-tools";

/// What HLAE would find if it looked right now.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum HlaeFfmpeg {
    /// A binary sits in HLAE's own folder and no ini names a path, so HLAE
    /// falls back to it and nothing needs doing. An ini that does name a path
    /// wins over it and is `Linked` instead (#1571).
    Bundled { path: PathBuf },
    /// An `ffmpeg.ini` names a path, which HLAE runs whether or not a bundled
    /// binary is also there. `target_exists` is reported separately
    /// because a stale ini pointing at a moved FFmpeg looks configured and is
    /// not — exactly the case a "configured / not configured" boolean would
    /// hide.
    ///
    /// `ours` is whether this file carries the header `link` writes. The
    /// never-overwrite rule protects somebody *else's* configuration; a file
    /// this app wrote is a file it may correct. Without that distinction the
    /// first successful link is permanent, and changing the app's own FFmpeg
    /// afterwards leaves HLAE pointed at the old one with no way back through
    /// the UI — the folder needs administrator rights to delete from, too.
    Linked {
        ini: PathBuf,
        target: PathBuf,
        target_exists: bool,
        ours: bool,
    },
    /// HLAE's ffmpeg folder exists but holds neither. `mirv_movie_ffmpeg` will
    /// produce nothing.
    Missing { folder: PathBuf },
    /// The configured HLAE path does not resolve to an install at all, so this
    /// question cannot be answered yet. Distinct from `Missing`: nothing here
    /// is worth offering to fix.
    NoInstall,
}

impl HlaeFfmpeg {
    /// Whether HLAE would actually find something usable.
    pub fn is_usable(&self) -> bool {
        match self {
            HlaeFfmpeg::Bundled { .. } => true,
            HlaeFfmpeg::Linked { target_exists, .. } => *target_exists,
            _ => false,
        }
    }

    /// Whether offering to link would make sense. False when a binary is
    /// already bundled and working (left alone), when somebody else's
    /// ini is already there, and when there is no install to write into.
    pub fn can_link(&self) -> bool {
        match self {
            HlaeFfmpeg::Missing { .. } => true,
            // Ours to correct — see the `ours` field. This is also the only
            // route back when the app's own FFmpeg changes, since the folder
            // usually needs administrator rights to delete from by hand.
            HlaeFfmpeg::Linked { ours, .. } => *ours,
            _ => false,
        }
    }
}

#[derive(Debug)]
pub enum LinkError {
    /// No HLAE install at the configured path.
    NoInstall,
    /// An `ffmpeg.ini` is already there. Refused rather than overwritten.
    AlreadyLinked {
        ini: PathBuf,
        target: PathBuf,
    },
    /// A binary is already bundled and no ini overrides it: HLAE has a working
    /// answer, which is left alone.
    AlreadyBundled {
        path: PathBuf,
    },
    /// The FFmpeg offered is not a file that exists.
    NoSuchFfmpeg {
        path: PathBuf,
    },
    /// It exists and it is not FFmpeg. `ffplay.exe` and `ffprobe.exe` live in
    /// the same folder and are a misclick apart in a file picker.
    NotFfmpeg {
        why: String,
    },
    /// HLAE's folder is not writable by this process. HLAE ships as a zip as
    /// well as an installer, so it can live anywhere and how often this happens
    /// is not known — but a protected location is a real enough possibility to
    /// route through rather than report as a raw OS error. See `link_elevated`.
    NeedsElevation {
        ini: PathBuf,
    },
    /// The elevated write was declined at the UAC prompt, or failed.
    ElevationRefused,
    Io(std::io::Error),
}

impl std::fmt::Display for LinkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LinkError::NoInstall => write!(f, "no HLAE install at the configured path"),
            LinkError::AlreadyLinked { ini, target } => write!(
                f,
                "{} already points at {} — left alone, since HLAE is shared with other projects",
                ini.display(),
                target.display()
            ),
            LinkError::AlreadyBundled { path } => write!(
                f,
                "HLAE already has its own FFmpeg at {} — left alone, since it works",
                path.display()
            ),
            LinkError::NoSuchFfmpeg { path } => {
                write!(f, "no FFmpeg at {}", path.display())
            }
            LinkError::NotFfmpeg { why } => write!(f, "{}", why),
            LinkError::NeedsElevation { ini } => write!(
                f,
                "{} is not writable without administrator rights",
                ini.display()
            ),
            LinkError::ElevationRefused => {
                write!(f, "the administrator prompt was declined or failed")
            }
            LinkError::Io(e) => write!(f, "{}", e),
        }
    }
}

/// HLAE's `ffmpeg` folder, given the path to `HLAE.exe`.
///
/// The configured value names the executable, not the folder — the same
/// convention `game_path` follows, and the same trap: reading it as a directory
/// resolves one level too high and silently looks somewhere else.
pub fn ffmpeg_dir(hlae_exe: &Path) -> Option<PathBuf> {
    // The executable itself has to be there. Checking only the parent would
    // accept a path whose folder happens to exist — a typo'd exe name, or the
    // folder typed in place of the exe — and then offer to write an ini into
    // somewhere that is not an HLAE install at all.
    if !hlae_exe.is_file() {
        return None;
    }
    Some(hlae_exe.parent()?.join(FFMPEG_DIR))
}

/// The hook DLL the capture pipeline passes as `-hookDllPath`, when it is not
/// beside the chosen executable.
///
/// This is how "is that really HLAE?" gets answered, and it is a better question
/// than it first looks. The obvious alternative is reading the executable's
/// embedded version metadata — HLAE's says `OriginalFilename: hlae.exe` — but
/// that only confirms what the *file* calls itself, and it needs `unsafe` FFI
/// into `version.dll` to read. This checks what the pipeline actually consumes:
/// `PatcherConfig::build_hlae_process` derives exactly this path and hands it to
/// HLAE, so if the DLL is not here, a capture cannot work no matter what the exe
/// is named.
///
/// It also catches a case metadata cannot: a genuine `HLAE.exe` whose
/// `AfxHookGoldSrc.dll` has been deleted or quarantined by antivirus. Metadata
/// would approve that install and the capture would fail anyway.
///
/// The one thing it misses is a renamed `hlae.exe` sitting in a real HLAE folder
/// — which is harmless, because everything the pipeline needs is still there.
///
/// Advisory. `None` means "nothing to say", and a result is reported rather than
/// enforced.
pub fn missing_hook_dll(hlae_exe: &Path) -> Option<PathBuf> {
    // Derived the same way `PatcherConfig::build_hlae_process` derives it, so
    // this cannot pass while the launch argument points somewhere else.
    let dll = hlae_exe.parent()?.join(HOOK_DLL);
    if dll.is_file() { None } else { Some(dll) }
}

pub fn detect(hlae_exe: &Path) -> HlaeFfmpeg {
    let Some(folder) = ffmpeg_dir(hlae_exe) else {
        return HlaeFfmpeg::NoInstall;
    };

    // HLAE reads the ini first and falls back to the bundled binary only when
    // the ini gives no path (#1571), so a stale ini is a problem even with a
    // working binary beside it.
    let ini = folder.join(INI_NAME);
    if let Ok(bytes) = std::fs::read(&ini) {
        // Lossy: HLAE reads the file as ANSI, so a non-UTF-8 byte elsewhere in
        // it must not hide a readable `Path=`.
        let body = String::from_utf8_lossy(&bytes);
        if let Some(target) = parse_ini_path(&body) {
            let target_exists = target.is_file();
            return HlaeFfmpeg::Linked {
                ini,
                target,
                target_exists,
                ours: authored_by_us(&body),
            };
        }
    }

    let bundled = folder.join(BUNDLED_RELATIVE);
    if bundled.is_file() {
        return HlaeFfmpeg::Bundled { path: bundled };
    }

    HlaeFfmpeg::Missing { folder }
}

/// Whether this `ffmpeg.ini` is one `link` wrote.
///
/// A header match is the whole test, and it is deliberately not proof: somebody
/// can edit the path under our header and we would then treat their edit as
/// ours to replace. That is why replacing is never silent — the caller reports
/// what the old target was. The alternative, treating every existing file as
/// untouchable, makes the first link permanent and leaves no way to re-point
/// HLAE after changing the app's FFmpeg.
fn authored_by_us(body: &str) -> bool {
    body.contains(AUTHORED_MARKER) || body.contains(AUTHORED_MARKER_BEFORE_RENAME)
}

/// Points HLAE at `ffmpeg_exe` by writing `ffmpeg.ini`.
///
/// Refuses rather than overwrites whenever HLAE already has an answer, so this
/// can never take a working setup away from whatever else uses this install.
pub fn link(hlae_exe: &Path, ffmpeg_exe: &Path) -> Result<PathBuf, LinkError> {
    check_is_ffmpeg(ffmpeg_exe)?;
    write_link(hlae_exe, ffmpeg_exe)
}

/// Existing is not the same as being FFmpeg. `ffplay.exe` and `ffprobe.exe` sit
/// in the same folder and are one misclick away in a file picker; either would
/// give HLAE a program that cannot record.
fn check_is_ffmpeg(ffmpeg_exe: &Path) -> Result<(), LinkError> {
    if !ffmpeg_exe.is_file() {
        return Err(LinkError::NoSuchFfmpeg {
            path: ffmpeg_exe.to_path_buf(),
        });
    }
    verify_is_ffmpeg(ffmpeg_exe)
        .map(|_| ())
        .map_err(|why| LinkError::NotFfmpeg { why })
}

/// The ini half, split out from the check above so the rules about *which files
/// may be written* can be tested without needing a working FFmpeg on the
/// machine running the tests. Everything public goes through `link`.
fn write_link(hlae_exe: &Path, ffmpeg_exe: &Path) -> Result<PathBuf, LinkError> {
    match detect(hlae_exe) {
        HlaeFfmpeg::NoInstall => return Err(LinkError::NoInstall),
        HlaeFfmpeg::Bundled { path } => return Err(LinkError::AlreadyBundled { path }),
        // Somebody else wrote it: left alone. Ours: replaced, since the
        // alternative is that the first link is permanent and the folder
        // usually cannot be edited by hand without administrator rights.
        HlaeFfmpeg::Linked {
            ini, target, ours, ..
        } if !ours => return Err(LinkError::AlreadyLinked { ini, target }),
        HlaeFfmpeg::Linked { .. } | HlaeFfmpeg::Missing { .. } => {}
    }

    let folder = ffmpeg_dir(hlae_exe).ok_or(LinkError::NoInstall)?;
    let ini = folder.join(INI_NAME);
    let body = ini_body(ffmpeg_exe);

    if let Err(e) = std::fs::create_dir_all(&folder).and_then(|_| std::fs::write(&ini, &body)) {
        // HLAE can live anywhere — it ships as a zip as well as an installer —
        // so a protected location is one real possibility among several rather
        // than a known majority. Reported as its own case either way, so the
        // caller can offer the elevated route instead of showing somebody an
        // "Access is denied. (os error 5)" and leaving them there.
        if e.kind() == std::io::ErrorKind::PermissionDenied {
            return Err(LinkError::NeedsElevation { ini });
        }
        return Err(LinkError::Io(e));
    }
    Ok(ini)
}

/// The readme's own format. The comment is for whoever opens this months from
/// now wondering where it came from.
fn ini_body(ffmpeg_exe: &Path) -> String {
    format!(
        "; Written by dod-studio so HLAE's mirv_movie_ffmpeg can find FFmpeg.\n\
         ; Delete this file to undo it. dod-studio may rewrite a file carrying\n\
         ; this header, and will never touch one that does not.\n\
         [Ffmpeg]\n\
         Path={}\n",
        ffmpeg_exe.display()
    )
}

/// The same write, through a UAC prompt.
///
/// Only for the `NeedsElevation` case. Every refusal `link` makes is re-checked
/// here first, so elevation can never be used to get around the never-overwrite
/// rule — it buys permission to write, not permission to clobber.
///
/// The paths are baked into a script file rather than passed as arguments.
/// `Start-Process -ArgumentList` re-quotes what it is given, and these are
/// user-supplied paths that routinely contain spaces and can contain quotes, so
/// argument-passing is where this would break or worse. A script with no
/// arguments has nothing to re-quote.
#[cfg(windows)]
pub fn link_elevated(hlae_exe: &Path, ffmpeg_exe: &Path) -> Result<PathBuf, LinkError> {
    use std::os::windows::process::CommandExt;

    check_is_ffmpeg(ffmpeg_exe)?;
    match detect(hlae_exe) {
        HlaeFfmpeg::NoInstall => return Err(LinkError::NoInstall),
        HlaeFfmpeg::Bundled { path } => return Err(LinkError::AlreadyBundled { path }),
        // Somebody else wrote it: left alone. Ours: replaced, since the
        // alternative is that the first link is permanent and the folder
        // usually cannot be edited by hand without administrator rights.
        HlaeFfmpeg::Linked {
            ini, target, ours, ..
        } if !ours => return Err(LinkError::AlreadyLinked { ini, target }),
        HlaeFfmpeg::Linked { .. } | HlaeFfmpeg::Missing { .. } => {}
    }

    let ini = ffmpeg_dir(hlae_exe)
        .ok_or(LinkError::NoInstall)?
        .join(INI_NAME);

    let scratch = std::env::temp_dir().join("dodstudio_hlae_ffmpeg");
    std::fs::create_dir_all(&scratch).map_err(LinkError::Io)?;
    let staged = scratch.join(INI_NAME);
    std::fs::write(&staged, ini_body(ffmpeg_exe)).map_err(LinkError::Io)?;

    let script = scratch.join("link.ps1");
    std::fs::write(
        &script,
        format!(
            "$ErrorActionPreference = 'Stop'\n\
             New-Item -ItemType Directory -Force -Path {} | Out-Null\n\
             Copy-Item -LiteralPath {} -Destination {} -Force\n",
            ps_literal(ini.parent().unwrap_or(&scratch)),
            ps_literal(&staged),
            ps_literal(&ini),
        ),
    )
    .map_err(LinkError::Io)?;

    let status = std::process::Command::new("powershell")
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &format!(
                "Start-Process -FilePath 'powershell' -Verb RunAs -Wait -WindowStyle Hidden \
                 -ArgumentList @('-NoProfile','-ExecutionPolicy','Bypass','-File',{})",
                ps_literal(&script)
            ),
        ])
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .status()
        .map_err(LinkError::Io)?;

    // Both checks are load-bearing, and measured rather than assumed:
    //
    //   - A declined UAC prompt makes `Start-Process` itself fail to launch,
    //     and that does surface — the outer PowerShell exits 1.
    //   - A failure *inside* the elevated script does NOT. `-Wait` waits for
    //     the process without propagating its exit code, so a script that
    //     throws still leaves the outer PowerShell exiting 0.
    //
    // So the exit code alone would report success for a copy that failed. The
    // file landing is the only thing worth trusting, and it is what decides.
    if !status.success() || !ini.is_file() {
        return Err(LinkError::ElevationRefused);
    }
    Ok(ini)
}

#[cfg(not(windows))]
pub fn link_elevated(_hlae_exe: &Path, _ffmpeg_exe: &Path) -> Result<PathBuf, LinkError> {
    Err(LinkError::ElevationRefused)
}

/// A path as a single-quoted PowerShell string literal. Inside single quotes
/// PowerShell expands nothing at all, so doubling the quote character is the
/// whole escape.
fn ps_literal(path: &Path) -> String {
    format!("'{}'", path.display().to_string().replace('\'', "''"))
}

/// An absolute path for the FFmpeg the app itself would use.
///
/// Render Studio's config stores a bare `"ffmpeg"` to mean "whatever is on
/// PATH", which HLAE cannot act on — its ini needs a real path — so that case
/// is resolved here rather than written through as-is.
pub fn resolve_absolute(configured: &str) -> Option<PathBuf> {
    let trimmed = configured.trim();
    if trimmed.is_empty() {
        return None;
    }

    let direct = Path::new(trimmed);
    if direct.is_file() {
        return Some(
            std::fs::canonicalize(direct)
                .ok()
                .map(|p| strip_extended_prefix(&p))
                .unwrap_or_else(|| direct.to_path_buf()),
        );
    }
    if direct.components().count() > 1 {
        // A path was given and it is not there. Searching PATH for its file
        // name would silently substitute a different binary.
        return None;
    }

    search_path(trimmed)
}

fn search_path(name: &str) -> Option<PathBuf> {
    let candidates: Vec<String> = if cfg!(windows) && !name.to_ascii_lowercase().ends_with(".exe") {
        vec![format!("{}.exe", name), name.to_string()]
    } else {
        vec![name.to_string()]
    };

    for dir in std::env::split_paths(&std::env::var_os("PATH")?) {
        for candidate in &candidates {
            let full = dir.join(candidate);
            if full.is_file() {
                return Some(
                    std::fs::canonicalize(&full)
                        .ok()
                        .map(|p| strip_extended_prefix(&p))
                        .unwrap_or(full),
                );
            }
        }
    }
    None
}

/// Whether a file's name says FFmpeg: its stem has `ffmpeg` in it, any case.
/// `ffplay.exe` and `ffprobe.exe` don't.
fn named_like_ffmpeg(exe: &Path) -> bool {
    exe.file_stem()
        .map(|s| s.to_string_lossy().to_lowercase().contains("ffmpeg"))
        .unwrap_or(false)
}

/// Whether an executable is actually FFmpeg, by asking it.
///
/// "It exists" is not the same question. `ffplay.exe` and `ffprobe.exe` ship in
/// the same folder as `ffmpeg.exe` and are one misclick apart in a file picker;
/// both exist, neither will do. Writing one into HLAE's ini produces a capture
/// that spawns the wrong program and records nothing, which is the same silent
/// failure this whole module exists to prevent.
///
/// The name is not enough either — something else named `ffmpeg.exe` is still
/// not FFmpeg. So it is asked: every FFmpeg tool prints `<toolname> version
/// ...` as its first line, which distinguishes them from each other as well as
/// from anything that is not FFmpeg at all.
///
/// Asking means starting it, though, and this runs on whatever the user
/// picked: `HLAE.exe` picked by mistake opened HLAE. So only a file whose name
/// says FFmpeg (`ffmpeg.exe`, `ffmpeg-7.1.exe`) is started; anything else is
/// refused by name without running.
///
/// Returns the version banner on success, so a caller can show what it found.
pub fn verify_is_ffmpeg(exe: &Path) -> Result<String, String> {
    if !exe.is_file() {
        return Err(crate::messages::not_a_file(exe.display()));
    }
    if !named_like_ffmpeg(exe) {
        let name = exe.file_name().map(|n| n.to_string_lossy().into_owned());
        return Err(crate::messages::not_named_ffmpeg(
            name.as_deref().unwrap_or_default(),
        ));
    }

    let mut cmd = std::process::Command::new(exe);
    cmd.arg("-version")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| crate::messages::could_not_run(exe.display(), e))?;

    // Bounded rather than a blocking wait: this runs on a user-chosen
    // executable, and one that never exits must not hang the caller.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(16));
            }
            Ok(None) => {
                let _ = child.kill();
                return Err(crate::messages::did_not_respond_to_version_flag(
                    exe.display(),
                ));
            }
            Err(e) => return Err(e.to_string()),
        }
    }

    let mut banner = String::new();
    if let Some(mut out) = child.stdout.take() {
        use std::io::Read;
        let mut buf = Vec::new();
        let _ = out.read_to_end(&mut buf);
        banner = String::from_utf8_lossy(&buf)
            .lines()
            .next()
            .unwrap_or("")
            .trim()
            .to_string();
    }

    if banner.to_ascii_lowercase().starts_with("ffmpeg version") {
        Ok(banner)
    } else if banner.is_empty() {
        Err(crate::messages::did_not_identify_as_ffmpeg(exe.display()))
    } else {
        // Naming what it actually is beats "invalid": the usual mistake is
        // picking a sibling tool, and saying which one points straight at the
        // fix.
        Err(crate::messages::reports_itself_as(exe.display(), &banner))
    }
}

/// Whether two paths name the same executable.
///
/// Exists because "HLAE is pointed somewhere" and "HLAE is pointed at the same
/// FFmpeg Render Studio uses" are different questions, and only the second one
/// keeps both halves of the pipeline encoding with the same build. That was the
/// stated reason for writing an ini instead of copying the binary, so it is
/// worth actually checking rather than assuming it stays true.
///
/// Compared case-insensitively: Windows paths are, and a link written from a
/// differently-cased spelling of the same file is not a disagreement.
pub fn same_file(a: &Path, b: &Path) -> bool {
    let normal = |p: &Path| {
        strip_extended_prefix(&std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()))
            .to_string_lossy()
            .to_lowercase()
    };
    normal(a) == normal(b)
}

/// Drops Windows' `\\?\` extended-length prefix.
///
/// `std::fs::canonicalize` always adds it, and the result is a path that is
/// correct, ugly, and not universally accepted — it turns off the path
/// normalisation a lot of software assumes, so the programs that choke on it do
/// so at the point of use rather than when the path is stored. This value is
/// handed to HLAE to spawn a process with, and HLAE's own readme documents a
/// plain `C:\...\ffmpeg.exe`, so there is nothing to gain by keeping it and a
/// silent launch failure to lose.
///
/// `\\?\UNC\server\share` is the network form and maps back to `\\server\share`.
fn strip_extended_prefix(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) => match rest.strip_prefix("UNC\\") {
            Some(unc) => PathBuf::from(format!(r"\\{}", unc)),
            None => PathBuf::from(rest),
        },
        None => path.to_path_buf(),
    }
}

/// HLAE's `GetPrivateProfileStringW` limit: a longer value is ignored.
const MAX_PATH: usize = 260;

/// The `[Ffmpeg] Path=` value from an `ffmpeg.ini`, if HLAE would use one.
///
/// Follows what HLAE's `GetPrivateProfileStringW("Ffmpeg", "Path", ...)` does:
/// the section and key match in any case, only a key inside `[Ffmpeg]` counts
/// (a `Path=` under another section is not HLAE's), `;` starts a comment line,
/// a pair of quotes around the value is dropped, and an empty or longer than
/// `MAX_PATH` value means "no path", so HLAE falls back to its bundled binary.
/// A UTF-8 byte-order mark spoils the first line the same way it does for HLAE,
/// since that file is read as ANSI. Anything unrecognised reads as "no answer"
/// rather than an error: this reports on somebody else's file.
fn parse_ini_path(body: &str) -> Option<PathBuf> {
    let mut in_ffmpeg = false;
    for line in body.lines() {
        let line = line.trim();
        if line.starts_with(';') {
            continue;
        }
        if let Some(section) = line.strip_prefix('[').and_then(|l| l.split_once(']')) {
            in_ffmpeg = section.0.trim().eq_ignore_ascii_case("ffmpeg");
            continue;
        }
        if !in_ffmpeg {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim().eq_ignore_ascii_case("path") {
            let value = value.trim();
            let value = value
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .unwrap_or(value);
            // First `Path=` wins, as in HLAE: an empty one is its answer too.
            return (!value.is_empty() && value.chars().count() <= MAX_PATH)
                .then(|| PathBuf::from(value));
        }
    }
    None
}

#[cfg(test)]
#[path = "hlae_ffmpeg_tests.rs"]
mod tests;
