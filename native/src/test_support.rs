//! Shared helpers for this crate's own unit tests.
//!
//! Only [`Scratch`] so far, which exists because the old pattern leaked a
//! directory into `%TEMP%` on every `cargo test` run:
//!
//! ```ignore
//! let dir = std::env::temp_dir().join(format!("dod_thing_{}", std::process::id()));
//! let _ = std::fs::remove_dir_all(&dir);   // clears a *previous* run
//! std::fs::create_dir_all(&dir).unwrap();
//! // ... and nothing removes it
//! ```
//!
//! Clearing on entry is right — it is what makes each test deterministic — but
//! it only ever reclaims the directory belonging to a run with the *same* pid.
//! The next `cargo test` gets a different pid and a fresh directory, and the
//! old one is orphaned for good. 10,422 of them had accumulated by the time
//! anyone looked ([issue #253]).
//!
//! A trailing `remove_dir_all` would not have been enough either: a test that
//! panics never reaches it, and a panicking test is exactly the one that leaves
//! the most behind. Hence a guard with a `Drop`, which the unwinder runs.
//!
//! [issue #253]: https://github.com/ccoventry/dod-studio/issues/253

pub(crate) mod http_server;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lock_recover::lock_or_recover;

/// A temporary directory that empties itself on the way in and removes itself
/// on the way out.
///
/// Hold it for the whole test — `let _dir = Scratch::new(...)` rather than
/// `let _ = Scratch::new(...)`, which drops it immediately and deletes the
/// directory before the test has used it.
pub(crate) struct Scratch {
    path: PathBuf,
}

impl Scratch {
    /// `<temp>/dod_<tag>_<pid>`, emptied and created.
    ///
    /// The pid keeps two concurrently-running test binaries apart; within one
    /// binary the tag belongs to one test, and [`claim`] fails a second test
    /// that asks for it.
    pub(crate) fn new(tag: impl std::fmt::Display) -> Self {
        Self::at(tagged_path(&tag.to_string()))
    }

    /// Takes over an arbitrary path, for the handful of tests that need an
    /// exact one. Creates it if it does not exist.
    pub(crate) fn at(path: PathBuf) -> Self {
        // Clearing on entry stays, and is not redundant with the `Drop`: it is
        // what makes a directory left behind by a *previous* build -- one from
        // before this guard existed, or from a hard-killed test process --
        // recoverable rather than permanently poisoning the next run.
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("could not create the scratch directory");
        Self { path }
    }

