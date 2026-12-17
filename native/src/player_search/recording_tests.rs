use super::*;
use std::io::Cursor;

fn key_of(bytes: &[u8]) -> Option<String> {
    recording_key(&mut Cursor::new(bytes))
}

fn fixture_start() -> (Vec<u8>, Start) {
    let fixture = crate::test_support::ci_fixture();
    let start = find_start(&mut Cursor::new(&fixture)).expect("the fixture has a start");
    (fixture, start)
}

#[test]
fn the_fixtures_start_is_its_server_info_then_the_first_playback_time() {
    let (fixture, start) = fixture_start();
    let info_at = start.server_info_at as usize;
    assert_eq!(fixture[info_at], 11, "svc_serverinfo");
    assert!(
        dod::server_info::read_server_info(&fixture[info_at..]).is_some(),
        "a server info reads there"
    );
    assert!(start.server_info.ends_with(b".bsp\0"));
    let at = start.message_at as usize;
    assert_eq!(fixture[at], SVC_TIME);
    assert!(start.message_at > start.server_info_at);
    assert_eq!(&fixture[at..at + start.message.len()], &start.message[..]);
}

#[test]
fn an_end_trim_and_a_cut_keep_the_key() {
    let (fixture, start) = fixture_start();
    let whole = key_of(&fixture).unwrap();
    // Cut a long way past the start, mid-frame: a trimmed or damaged copy.
    let cut = &fixture[..fixture.len() / 3];
    assert_eq!(key_of(cut).as_deref(), Some(whole.as_str()));
    // Cut just after the first playback message ends.
    let just = &fixture[..start.message_at as usize + start.message.len()];
    assert_eq!(key_of(just).as_deref(), Some(whole.as_str()));
}

#[test]
fn a_recording_started_at_another_server_time_has_another_key() {
    // Two recordings by one player in one map load share the signon; only
    // the playback's first server time tells them apart.
    let (mut fixture, start) = fixture_start();
    let whole = key_of(&fixture).unwrap();
    let time_at = start.message_at as usize + 1;
    let later = f32::from_le_bytes(fixture[time_at..time_at + 4].try_into().unwrap()) + 25.0;
    fixture[time_at..time_at + 4].copy_from_slice(&later.to_le_bytes());
    assert_ne!(key_of(&fixture).unwrap(), whole);
}

#[test]
fn another_map_load_or_another_frame_at_the_same_time_has_another_key() {
    let (fixture, start) = fixture_start();
    let whole = key_of(&fixture).unwrap();

    // The server's spawn count, right after the protocol: a restarted
    // server reaching the same map at another count.
    let mut other_load = fixture.clone();
    let spawn_at = start.server_info_at as usize + 5;
    other_load[spawn_at] ^= 0x01;
    assert_ne!(key_of(&other_load).unwrap(), whole);

    // The last byte of the first playback message: an HLTV proxy's clock
    // is rounded, so another match can start at the same time.
    let mut other_frame = fixture.clone();
    let last = start.message_at as usize + start.message.len() - 1;
    other_frame[last] ^= 0x01;
    assert_ne!(key_of(&other_frame).unwrap(), whole);
}

#[test]
fn a_start_that_cannot_be_walked_has_no_key() {
    let fixture = crate::test_support::ci_fixture();
    // Before the first playback message: no key, never a guess.
    assert_eq!(key_of(&fixture[..30_000]), None);
    // Not frames at all.
    let mut junk = fixture[..HEADER_BYTES as usize].to_vec();
    junk.extend_from_slice(&[0xee; 4096]);
    assert_eq!(key_of(&junk), None);
    // A network frame claiming a message longer than any.
    let mut huge = fixture[..HEADER_BYTES as usize].to_vec();
    huge.push(1);
    huge.extend_from_slice(&[0; 8 + NETMSG_LENGTH_AT]);
    huge.extend_from_slice(&i32::MAX.to_le_bytes());
    assert_eq!(key_of(&huge), None);
}

#[test]
fn the_roster_carries_the_key() {
    let fixture = crate::test_support::ci_fixture();
    let roster = super::super::roster::read_roster(
        std::path::Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../test-fixtures/ci_fixture.dem"
        )),
        &std::sync::atomic::AtomicBool::new(false),
    )
    .unwrap();
    assert!(roster.recording_read);
    assert_eq!(roster.recording, key_of(&fixture));
    assert!(roster.recording.is_some());
}
