// patch/le_bytes.rs
// Little-endian numbers read from a demo's bytes, as io errors over `dod::le`. A demo that ends early, or
// whose offsets point past the data, is an error the caller returns: release
// builds abort on a panic, so none of these slice or unwrap on its own.

use std::io;

fn short_read(at: usize, wanted: usize) -> io::Error {
    io::Error::new(
        io::ErrorKind::UnexpectedEof,
        crate::messages::demo_bytes_too_short(at, wanted),
    )
}

fn read<T>(
    bytes: &[u8],
    at: usize,
    wanted: usize,
    f: fn(&[u8], usize) -> Option<T>,
) -> io::Result<T> {
    f(bytes, at).ok_or_else(|| short_read(at, wanted))
}

/// The `i32` at byte `at`.
pub fn le_i32(bytes: &[u8], at: usize) -> io::Result<i32> {
    read(bytes, at, 4, dod::le::i32_at)
}

/// The `u32` at byte `at`.
pub fn le_u32(bytes: &[u8], at: usize) -> io::Result<u32> {
    read(bytes, at, 4, dod::le::u32_at)
}

/// The `f32` at byte `at`.
pub fn le_f32(bytes: &[u8], at: usize) -> io::Result<f32> {
    read(bytes, at, 4, dod::le::f32_at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_each_type_at_an_offset() {
        let bytes = [9, 0xFE, 0xFF, 0xFF, 0xFF, 0, 0, 0x80, 0x3F];
        assert_eq!(le_i32(&bytes, 1).unwrap(), -2);
        assert_eq!(le_u32(&bytes, 1).unwrap(), 0xFFFF_FFFE);
        assert_eq!(le_f32(&bytes, 5).unwrap(), 1.0);
    }

    #[test]
    fn a_short_or_out_of_range_read_is_an_error_not_a_panic() {
        let bytes = [1, 2, 3];
        assert!(le_i32(&bytes, 0).is_err());
        assert!(le_i32(&bytes, 100).is_err());
        assert!(le_u32(&bytes, usize::MAX).is_err());
        assert_eq!(
            le_f32(&bytes, 1).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
    }
}
