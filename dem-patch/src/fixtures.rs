//! Copies of `test-fixtures/ci_fixture.dem` for this crate's tests.

/// A real recording, whole (see `test-fixtures/README.md`).
pub(crate) fn ci_fixture() -> Vec<u8> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../test-fixtures/ci_fixture.dem"
    );
    std::fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// The fixture as a recording that never finished: it ends `short` bytes
/// before its directory, whose offset in the header is 0.
pub(crate) fn unfinished_recording(short: usize) -> Vec<u8> {
    let mut bytes = ci_fixture();
    let directory = i32::from_le_bytes(bytes[540..544].try_into().unwrap()) as usize;
    bytes.truncate(directory - short);
    bytes[540..544].fill(0);
    bytes
}