    /// A path that is deliberately *not* created, for a test that needs a
    /// name nothing exists at. Still removed on drop, in case the code under
    /// test creates it.
    pub(crate) fn absent(tag: impl std::fmt::Display) -> Self {
        let path = tagged_path(&tag.to_string());
        let _ = std::fs::remove_dir_all(&path);
        Self { path }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

/// `<temp>/dod_<tag>_<pid>`, once [`claim`] has given `tag` to this test.
fn tagged_path(tag: &str) -> PathBuf {
    claim(tag);
    std::env::temp_dir().join(format!("dod_{tag}_{}", std::process::id()))
}

/// The test that first asked for each tag in this test binary.
static TAG_OWNERS: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

/// Gives `tag` to the running test, or fails it when another test already
/// has it. Two tests on one tag share one folder, and whichever starts second
/// empties it under the other: a failure only when the two happen to run at
/// once (a planned-kills test's "the golden batch builds: NotFound", found in
/// #2413's CI). Failing on the second ask, whenever it comes, makes a shared
/// tag fail every run, naming both tests. Only a test's own thread is
/// checked: libtest names it after the test's path, which holds `::` since
/// every test sits in a module. Any other thread a test starts is not
/// checked, whether it has no name (`std::thread::spawn`, `thread::scope`) or
/// one of its own (`worker`, tokio's `tokio-rt-worker`), since that name is
/// no test's. One test may ask for its own tag again, as a loop does.
fn claim(tag: &str) {
    let Some(test) = std::thread::current()
        .name()
        .filter(|name| name.contains("::"))
        .map(str::to_owned)
    else {
        return;
    };
    let owner = lock_or_recover(&TAG_OWNERS)
        .entry(tag.to_owned())
        .or_insert_with(|| test.clone())
        .clone();
    assert!(
        owner == test,
        "scratch tag `{tag}` is used by both `{owner}` and `{test}`: run at once, one empties the other's folder, so give each test its own tag"
    );
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // Ignored rather than unwrapped: a `Drop` that panics while the thread
        // is already unwinding from a failed assertion aborts the process, and
        // would replace the assertion's message with a much less useful one.
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// So a `Scratch` can be passed anywhere a `&Path` is wanted, exactly as the
/// `PathBuf` it replaced could. `PathBuf` itself derefs to `Path`, so this is
/// the same relationship, and it is what keeps the call sites unchanged.
impl std::ops::Deref for Scratch {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.path
    }
}

impl AsRef<Path> for Scratch {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

/// A `sound.wav` HLAE finished, 100 bytes long: a 44-byte header and the 56
/// bytes of silence its `data` size says. Anything shorter than a header reads
/// as a recording that was cut off (`hlcr::take_length`).
pub(crate) fn whole_sound() -> Vec<u8> {
    let mut wav = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
    for field in [16u32, 1 | (1 << 16), 1000, 1000, 1 | (8 << 16)] {
        wav.extend_from_slice(&field.to_le_bytes());
    }
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&56u32.to_le_bytes());
    wav.resize(100, 0);
    wav
}

/// A game folder laid out as the engine expects: `hl.exe` with `dod/`
/// beside it. Returns the path to the exe, and the guard the caller must
/// hold -- dropping it here would delete the folder before it was read.
pub(crate) fn fake_game(
    tag: &str,
    config_cfg: &str,
    movie_cfg: Option<&str>,
) -> (Scratch, std::path::PathBuf) {
    let root = Scratch::new(format_args!("fov_cfg_{tag}"));
    let dod = root.join("dod");
    std::fs::create_dir_all(&dod).unwrap();
    std::fs::write(dod.join("config.cfg"), config_cfg).unwrap();
    if let Some(movie) = movie_cfg {
        std::fs::write(dod.join("movie.cfg"), movie).unwrap();
    }
    let exe = root.join("hl.exe");
    std::fs::write(&exe, b"").unwrap();
    (root, exe)
}

/// `test-fixtures/ci_fixture.dem`, a real recording CI carries.
pub(crate) fn ci_fixture() -> Vec<u8> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../test-fixtures/ci_fixture.dem"
    );
    std::fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// `ci_fixture.dem` with its directory count zeroed and every frame whole
/// (#2148).
pub(crate) fn ci_fixture_with_an_empty_directory() -> Vec<u8> {
    let mut bytes = ci_fixture();
    let directory = usize::try_from(dod::le::i32_at(&bytes, 540).unwrap()).unwrap();
    bytes[directory..directory + 4].copy_from_slice(&0i32.to_le_bytes());
    bytes
}

/// A split's error for the demo in `bytes`: where it breaks, and to repair it.
pub(crate) fn asks_for_repair(bytes: &[u8]) -> String {
    let hole = analysis::repair::find_first_hole(bytes).expect("a break to repair");
    crate::messages::repair::split_needs_repair(&analysis::integrity::clock(hole.after_secs))
}

/// The CI fixture recorded as a demo of two maps: its whole playback, then
/// its signon again, as a level change re-sends it, and the first `second`
/// seconds of its playback as the next map, on the clock after the first's.
/// With `closing_at_zero` the playback entry closes on a frame stamped 0 s,
/// as a repair of a cut-off demo wrote it before #2368; otherwise on the
/// last frame's clock, as the game closes one.
pub(crate) fn two_map_demo(second: f32, closing_at_zero: bool) -> Vec<u8> {
    use crate::demo_split::next_section;
    use dem::types::{Frame, FrameData};
    let bytes = ci_fixture();
    let mut demo = dem::open_demo_from_bytes(&bytes).unwrap();
    let is_body =
        |f: &Frame| !matches!(f.frame_data, FrameData::NextSection | FrameData::DemoStart);
    let signon: Vec<Frame> = demo.directory.entries[0]
        .frames
        .iter()
        .filter(|f| is_body(f))
        .cloned()
        .collect();
    let playback = &demo.directory.entries[1].frames;
    let mut frames: Vec<Frame> = playback
        .iter()
        .filter(|f| !matches!(f.frame_data, FrameData::NextSection))
        .cloned()
        .collect();
    let body: Vec<Frame> = playback.iter().filter(|f| is_body(f)).cloned().collect();
    let (t0, n0) = (body[0].time, body[0].frame);
    let (t_end, n_end) = frames.last().map(|f| (f.time, f.frame)).unwrap();
    frames.extend(signon.into_iter().map(|mut f| {
        f.time = t_end;
        f.frame = n_end;
        f
    }));
    frames.extend(
        body.into_iter()
            .filter(|f| f.time - t0 <= second)
            .map(|mut f| {
                f.time = t_end + (f.time - t0);
                f.frame = n_end + (f.frame - n0);
                f
            }),
    );
    let (t_last, n_last) = frames.last().map(|f| (f.time, f.frame)).unwrap();
    frames.push(if closing_at_zero {
        next_section(0.0, 0)
    } else {
        next_section(t_last, n_last)
    });
    let e = &mut demo.directory.entries[1];
    e.frame_count = frames.len() as i32;
    e.track_time = t_last;
    e.frames = frames;
    demo.write_to_bytes_reusing_source_cancellable(&bytes, &|| false)
        .unwrap()
        .unwrap()
}

/// `bytes` as `two.dem` in a scratch folder of its own, for a split to
/// write next to: (the folder, the demo).
pub(crate) fn demo_in_own_folder(name: &str, bytes: &[u8]) -> (Scratch, std::path::PathBuf) {
    let dir = Scratch::new(name);
    let demo = dir.path().join("two.dem");
    std::fs::write(&demo, bytes).unwrap();
    (dir, demo)
}

/// `ci_fixture.dem` with a second `entity_state_t` description in its last
/// network frame, carrying `weapon_data_t`'s fields: a demo whose table for one
/// struct changes mid-file. It parses, but every entity delta re-encoded with
/// the table the parse ended on lacks its fields, so writing it fails (#1510).
/// `dem`'s own tests build the same file (`write_error.rs`).
pub(crate) fn ci_fixture_with_a_table_changed_at_the_end() -> Vec<u8> {
    use dem::types::{EngineMessage, FrameData, MessageData, NetMessage};

    let mut demo = dem::open_demo_from_bytes(&ci_fixture()).unwrap();
    let described = |m: &NetMessage| match m {
        NetMessage::EngineMessage(e) => match &**e {
            EngineMessage::SvcDeltaDescription(d) if d.name == b"weapon_data_t\0" => {
                Some(d.clone())
            }
            _ => None,
        },
        _ => None,
    };
    let mut entity_state = demo
        .directory
        .entries
        .iter()
        .flat_map(|e| &e.frames)
        .find_map(|frame| match &frame.frame_data {
            FrameData::NetworkMessage(network) => match &network.1.messages {
                MessageData::Parsed(messages) => messages.iter().find_map(described),
                _ => None,
            },
            _ => None,
        })
        .expect("the fixture describes weapon_data_t");
    entity_state.name = b"entity_state_t\0".to_vec();

    let last = demo
        .directory
        .entries
        .iter_mut()
        .flat_map(|e| e.frames.iter_mut())
        .filter_map(|frame| match &mut frame.frame_data {
            FrameData::NetworkMessage(network) => Some(&mut network.1),
            _ => None,
        })
        .last()
        .expect("the fixture has network frames");
    if let MessageData::Parsed(messages) = last.messages_mut() {
        messages.push(NetMessage::EngineMessage(Box::new(
            EngineMessage::SvcDeltaDescription(entity_state),
        )));
    }
    demo.write_to_bytes().unwrap()
}

/// The variable that names FFmpeg for every test that runs one (#2019).
const TEST_FFMPEG_VAR: &str = "DODSTUDIO_TEST_FFMPEG";

/// The segment and render tests' old name for [`TEST_FFMPEG_VAR`], still read
/// when that one is unset, with a warning, so a PC set up for them keeps
/// running them.
const OLD_TEST_FFMPEG_VAR: &str = "DOD_FFMPEG";

/// FFmpeg for the tests that need it: `DODSTUDIO_TEST_FFMPEG`, else the old
/// `DOD_FFMPEG`, else `ffmpeg` on PATH. `None` when neither variable is set
/// and no `ffmpeg` runs, and those tests skip (pass). Panics when a variable
/// names an FFmpeg that doesn't run: whoever set it meant the tests to check
/// something.
pub(crate) fn test_ffmpeg() -> Option<PathBuf> {
    let set = set_test_ffmpeg(
        std::env::var_os(TEST_FFMPEG_VAR).map(PathBuf::from),
        std::env::var_os(OLD_TEST_FFMPEG_VAR).map(PathBuf::from),
    );
    if let Some((OLD_TEST_FFMPEG_VAR, _)) = &set {
        warn_old_test_ffmpeg_name();
    }
    choose_test_ffmpeg(set, |program| {
        std::process::Command::new(program)
            .arg("-version")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    })
}

/// Says once per test run that [`OLD_TEST_FFMPEG_VAR`] is the old name. It
/// writes to stderr itself: the test harness captures `eprintln!`, so that line
/// would show only when a test failed.
fn warn_old_test_ffmpeg_name() {
    static WARNED: std::sync::Once = std::sync::Once::new();
    WARNED.call_once(|| {
        let line = format!(
            "{OLD_TEST_FFMPEG_VAR} is the old name for {TEST_FFMPEG_VAR}: set {TEST_FFMPEG_VAR} instead\n"
        );
        // A warning that can't be written changes no test's result.
        let _ = std::io::Write::write_all(&mut std::io::stderr(), line.as_bytes());
    });
}

/// [`test_ffmpeg`] for an `#[ignore]`d test that can't run without FFmpeg:
/// panics, naming the variable to set, when there is none.
pub(crate) fn required_test_ffmpeg() -> PathBuf {
    test_ffmpeg().unwrap_or_else(|| panic!("{}", missing_test_ffmpeg_message()))
}

/// What [`required_test_ffmpeg`] says when it finds no FFmpeg.
fn missing_test_ffmpeg_message() -> String {
    format!("no FFmpeg: set {TEST_FFMPEG_VAR} to ffmpeg.exe's path, or put ffmpeg on PATH")
}

/// The longest one FFmpeg step of a test may take: each takes seconds. FFmpeg
/// 8.1 has hung in some of them on CI, and past this the test says which
/// instead of holding the runner for its 30 minutes.
pub(crate) const FFMPEG_TEST_LIMIT: Duration = Duration::from_secs(120);

/// Runs `cmd` with nothing on its stdin and expects it to succeed. One that is
/// still going after `limit` is ended and named, so a hung FFmpeg fails its
/// test instead of holding the whole run.
pub(crate) fn run_in_time(cmd: &mut std::process::Command, limit: Duration) {
    let out = output_in_time(cmd, limit);
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{}: {cmd:?}: {said}", out.status);
}

/// [`run_in_time`] for a test that wants what `cmd` printed, or takes any
/// exit. The panic that names a hung one has its last line and its time.
pub(crate) fn output_in_time(
    cmd: &mut std::process::Command,
    limit: Duration,
) -> std::process::Output {
    use std::process::Stdio;
    let started = std::time::Instant::now();
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| panic!("{cmd:?} didn't start: {e}"));
    let stdout = read_aside(child.stdout.take().expect("stdout is piped"));
    let stderr = read_aside(child.stderr.take().expect("stderr is piped"));
    let status = loop {
        if let Some(status) = child.try_wait().expect("the child's state can be read") {
            break status;
        }
        if started.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            let last_line = |(said, _): &Aside| {
                let said = lock_or_recover(said);
                let text = String::from_utf8_lossy(&said).trim_end().to_string();
                text.lines().last().unwrap_or("nothing").to_string()
            };
            panic!(
                "still running after {:.1} s (the limit is {limit:?}): {cmd:?}, last printed {} and as errors {}",
                started.elapsed().as_secs_f64(),
                last_line(&stdout),
                last_line(&stderr)
            );
        }
        std::thread::sleep(Duration::from_millis(16));
    };
    let all = |(said, reader): Aside| {
        reader.join().expect("the pipe's reader doesn't panic");
        std::mem::take(&mut *lock_or_recover(&said))
    };
    std::process::Output {
        status,
        stdout: all(stdout),
        stderr: all(stderr),
    }
}

