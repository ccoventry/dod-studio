//! Little-endian numbers read at a byte offset. A slice that ends early, or an
//! offset past its end, gives `None`: release builds abort on a panic, so
//! nothing here indexes or unwraps.

fn array_at<const N: usize>(bytes: &[u8], at: usize) -> Option<[u8; N]> {
    let end = at.checked_add(N)?;
    <[u8; N]>::try_from(bytes.get(at..end)?).ok()
}

/// The `u16` at byte `at`.
pub fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    array_at(bytes, at).map(u16::from_le_bytes)
}

/// The `i16` at byte `at`.
pub fn i16_at(bytes: &[u8], at: usize) -> Option<i16> {
    array_at(bytes, at).map(i16::from_le_bytes)
}

/// The `u32` at byte `at`.
pub fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    array_at(bytes, at).map(u32::from_le_bytes)
}

/// The `i32` at byte `at`.
pub fn i32_at(bytes: &[u8], at: usize) -> Option<i32> {
    array_at(bytes, at).map(i32::from_le_bytes)
}

/// The `f32` at byte `at`.
pub fn f32_at(bytes: &[u8], at: usize) -> Option<f32> {
    array_at(bytes, at).map(f32::from_le_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_each_type_at_an_offset() {
        let bytes = [9, 0xFE, 0xFF, 0xFF, 0xFF, 0, 0, 0x80, 0x3F];
        assert_eq!(u16_at(&bytes, 1), Some(0xFFFE));
        assert_eq!(i16_at(&bytes, 1), Some(-2));
        assert_eq!(i32_at(&bytes, 1), Some(-2));
        assert_eq!(u32_at(&bytes, 1), Some(0xFFFF_FFFE));
        assert_eq!(f32_at(&bytes, 5), Some(1.0));
    }

    #[test]
    fn a_read_ending_exactly_at_the_end_works() {
        let bytes = [1, 0, 0, 0];
        assert_eq!(u32_at(&bytes, 0), Some(1));
        assert_eq!(u16_at(&bytes, 2), Some(0));
    }

    #[test]
    fn a_short_or_out_of_range_read_is_none_not_a_panic() {
        let bytes = [1, 2, 3, 4];
        assert_eq!(u32_at(&bytes, 1), None);
        assert_eq!(u16_at(&bytes, 3), None);
        assert_eq!(i16_at(&bytes, 3), None);
        assert_eq!(i32_at(&bytes, 4), None);
        assert_eq!(f32_at(&bytes, 100), None);
        assert_eq!(u32_at(&bytes, usize::MAX), None);
        assert_eq!(u16_at(&bytes, usize::MAX - 1), None);
        assert_eq!(u32_at(&[], 0), None);
    }
}
