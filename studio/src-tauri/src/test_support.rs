//! Shared helpers for this crate's own unit tests.
//!
//! **A copy of `native/src/test_support.rs`, deliberately.** A `#[cfg(test)]`
//! item is not compiled into the library another crate links, so sharing this
//! one would mean giving `native` a `test-support` feature and adding a
//! dev-dependency on it — a build-config change, for thirty lines that have no
//! reason to diverge. If they ever do, that is the moment to make the feature.
//!
//! [`CheckedDemo`] and [`FakeGame`] are this crate's own: what a hand-over to
//! the game needs (#1962). [`Scratch`] exists because the old pattern leaked a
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

use std::path::{Path, PathBuf};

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
    /// binary the tag has to be unique, which it already was.
    pub(crate) fn new(tag: impl std::fmt::Display) -> Self {
        Self::at(std::env::temp_dir().join(format!("dod_{tag}_{}", std::process::id())))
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
        let path = std::env::temp_dir().join(format!("dod_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        Self { path }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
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

/// A PCM wav with `data_size` in its header and `bytes` of silence after it,
/// 8-bit mono at 1 kHz, so 1,000 bytes are a second.
pub(crate) fn wav_bytes(data_size: u32, bytes: usize) -> Vec<u8> {
    let mut wav = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
    for field in [16u32, 1 | (1 << 16), 1000, 1000, 1 | (8 << 16)] {
        wav.extend_from_slice(&field.to_le_bytes());
    }
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_size.to_le_bytes());
    wav.resize(wav.len() + bytes, 0);
    wav
}

/// How a fake take's `sound.wav` ended.
#[derive(Clone, Copy)]
pub(crate) enum TakeSound {
    /// HLAE filled its `data` size in at the clip's stop.
    Finished,
    /// The stop never reached it: the size is still 0 (#2014).
    Unfinished,
}

/// A take as HLAE writes a frame sequence under the block folder `block`:
/// `frames` BMPs in `take0000/all`, and `secs` of sound in
/// `take0000/sound.wav` beside them.
pub(crate) fn hlae_take(block: &Path, frames: usize, secs: u32, sound: TakeSound) {
    let take = block.join("take0000");
    let stream = take.join("all");
    std::fs::create_dir_all(&stream).unwrap();
    for i in 0..frames {
        std::fs::write(stream.join(format!("{i:05}.bmp")), b"bmp").unwrap();
    }
    let bytes = secs * 1000;
    let size = match sound {
        TakeSound::Finished => bytes,
        TakeSound::Unfinished => 0,
    };
    std::fs::write(take.join("sound.wav"), wav_bytes(size, bytes as usize)).unwrap();
}

/// A take as a capture drive pulled mid-clip leaves it under `block`
/// (#2014): a `take0000/all/video.avi` whose header HLAE's FFmpeg never
/// finished (it reads no frames) and `sound` as its `sound.wav`.
pub(crate) fn unfinished_avi_take(block: &Path, sound: Vec<u8>) {
    let take = block.join("take0000");
    let stream = take.join("all");
    std::fs::create_dir_all(&stream).unwrap();
    let mut avi = b"RIFF\xff\xff\xff\xffAVI ".to_vec();
    avi.extend_from_slice(&[0u8; 64]);
    std::fs::write(stream.join("video.avi"), avi).unwrap();
    std::fs::write(take.join("sound.wav"), sound).unwrap();
}

/// A demo `a.dem`, on the list of those checked as it is now.
pub(crate) struct CheckedDemo {
    pub(crate) path: PathBuf,
    pub(crate) originals: native::patch::settled_demo::CheckedDemos,
    _dir: Scratch,
}

impl CheckedDemo {
    pub(crate) fn new(tag: &str) -> Self {
        let dir = Scratch::new(format_args!("checked_demo_{tag}"));
        let path = dir.join("a.dem");
        std::fs::write(&path, b"HLDEMO").unwrap();
        let mut originals = native::patch::settled_demo::CheckedDemos::default();
        let id = native::patch::entity_counts::FileId::of(&path).unwrap();
        originals.add(&path, id);
        Self {
            path,
            originals,
            _dir: dir,
        }
    }

    /// Puts another file in its place.
    pub(crate) fn replace(&self) {
        std::fs::write(&self.path, b"HLDEMO, another").unwrap();
    }
}

/// The command pipe of a game, under a process id no game has. As the hook's
/// (`goldsrc-hooks/src/remote.rs`), it takes one client at a time, reads until
/// that client lets go, then opens again.
#[cfg(windows)]
pub(crate) struct FakeGame {
    pub(crate) pid: u32,
    server: std::thread::JoinHandle<String>,
}

#[cfg(windows)]
impl FakeGame {
    /// Ends the server when a client sends it.
    const CLOSE: &str = "close this fake game";

    /// An id no process has (Windows' are multiples of 4) and no other test
    /// uses.
    pub(crate) fn unused_pid() -> u32 {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let offset = NEXT.fetch_add(4, std::sync::atomic::Ordering::Relaxed);
        std::process::id() * 1000 + offset + 1
    }

    pub(crate) fn start() -> Self {
        Self::start_as(Self::unused_pid())
    }

    /// The game `pid`, taking commands from now on.
    pub(crate) fn start_as(pid: u32) -> Self {
        // Studio sends only to a pipe the game itself serves (#1959); this
        // process serves this one, standing in for the game.
        native::sys::game_pipe::serve_as_fake_game(pid);
        let mut pipe = Self::open_pipe(pid);
        let server = std::thread::spawn(move || {
            let mut commands = String::new();
            loop {
                let message = Self::next_message(pipe);
                for line in message.lines().filter(|line| !line.is_empty()) {
                    if line == Self::CLOSE {
                        return commands;
                    }
                    commands.push_str(line);
                    commands.push('\n');
                }
                pipe = Self::open_pipe(pid);
            }
        });
        Self { pid, server }
    }

    /// The commands it was sent, one per line. The game is gone afterwards.
    pub(crate) fn received(self) -> String {
        use native::sys::game_remote::{Sent, send_console_commands};
        let close = [Self::CLOSE.to_string()];
        while send_console_commands(self.pid, &close).unwrap() == Sent::NotListening {
            assert!(!self.server.is_finished(), "the fake game stopped");
            std::thread::yield_now();
        }
        self.server.join().unwrap()
    }

    fn open_pipe(pid: u32) -> std::fs::File {
        use std::os::windows::io::FromRawHandle;
        const PIPE_ACCESS_INBOUND: u32 = 1;
        let name = native::sys::game_remote::pipe_name(pid);
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: a NUL-ended name, one blocking byte-mode instance, no
        // security attributes.
        let handle = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_INBOUND,
                0,
                1,
                0,
                4096,
                0,
                std::ptr::null_mut(),
            )
        };
        assert!(handle as isize != -1, "{name} not made");
        // SAFETY: a fresh, valid handle only this owns.
        unsafe { std::fs::File::from_raw_handle(handle) }
    }

    /// Waits for `pipe`'s client and reads until it lets go.
    fn next_message(mut pipe: std::fs::File) -> String {
        use std::os::windows::io::AsRawHandle;
        // SAFETY: an open pipe handle and no overlapped structure. The answer
        // isn't needed: it also fails for a client that came first, whose
        // message is there to read.
        unsafe { ConnectNamedPipe(pipe.as_raw_handle(), std::ptr::null_mut()) };
        let mut message = String::new();
        std::io::Read::read_to_string(&mut pipe, &mut message).expect("a client connected");
        message
    }
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateNamedPipeW(
        name: *const u16,
        open_mode: u32,
        pipe_mode: u32,
        max_instances: u32,
        out_size: u32,
        in_size: u32,
        timeout: u32,
        security: *mut std::ffi::c_void,
    ) -> *mut std::ffi::c_void;
    fn ConnectNamedPipe(pipe: *mut std::ffi::c_void, overlapped: *mut std::ffi::c_void) -> i32;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Holds with or without `DOD_STUDIO_LOG_DIR` set: the env var points it
    /// somewhere else, and without it a cargo test exe redirects itself (#1867).
    #[test]
    fn a_studio_test_never_logs_to_the_real_activity_log() {
        let real = native::shared::paths::get_appdata_dir().join("logs");
        assert_ne!(native::activity_log_dir(), real);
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
}
