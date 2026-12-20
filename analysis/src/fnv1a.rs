//! FNV-1a, shared by the workspace. 64-bit: demo keys
//! (`hl_demo_auditor`), analyzer cache entry names, the demo bar `.res`
//! marker, the open-files pipe name, take records, capture settings and the
//! hook's kill-feed line and atlas file keys all hash with it. 32-bit
//! ([`fnv1a32`]): the HD texture keys, which must match the texture
//! pipeline's Python byte for byte, and the hook's map-change, level,
//! player-name and saved-layout stamps (#2174). Lives here because every
//! crate that needs it already depends on `analysis`. Three copies stay
//! apart: the hook's `hud_sprite_edges::atlas_key` (it lowercases as it
//! hashes), Studio's `messages::render::custom_args_hash`, and the
//! `dem-patch` probes (`dem-patch` sits under `analysis`). The values are stored on disk
//! (cache file names, project files' demo keys, HD texture file names), so
//! the algorithms must never change.

/// FNV-1a over `data` in one call.
pub fn fnv1a_hash(data: &[u8]) -> u64 {
    let mut hash = Fnv1a::new();
    hash.update(data);
    hash.finish()
}

/// [`fnv1a_hash`] fed in pieces: the same result as one call over them all.
#[derive(Clone, Copy, Debug)]
pub struct Fnv1a(u64);

impl Default for Fnv1a {
    fn default() -> Self {
        Self::new()
    }
}

impl Fnv1a {
    /// A hash of nothing yet: FNV-1a's offset basis.
    pub const fn new() -> Self {
        Self(0xcbf29ce484222325)
    }

    /// Feeds `data` in after everything fed so far.
    pub fn update(&mut self, data: &[u8]) {
        for &byte in data {
            self.0 ^= byte as u64;
            self.0 = self.0.wrapping_mul(0x100000001b3);
        }
    }

    /// The hash of everything fed in.
    pub fn finish(self) -> u64 {
        self.0
    }
}

/// 32-bit FNV-1a over `parts` in order: the same as one call over them
/// joined. `hdcommon.fnv1a32` in the HD texture pipeline computes the same.
pub fn fnv1a32(parts: &[&[u8]]) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    for part in parts {
        for &byte in *part {
            hash ^= u32::from(byte);
            hash = hash.wrapping_mul(0x0100_0193);
        }
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_published_test_vectors() {
        assert_eq!(fnv1a_hash(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a_hash(b"a"), 0xaf63_dc4c_8601_ec8c);
    }

    #[test]
    fn the_32_bit_hash_matches_the_published_test_vectors() {
        assert_eq!(fnv1a32(&[b""]), 0x811c_9dc5);
        assert_eq!(fnv1a32(&[b"a"]), 0xe40c_292c);
        assert_eq!(fnv1a32(&[b"foo", b"bar"]), fnv1a32(&[b"foobar"]));
    }

    #[test]
    fn hashing_in_pieces_matches_one_call() {
        let mut pieces = Fnv1a::new();
        pieces.update(b"ab");
        pieces.update(b"c");
        assert_eq!(pieces.finish(), fnv1a_hash(b"abc"));
    }
}
