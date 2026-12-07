// patch/le_bytes.rs
// Little-endian numbers read from a demo's bytes. A demo that ends early, or
// whose offsets point past the data, is an error the caller returns: release
// builds abort on a panic, so none of these slice or unwrap on its own.

use std::io;

fn short_read(at: usize, wanted: usize) -> io::Error {
    io::Error::new(
        io::ErrorKind::UnexpectedEof,
        crate::messages::demo_bytes_too_short(at, wanted),
    )
}

fn array_at<const N: usize>(bytes: &[u8], at: usize) -> io::Result<[u8; N]> {
    at.checked_add(N)
        .and_then(|end| bytes.get(at..end))
        .and_then(|slice| <[u8; N]>::try_from(slice).ok())
        .ok_or_else(|| short_read(at, N))
}

/// The `i32` at byte `at`.
pub fn le_i32(bytes: &[u8], at: usize) -> io::Result<i32> {
    array_at(bytes, at).map(i32::from_le_bytes)
}

/// The `u32` at byte `at`.
pub fn le_u32(bytes: &[u8], at: usize) -> io::Result<u32> {
    array_at(bytes, at).map(u32::from_le_bytes)
}

/// The `f32` at byte `at`.
pub fn le_f32(bytes: &[u8], at: usize) -> io::Result<f32> {
    array_at(bytes, at).map(f32::from_le_bytes)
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
