//! The texture flags of the model x-ray's silhouette draws that would make
//! the engine's `StudioDrawPoints` write depth or blend (#1742).
//!
//! For a mesh whose texture is masked (`STUDIO_NF_MASKED`) the engine turns
//! on the alpha test and depth writes before its `glBegin` (PRE
//! `hw+0x86d97`, POST `hw+0x1f5653`) and leaves depth writes on for every
//! later mesh of the part; an additive texture (`STUDIO_NF_ADDITIVE`) turns
//! blending on and depth writes back on after the mesh (PRE `hw+0x86dc4`,
//! `hw+0x871a9`). Either would undo the pass's state in the middle of a
//! draw: the silhouette's depth (behind the wall) written over the wall's,
//! so the player's own textured weapon then draws through the wall. Stock
//! DoD has three such models, all masked: `p_luger.mdl`, `p_pschreck.mdl`
//! and `p_pschreck_l.mdl`. So for each silhouette draw those two bits are
//! cleared in the model's texture table and put back right after it.
//!
//! The table is the one in the header the client hands to the engine's
//! `StudioSetHeader`, which is the one the engine draws from when the model
//! holds its own textures. A model with its textures in a separate `T.mdl`
//! has none in its header ([`texture_table`] gives `None`): it is left as
//! it is (no stock model with a `T.mdl` has either flag).

/// `STUDIO_NF_ADDITIVE` and `STUDIO_NF_MASKED` (`studio.h`).
const CLEARED_BITS: i32 = 0x20 | 0x40;

/// `studiohdr_t` offsets (`studio.h`): `length`, `numtextures`,
/// `textureindex`.
const HEADER_LENGTH: usize = 72;
const HEADER_NUM_TEXTURES: usize = 180;
const HEADER_TEXTURE_INDEX: usize = 184;
/// The header's size up to and including `textureindex`.
const HEADER_READ: usize = HEADER_TEXTURE_INDEX + 4;
/// `mstudiotexture_t`: 80 bytes, `flags` after the 64-byte name.
const TEXTURE_SIZE: usize = 80;
const TEXTURE_FLAGS: usize = 64;
/// The most textures handled in one model: above `MAXSTUDIOSKINS` (100).
const MAX_TEXTURES: usize = 128;

/// What [`clear`] took out of each texture's flags, to put back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Cleared {
    bits: [u8; MAX_TEXTURES],
    count: usize,
}

impl Cleared {
    const NONE: Cleared = Cleared {
        bits: [0; MAX_TEXTURES],
        count: 0,
    };

    /// Whether any texture had a bit taken out.
    fn any(&self) -> bool {
        self.bits[..self.count].iter().any(|&b| b != 0)
    }
}

/// Where the texture table of a header `length` bytes long lies, from its
/// `numtextures` and `textureindex`: the byte offset and the count. `None`
/// when the header holds no textures (they are in a `T.mdl`) or the numbers
/// do not fit inside it.
fn texture_table(length: i32, count: i32, index: i32) -> Option<(usize, usize)> {
    let (length, count, index) = (
        usize::try_from(length).ok()?,
        usize::try_from(count).ok()?,
        usize::try_from(index).ok()?,
    );
    if count == 0 || count > MAX_TEXTURES || index < HEADER_READ {
        return None;
    }
    let end = index.checked_add(count * TEXTURE_SIZE)?;
    (end <= length).then_some((index, count))
}

fn read_i32(bytes: &[u8], at: usize) -> i32 {
    let mut word = [0u8; 4];
    word.copy_from_slice(&bytes[at..at + 4]);
    i32::from_le_bytes(word)
}

