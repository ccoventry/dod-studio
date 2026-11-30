//! Which `client.dll` build each demo's server was running (#1542).
//!
//! Every demo's first `svc_serverinfo` carries a 16-byte value believed to be the
//! MD5 of the server's `client.dll` (unconfirmed, `docs/dod_versions.md`). A modern 1.3 server sends zeros; an old one sends a real
//! hash, which names the DoD version once the hash is known
//! (`docs/dod_versions.md`).
//!
//! ```text
//! cargo run -p native --example client_dll_hash_probe -- <demo-or-folder>...
//! ```
//!
//! Prints one line per demo (file, network protocol, hash, version if known)
//! and a count per hash at the end. Reads the first 64 KB of each file and
//! finds the message with `dod::server_info`, the reader `native::maps::map_check`
//! uses for the map checksum.

#![allow(
    clippy::print_stdout,
    reason = "a dev-only probe: its output is the result"
)]

use dod::server_info::find_server_info;
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

const READ_LEN: u64 = 64 * 1024;

/// Fingerprints with a version. Verified means the hash is of a real
/// `client.dll` file of that version; the rest are inferred from a demo's date
/// and wire format (`docs/dod_versions.md`).
const KNOWN: &[(&str, &str)] = &[
    (
        "dd2137a800348ffa7dd1ba0aca15338c",
        "1.0 (verified file hash, not seen in a demo)",
    ),
    (
        "ad920d027a2ab7ea22ced55c89ecae87",
        "current 1.3 (verified file hash, not seen in a demo)",
    ),
    (
        "2fd1fa826241265fde6417902a3d4790",
        "old wire format, probably 1.1c (unverified)",
    ),
    (
        "2046de1cb25d49529e2a3dfe65784d56",
        "1.3 wire format, early 1.3 or 1.2 (unverified)",
    ),
];

fn demos_in(target: &Path) -> Vec<PathBuf> {
    if !target.is_dir() {
        return vec![target.to_path_buf()];
    }
    let mut found: Vec<PathBuf> = std::fs::read_dir(target)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dem")))
        .collect();
    found.sort();
    found
}

fn main() {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for target in std::env::args().skip(1) {
        for demo in demos_in(Path::new(&target)) {
            let mut start = Vec::new();
            let read =
                std::fs::File::open(&demo).and_then(|f| f.take(READ_LEN).read_to_end(&mut start));
            let name = demo.file_name().unwrap_or_default().to_string_lossy();
            if let Err(e) = read {
                println!("{name}: {e}");
                continue;
            }
            let Some(stamp) = find_server_info(&start) else {
                println!("{name}: no server info in the first 64 KB");
                continue;
            };
            let (protocol, hash) = (stamp.protocol, stamp.client_dll_hash);
            let hex: String = hash.iter().map(|b| format!("{b:02x}")).collect();
            let label = if hash == [0; 16] {
                "zeros (modern server)"
            } else {
                KNOWN
                    .iter()
                    .find(|(h, _)| *h == hex)
                    .map_or("unknown", |(_, v)| v)
            };
            println!("{name}: protocol {protocol}, {hex}, {label}");
            *counts.entry(hex).or_default() += 1;
        }
    }
    println!();
    for (hex, n) in &counts {
        println!("{n:5}  {hex}");
    }
}