/// What a pipe has given so far, and the thread that reads it to its end.
type Aside = (Arc<Mutex<Vec<u8>>>, std::thread::JoinHandle<()>);

fn read_aside(mut pipe: impl std::io::Read + Send + 'static) -> Aside {
    let said = Arc::new(Mutex::new(Vec::new()));
    let into = Arc::clone(&said);
    let reader = std::thread::spawn(move || {
        let mut chunk = [0u8; 8192];
        while let Ok(n) = pipe.read(&mut chunk) {
            if n == 0 {
                return;
            }
            lock_or_recover(&into).extend_from_slice(&chunk[..n]);
        }
    });
    (said, reader)
}

/// Awaits `work`, Studio's own FFmpeg runs, for [`FFMPEG_TEST_LIMIT`] at most.
/// The panic past it names the FFmpegs still going (a render, which segment,
/// the join) with their last report and how long each has run.
pub(crate) async fn ends_in_time<T>(work: impl Future<Output = T>) -> T {
    ends_within(FFMPEG_TEST_LIMIT, work).await
}

/// [`ends_in_time`] with its limit.
pub(crate) async fn ends_within<T>(limit: Duration, work: impl Future<Output = T>) -> T {
    // Pinned here, not given away: the runs are on the list until it drops.
    let mut work = std::pin::pin!(work);
    match tokio::time::timeout(limit, work.as_mut()).await {
        Ok(done) => done,
        Err(_) => panic!(
            "not over after {limit:?}; still going: {}",
            crate::hlcr::ffmpeg_stall::for_tests::still_going()
        ),
    }
}