fn write_i32(bytes: &mut [u8], at: usize, value: i32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

/// Takes the masked and additive bits out of every texture's flags in
/// `table` (whole `mstudiotexture_t` records), and says which it took.
fn clear_table(table: &mut [u8]) -> Cleared {
    let mut cleared = Cleared::NONE;
    for (i, texture) in table
        .as_chunks_mut::<TEXTURE_SIZE>()
        .0
        .iter_mut()
        .take(MAX_TEXTURES)
        .enumerate()
    {
        let flags = read_i32(texture, TEXTURE_FLAGS);
        cleared.bits[i] = (flags & CLEARED_BITS) as u8;
        write_i32(texture, TEXTURE_FLAGS, flags & !CLEARED_BITS);
        cleared.count = i + 1;
    }
    cleared
}

/// Puts back what [`clear_table`] took out of `table`.
fn restore_table(table: &mut [u8], cleared: &Cleared) {
    for (texture, &bits) in table
        .as_chunks_mut::<TEXTURE_SIZE>()
        .0
        .iter_mut()
        .zip(&cleared.bits[..cleared.count])
    {
        let flags = read_i32(texture, TEXTURE_FLAGS);
        write_i32(texture, TEXTURE_FLAGS, flags | i32::from(bits));
    }
}

/// The texture table of `header`, as bytes, or `None` (no header, no
/// textures of its own, numbers that don't fit).
///
/// Safety: `header` is null or a `studiohdr_t` the engine loaded, `length`
/// bytes long, which nothing else touches while the slice lives.
unsafe fn table_of<'a>(header: *mut u8) -> Option<&'a mut [u8]> {
    if header.is_null() {
        return None;
    }
    // Safety: the header's fixed part, which every loaded model has.
    let fixed = unsafe { std::slice::from_raw_parts(header, HEADER_READ) };
    let (offset, count) = texture_table(
        read_i32(fixed, HEADER_LENGTH),
        read_i32(fixed, HEADER_NUM_TEXTURES),
        read_i32(fixed, HEADER_TEXTURE_INDEX),
    )?;
    // Safety: inside the header's `length` bytes, checked above.
    Some(unsafe { std::slice::from_raw_parts_mut(header.add(offset), count * TEXTURE_SIZE) })
}

/// Clears the masked and additive bits of `header`'s textures for one draw.
///
/// Safety: on the engine's thread; `header` is null or the `studiohdr_t` the
/// engine is about to draw.
pub(super) unsafe fn clear(header: *mut u8) -> Cleared {
    match unsafe { table_of(header) } {
        Some(table) => clear_table(table),
        None => Cleared::NONE,
    }
}

/// Puts back what [`clear`] took out of `header`'s textures.
///
/// Safety: as [`clear`], with the same header.
pub(super) unsafe fn restore(header: *mut u8, cleared: &Cleared) {
    if !cleared.any() {
        return;
    }
    if let Some(table) = unsafe { table_of(header) } {
        restore_table(table, cleared);
    }
}

/// Made-up model headers for the tests here and in `spec_xray.rs`.
#[cfg(test)]
pub(super) mod made_up {
    use super::*;

    /// A header with `flags.len()` textures right after its fixed part.
    pub(in crate::spec_xray) fn header(flags: &[i32]) -> Vec<u8> {
        let length = HEADER_READ + flags.len() * TEXTURE_SIZE;
        let mut bytes = vec![0u8; length];
        write_i32(&mut bytes, HEADER_LENGTH, length as i32);
        write_i32(&mut bytes, HEADER_NUM_TEXTURES, flags.len() as i32);
        write_i32(&mut bytes, HEADER_TEXTURE_INDEX, HEADER_READ as i32);
        for (i, &f) in flags.iter().enumerate() {
            write_i32(
                &mut bytes,
                HEADER_READ + i * TEXTURE_SIZE + TEXTURE_FLAGS,
                f,
            );
        }
        bytes
    }

    /// The flags of the first `count` textures of a [`header`].
    pub(in crate::spec_xray) fn flags_of(bytes: &[u8], count: usize) -> Vec<i32> {
        (0..count)
            .map(|i| read_i32(bytes, HEADER_READ + i * TEXTURE_SIZE + TEXTURE_FLAGS))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::made_up::{flags_of, header};
    use super::*;

    #[test]
    fn masked_and_additive_bits_are_off_for_the_draw_and_back_exactly_after_it() {
        // Chrome | masked, plain, additive | fullbright, masked | additive.
        let before = [0x02 | 0x40, 0, 0x20 | 0x04, 0x60];
        let mut bytes = header(&before);
        let cleared = unsafe { clear(bytes.as_mut_ptr()) };
        assert_eq!(flags_of(&bytes, 4), [0x02, 0, 0x04, 0], "other bits kept");
        unsafe { restore(bytes.as_mut_ptr(), &cleared) };
        assert_eq!(flags_of(&bytes, 4), before);
    }

    #[test]
    fn a_model_without_its_own_textures_or_with_bad_numbers_is_left_alone() {
        let mut no_textures = header(&[]);
        let cleared = unsafe { clear(no_textures.as_mut_ptr()) };
        assert_eq!(cleared, Cleared::NONE, "textures in a T.mdl");
        assert_eq!(texture_table(1000, 0, 0), None, "textures in a T.mdl");
        assert_eq!(texture_table(1000, 2, 0), None, "index inside the header");
        assert_eq!(texture_table(400, 3, 188), None, "past the end");
        assert_eq!(texture_table(1000, -1, 188), None);
        assert_eq!(texture_table(-1, 1, 188), None);
        assert_eq!(texture_table(100_000, 500, 188), None, "too many");
        assert_eq!(texture_table(348, 2, 188), Some((188, 2)));
        assert_eq!(unsafe { clear(std::ptr::null_mut()) }, Cleared::NONE);
    }

    #[test]
    fn nothing_is_written_back_when_nothing_was_cleared() {
        let mut bytes = header(&[0x02, 0x04]);
        let cleared = unsafe { clear(bytes.as_mut_ptr()) };
        assert!(!cleared.any());
        unsafe { restore(bytes.as_mut_ptr(), &cleared) };
        assert_eq!(flags_of(&bytes, 2), [0x02, 0x04]);
    }
}
