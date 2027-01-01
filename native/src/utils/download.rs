//! A download's body read with a stall limit and a cancel, for the map, WAD
//! and HD tool downloads a click starts (#1616, #1640). ureq has no time limit
//! of its own, so a mirror that stops sending without closing the connection would hold
//! the read, and the window waiting on it, until Studio closes.
//!
//! The limit is on silence, not on the whole download: a big file on a slow
//! line keeps arriving and is fine, a connection that sends nothing for
//! [`Control::stall`] is given up. The read runs on its own thread so a
//! cancel answers at once even mid-stall. That thread ends by itself at the
//! next of its waits that runs out: ureq limits each wait (the lookup, the
//! connect, sending the request, the headers, each read of the body) to
//! twice the stall, so a thread left during a slow lookup that then
//! connects slowly can live a few of those limits, never without end.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::messages::downloads as msg;

/// How long a download may send nothing before it is given up. A mirror
/// that is merely slow still sends something every few seconds.
pub const STALL_LIMIT: Duration = Duration::from_secs(30);
/// How often the waiting side looks at the cancel while no chunk arrives.
const POLL: Duration = Duration::from_millis(50);
const CHUNK_BYTES: usize = 64 * 1024;
/// Chunks read ahead of the sink at most.
const QUEUED_CHUNKS: usize = 4;

/// How a download may be stopped early.
#[derive(Clone, Copy)]
pub struct Control<'a> {
    /// Give up after this long with no bytes (and no reply at all counts).
    pub stall: Duration,
    /// Asked between chunks and every [`POLL`] while none arrives.
    pub is_cancelled: &'a dyn Fn() -> bool,
}

fn never() -> bool {
    false
}

impl Control<'static> {
    /// [`STALL_LIMIT`] and no cancel: for callers with no button to press.
    pub fn uncancellable() -> Self {
        Control {
            stall: STALL_LIMIT,
            is_cancelled: &never,
        }
    }
}

/// Why a download stopped without its body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadError {
    /// The request or the read failed; the text names the URL.
    Failed(String),
    /// Nothing arrived for the stall limit.
    Stalled { url: String, after: Duration },
    /// The cancel was pressed.
    Cancelled,
}

impl std::fmt::Display for DownloadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Failed(text) => f.write_str(text),
            Self::Stalled { url, after } => f.write_str(&msg::stalled(url, after.as_secs_f32())),
            Self::Cancelled => f.write_str(msg::CANCELLED),
        }
    }
}

/// What the reading thread hands back.
enum Event {
    /// The reply's headers arrived; `total` is the size it stated.
    Started {
        total: Option<u64>,
    },
    Chunk(Vec<u8>),
    Done,
    Failed(String),
}

/// GETs `url` and reads its body (at most `limit` bytes) into memory,
/// telling `on_chunk(len, total)` about each chunk as it arrives. Stops with
/// [`DownloadError::Stalled`] when nothing arrives for `control.stall`, and
/// with [`DownloadError::Cancelled`] as soon as `control.is_cancelled` says so.
pub fn download(
    url: &str,
    limit: u64,
    control: Control<'_>,
    on_chunk: &mut dyn FnMut(u64, Option<u64>),
) -> Result<Vec<u8>, DownloadError> {
    let body = std::cell::RefCell::new(Vec::new());
    read_body(
        url,
        limit,
        control,
        &mut |stated| {
            body.borrow_mut()
                .reserve(stated.unwrap_or(0).min(limit) as usize)
        },
        &mut |chunk| {
            body.borrow_mut().extend_from_slice(chunk);
            Ok(())
        },
        on_chunk,
    )?;
    Ok(body.into_inner())
}

