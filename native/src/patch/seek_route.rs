//! Whether a batch can seek: the hook DLL plays the original demos and jumps
//! to each clip (`runtime_batch`, #434). Where it can't, Studio patches a
//! copy of each demo instead and fast-forwards through it.
//!
//! This is what the install and the hook DLL say, before a batch is planned.
//! A batch can still turn out unable to seek for its own reasons (a highlight
//! with no demo-player times, a copy that can't be made), which
//! `hook_batch::prepare` finds while it writes the batch's file.

use std::path::Path;

use crate::patch::PatcherConfig;
use crate::sys::engine_build::{EngineDll, installed_build};

/// Why no batch can seek with a config's game and hook DLL.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CannotSeek {
    /// Studio finds no hook DLL to start the game with. A batch without it is
    /// refused before this is asked (studio's `capture_guards`, #2409), so it
    /// is never the reason for a patched batch ([`patches_batches`]).
    NoHookDll,
    /// The install's `DemoPlayer.dll` is missing or a build the hook wasn't
    /// checked against. The hook then reads no demo clock: it would wait
    /// three minutes for each demo and skip it.
    UnknownDemoPlayer,
}

impl std::fmt::Display for CannotSeek {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            CannotSeek::NoHookDll => crate::messages::seek_route::NO_HOOK_DLL,
            CannotSeek::UnknownDemoPlayer => crate::messages::seek_route::UNKNOWN_DEMO_PLAYER,
        })
    }
}

/// Why no batch can seek with `config`'s game and hook DLL, or `None` when
/// one can. Reads the hook DLL's folder and one DLL's header.
pub fn cannot_seek(config: &PatcherConfig) -> Option<CannotSeek> {
    let game = Path::new(&config.game_path);
    first_reason(config.goldsrc_hooks_dll().is_some(), || {
        EngineDll::DemoPlayer.accepts(installed_build(EngineDll::DemoPlayer, game))
    })
}

/// Whether batches with `config`'s game play patched copies, for the checks
/// made with no batch. With no hook DLL there is no batch to patch (#2409); a
/// `DemoPlayer.dll` it doesn't know shows once the DLL is back.
pub fn patches_batches(config: &PatcherConfig) -> bool {
    patches(cannot_seek(config))
}

fn patches(why: Option<CannotSeek>) -> bool {
    why == Some(CannotSeek::UnknownDemoPlayer)
}

/// No hook DLL comes first: without one the game's own DLL doesn't matter.
fn first_reason(
    has_hook_dll: bool,
    knows_demo_player: impl FnOnce() -> bool,
) -> Option<CannotSeek> {
    if !has_hook_dll {
        return Some(CannotSeek::NoHookDll);
    }
    (!knows_demo_player()).then_some(CannotSeek::UnknownDemoPlayer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sys::engine_build::Identity;
    use crate::test_support::Scratch;

    /// A `DemoPlayer.dll` of build `id`, as far as its header says.
    fn demo_player(id: Identity) -> Vec<u8> {
        let mut pe = vec![0u8; 0x200];
        pe[..2].copy_from_slice(b"MZ");
        pe[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        pe[0x84..0x86].copy_from_slice(&0x014cu16.to_le_bytes());
        pe[0x88..0x8c].copy_from_slice(&id.time_date_stamp.to_le_bytes());
        pe[0x94..0x96].copy_from_slice(&0xe0u16.to_le_bytes());
        pe[0x98..0x9a].copy_from_slice(&0x010bu16.to_le_bytes());
        pe[0x98 + 56..0x98 + 60].copy_from_slice(&id.size_of_image.to_le_bytes());
        pe
    }

    #[test]
    fn a_batch_seeks_only_with_a_hook_dll_and_a_demo_player_it_knows() {
        let dir = Scratch::new("seek_route");
        let hook = dir.path().join("hooks.dll");
        std::fs::write(&hook, b"dll").unwrap();
        let config = PatcherConfig {
            game_path: dir.path().join("hl.exe").to_string_lossy().into_owned(),
            goldsrc_hooks_dll_path: Some(hook.to_string_lossy().into_owned()),
            ..PatcherConfig::default()
        };
        let player = dir.path().join("DemoPlayer.dll");
        assert_eq!(cannot_seek(&config), Some(CannotSeek::UnknownDemoPlayer));
        assert!(patches_batches(&config));
        for &id in EngineDll::DemoPlayer.accepted() {
            std::fs::write(&player, demo_player(id)).unwrap();
            assert_eq!(cannot_seek(&config), None, "{id:?}");
            assert!(!patches_batches(&config), "{id:?}");
        }
        let other = Identity {
            time_date_stamp: 1,
            size_of_image: 0x1000,
        };
        std::fs::write(&player, demo_player(other)).unwrap();
        assert_eq!(cannot_seek(&config), Some(CannotSeek::UnknownDemoPlayer));
    }

    #[test]
    fn a_missing_hook_dll_is_the_reason_whatever_the_demo_player_is() {
        for known in [true, false] {
            assert_eq!(first_reason(false, || known), Some(CannotSeek::NoHookDll));
        }
        // No batch starts without it, so none is patched for it (#2409).
        assert!(!patches(Some(CannotSeek::NoHookDll)));
        assert_eq!(first_reason(true, || true), None);
    }
}