/// Whether `ffmpeg -encoders` lists `name`, for a test whose encoder only
/// some builds have (libx264 and libx264rgb).
pub(crate) fn ffmpeg_has_encoder(ffmpeg: &Path, name: &str) -> bool {
    let out = std::process::Command::new(ffmpeg)
        .args(["-hide_banner", "-encoders"])
        .output()
        .expect("FFmpeg lists its encoders");
    lists_encoder(&String::from_utf8_lossy(&out.stdout), name)
}

/// Whether `ffmpeg -encoders` output names `name`: rows are
/// ` V....D libx264rgb  description`.
fn lists_encoder(encoders: &str, name: &str) -> bool {
    encoders
        .lines()
        .any(|row| row.split_whitespace().nth(1) == Some(name))
}

/// Which variable names the tests' FFmpeg, and its value: the current name
/// wins over the old one.
fn set_test_ffmpeg(
    current: Option<PathBuf>,
    old: Option<PathBuf>,
) -> Option<(&'static str, PathBuf)> {
    current
        .map(|path| (TEST_FFMPEG_VAR, path))
        .or_else(|| old.map(|path| (OLD_TEST_FFMPEG_VAR, path)))
}

/// [`test_ffmpeg`]'s decision, given the variable that is set (its name and
/// value) and a check of whether a program runs.
fn choose_test_ffmpeg(
    set: Option<(&'static str, PathBuf)>,
    runs: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    match set {
        Some((_, path)) if runs(&path) => Some(path),
        Some((variable, path)) => {
            panic!("{variable} is set to {}, which doesn't run", path.display())
        }
        None => {
            let on_path = PathBuf::from("ffmpeg");
            runs(&on_path).then_some(on_path)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A child that never ends fails its test by name, with what it said last,
    /// and is ended: its pipes close, which its reader threads wait for.
    #[test]
    fn a_child_that_hangs_is_ended_and_named() {
        let mut cmd = if cfg!(windows) {
            let mut cmd = std::process::Command::new("ping");
            cmd.args(["-n", "60", "127.0.0.1"]);
            cmd
        } else {
            let mut cmd = std::process::Command::new("sh");
            cmd.args(["-c", "echo $$; exec sleep 60"]);
            cmd
        };
        let limit = Duration::from_secs(2);
        let started = std::time::Instant::now();
        let run = std::panic::AssertUnwindSafe(|| run_in_time(&mut cmd, limit));
        let panic = std::panic::catch_unwind(run).unwrap_err();
        let said = panic.downcast_ref::<String>().unwrap();
        assert!(said.contains("still running after 2."), "{said}");
        assert!(said.contains(if cfg!(windows) { "ping" } else { "sleep 60" }));
        assert!(started.elapsed() < Duration::from_secs(50));
        #[cfg(target_os = "linux")]
        {
            let pid = said.split("last printed ").nth(1).unwrap();
            let pid = pid.split(' ').next().unwrap();
            assert!(!Path::new("/proc").join(pid).exists(), "{pid} still runs");
        }
    }

    /// The builder tests' game folders hold route junctions to capture
    /// folders (#1595): removing a scratch folder must drop the link, never
    /// what it points at.
    #[cfg(windows)]
    #[test]
    fn removing_a_scratch_folder_leaves_a_junctions_target_alone() {
        let target = Scratch::new("test_support_junction_target");
        std::fs::write(target.join("kept"), b"x").unwrap();
        {
            let holder = Scratch::new("test_support_junction_holder");
            let link = holder.join("_dodstudio_capture_link_0");
            crate::sys::junction::create(&link, &target).unwrap();
            assert!(link.join("kept").exists());
        }
        assert!(
            target.join("kept").exists(),
            "the junction's target was emptied"
        );
    }

    #[test]
    fn a_scratch_directory_is_created_and_then_removed() {
        let path;
        {
            let dir = Scratch::new("test_support_lifecycle");
            path = dir.path().to_path_buf();
            assert!(
                path.is_dir(),
                "the directory should exist while the guard is held"
            );
            std::fs::write(dir.join("file"), b"x").unwrap();
        }
        assert!(
            !path.exists(),
            "the guard should have removed the tree, contents and all"
        );
    }

    #[test]
    fn a_second_test_asking_for_a_tag_fails_naming_both() {
        let ask = |test: &str| {
            std::thread::Builder::new()
                .name(test.to_string())
                .spawn(|| drop(Scratch::new("test_support_claimed")))
                .unwrap()
                .join()
        };
        assert!(ask("tests::first_test").is_ok());
        let failure = ask("tests::second_test").expect_err("a second test on one tag should fail");
        let message = failure.downcast::<String>().unwrap();
        assert!(
            message.contains("`tests::first_test`") && message.contains("`tests::second_test`"),
            "{message}"
        );
    }

    #[test]
    fn a_tag_asked_again_from_a_named_helper_thread_is_not_refused() {
        // A thread a test names itself (`worker`, tokio's `tokio-rt-worker`)
        // is no test, so it must not be taken for a second one.
        let _dir = Scratch::new("test_support_named_helper");
        let helper = std::thread::Builder::new()
            .name("worker".to_string())
            .spawn(|| drop(Scratch::new("test_support_named_helper")))
            .unwrap()
            .join();
        assert!(
            helper.is_ok(),
            "a named helper thread was refused the test's tag"
        );
    }

    #[test]
    fn a_tag_asked_again_from_an_unnamed_thread_is_not_refused() {
        // `std::thread::spawn` and `thread::scope` threads have no name.
        let _dir = Scratch::new("test_support_unnamed_helper");
        let helper =
            std::thread::spawn(|| drop(Scratch::new("test_support_unnamed_helper"))).join();
        assert!(
            helper.is_ok(),
            "an unnamed thread was refused the test's tag"
        );
    }

    #[test]
    fn a_test_may_ask_for_its_own_tag_again() {
        drop(Scratch::new("test_support_asked_twice"));
        drop(Scratch::new("test_support_asked_twice"));
    }

    #[test]
    fn a_panicking_test_still_cleans_up() {
        // The whole reason this is a guard rather than a trailing statement:
        // the test that leaves the most behind is the one that fails.
        let path =
            std::env::temp_dir().join(format!("dod_test_support_panic_{}", std::process::id()));
        let caught = std::panic::catch_unwind(|| {
            let _dir = Scratch::at(path.clone());
            panic!("as a failing test would");
        });
        assert!(caught.is_err(), "the panic should have propagated");
        assert!(!path.exists(), "unwinding should still have run the Drop");
    }

    #[test]
    fn entry_clearing_survives_a_directory_left_by_an_earlier_run() {
        let path =
            std::env::temp_dir().join(format!("dod_test_support_stale_{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("left_over"), b"from a previous run").unwrap();

        let dir = Scratch::at(path.clone());
        assert!(dir.is_dir());
        assert!(
            !path.join("left_over").exists(),
            "a directory from a previous run must be emptied, not inherited"
        );
    }

    #[test]
    fn an_absent_scratch_names_a_path_that_does_not_exist() {
        let dir = Scratch::absent("test_support_absent");
        assert!(!dir.exists(), "`absent` must not create the directory");
    }

    #[test]
    fn a_test_ffmpeg_that_runs_is_used_and_none_is_a_skip() {
        let set = PathBuf::from("C:/ffmpeg/ffmpeg.exe");
        assert_eq!(
            choose_test_ffmpeg(Some((TEST_FFMPEG_VAR, set.clone())), |_| true),
            Some(set)
        );
        assert_eq!(
            choose_test_ffmpeg(None, |p| p == Path::new("ffmpeg")),
            Some(PathBuf::from("ffmpeg"))
        );
        assert_eq!(choose_test_ffmpeg(None, |_| false), None);
    }

    #[test]
    fn an_encoder_is_found_by_its_name_column_only() {
        let listing = "Encoders:\n V..... = Video\n ------\n V....D libx264              libx264 H.264\n V....D libx264rgb           libx264 H.264 RGB\n V....D ffv1                 FFmpeg video codec #1\n";
        assert!(lists_encoder(listing, "libx264rgb"));
        assert!(lists_encoder(listing, "ffv1"));
        assert!(!lists_encoder(listing, "utvideo"));
        // A name that only shows up in a description is not an encoder.
        assert!(!lists_encoder(
            " V....D h264_nvenc  NVIDIA libx264rgb-like\n",
            "libx264rgb"
        ));
    }

    #[test]
    #[should_panic(expected = "DODSTUDIO_TEST_FFMPEG is set to")]
    fn a_set_test_ffmpeg_that_does_not_run_fails_instead_of_skipping() {
        // A typo in the path must not turn "checked on this FFmpeg" into a
        // silent skip.
        choose_test_ffmpeg(
            Some((TEST_FFMPEG_VAR, PathBuf::from("C:/nowhere/ffmpeg.exe"))),
            |_| false,
        );
    }

    /// #2019: the panic names the variable that was set, so a bad old
    /// `DOD_FFMPEG` doesn't read as the current one.
    #[test]
    #[should_panic(expected = "DOD_FFMPEG is set to")]
    fn a_bad_old_variable_is_named_in_the_panic() {
        choose_test_ffmpeg(
            set_test_ffmpeg(None, Some(PathBuf::from("C:/nowhere/ffmpeg.exe"))),
            |_| false,
        );
    }

    /// #2019: every FFmpeg test reads one variable; the segment tests' old
    /// `DOD_FFMPEG` is still taken when it is the only one set, and loses to
    /// the current name when both are.
    #[test]
    fn the_current_variable_wins_and_the_old_one_is_a_fallback() {
        let current = PathBuf::from("C:/tools/current/ffmpeg.exe");
        let old = PathBuf::from("C:/tools/old/ffmpeg.exe");
        assert_eq!(
            set_test_ffmpeg(Some(current.clone()), Some(old.clone())),
            Some(("DODSTUDIO_TEST_FFMPEG", current.clone()))
        );
        assert_eq!(
            set_test_ffmpeg(Some(current.clone()), None),
            Some(("DODSTUDIO_TEST_FFMPEG", current))
        );
        assert_eq!(
            set_test_ffmpeg(None, Some(old.clone())),
            Some(("DOD_FFMPEG", old.clone()))
        );
        assert_eq!(set_test_ffmpeg(None, None), None);
        // The old variable's FFmpeg is the one used, not PATH's.
        assert_eq!(
            choose_test_ffmpeg(set_test_ffmpeg(None, Some(old.clone())), |_| true),
            Some(old)
        );
    }

    /// #2019: with no FFmpeg, a test that needs one says which variable to
    /// set, not "FFmpeg runs", which read like an NVENC fault.
    #[test]
    fn the_missing_ffmpeg_message_names_the_variable() {
        assert!(missing_test_ffmpeg_message().contains("set DODSTUDIO_TEST_FFMPEG"));
    }
}