/// The streaming form of [`download`], for a file too big to hold or one
/// that is checked as it arrives (the HD tool downloads, #1640): each chunk
/// goes to `sink` instead of a `Vec`. A sink that fails ends the download
/// with [`DownloadError::Failed`] carrying the text it gave, so it names the
/// file it was writing. `on_start` hears the size the reply stated before
/// any chunk, so a size check does not depend on one arriving. Same stall
/// limit and cancel as [`download`].
pub fn download_to(
    url: &str,
    limit: u64,
    control: Control<'_>,
    on_start: &mut dyn FnMut(Option<u64>),
    sink: &mut dyn FnMut(&[u8]) -> Result<(), String>,
    on_chunk: &mut dyn FnMut(u64, Option<u64>),
) -> Result<(), DownloadError> {
    read_body(url, limit, control, on_start, sink, on_chunk)
}

/// The one reading loop behind [`download`] and [`download_to`]:
/// `on_start` hears the size the reply stated, `sink` takes each chunk.
fn read_body(
    url: &str,
    limit: u64,
    control: Control<'_>,
    on_start: &mut dyn FnMut(Option<u64>),
    sink: &mut dyn FnMut(&[u8]) -> Result<(), String>,
    on_chunk: &mut dyn FnMut(u64, Option<u64>),
) -> Result<(), DownloadError> {
    // A Cancel pressed before the call began opens no connection at all.
    if (control.is_cancelled)() {
        return Err(DownloadError::Cancelled);
    }
    // A small bound, so a sink slower than the network holds the reader
    // back instead of the whole file queuing in memory; a caller that gives
    // up drops `rx`, which ends the blocked send.
    let (tx, rx) = mpsc::sync_channel(QUEUED_CHUNKS);
    let owned_url = url.to_string();
    // ureq's own per-read limit only makes sure an abandoned thread ends;
    // the wait below is what gives up, so it is longer than the stall.
    let backstop = control.stall.saturating_mul(2);
    std::thread::Builder::new()
        .name("download".into())
        .spawn(move || read_on_thread(&owned_url, limit, backstop, &tx))
        .map_err(|e| DownloadError::Failed(crate::messages::labeled(url, e)))?;

    let mut total = None;
    let mut last_heard = Instant::now();
    loop {
        if (control.is_cancelled)() {
            return Err(DownloadError::Cancelled);
        }
        match rx.recv_timeout(POLL) {
            Ok(Event::Started { total: stated }) => {
                total = stated;
                on_start(stated);
                last_heard = Instant::now();
            }
            Ok(Event::Chunk(chunk)) => {
                sink(&chunk).map_err(DownloadError::Failed)?;
                on_chunk(chunk.len() as u64, total);
                last_heard = Instant::now();
            }
            Ok(Event::Done) => return Ok(()),
            Ok(Event::Failed(text)) => return Err(DownloadError::Failed(text)),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if last_heard.elapsed() >= control.stall {
                    return Err(DownloadError::Stalled {
                        url: url.to_string(),
                        after: control.stall,
                    });
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err(DownloadError::Failed(msg::reader_ended(url)));
            }
        }
    }
}

/// The reading thread: sends the reply's events until the body ends, a read
/// fails, or nobody is listening any more (the wait gave up or was cancelled).
fn read_on_thread(url: &str, limit: u64, backstop: Duration, tx: &mpsc::SyncSender<Event>) {
    let mut response = match crate::utils::http::get_with_read_limit(url, backstop) {
        Ok(response) => response,
        Err(text) => {
            let _ = tx.send(Event::Failed(text));
            return;
        }
    };
    let total = response.body().content_length();
    if tx.send(Event::Started { total }).is_err() {
        return;
    }
    let mut reader = response.body_mut().with_config().limit(limit).reader();
    let mut buf = vec![0u8; CHUNK_BYTES];
    loop {
        let event = match std::io::Read::read(&mut reader, &mut buf) {
            Ok(0) => Event::Done,
            Ok(n) => Event::Chunk(buf[..n].to_vec()),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => Event::Failed(crate::messages::labeled(url, e)),
        };
        let last = !matches!(event, Event::Chunk(_));
        if tx.send(event).is_err() || last {
            return;
        }
    }
}

#[cfg(test)]
#[path = "download_tests.rs"]
mod tests;
