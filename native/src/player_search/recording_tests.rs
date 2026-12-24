use super::*;
use std::io::Cursor;

fn key_of(bytes: &[u8]) -> Option<String> {
    recording_key(&mut Cursor::new(bytes)).expect("a byte slice never fails to read")
}

fn fixture_start() -> (Vec<u8>, Start) {
    let fixture = crate::test_support::ci_fixture();
    let Ok(start) = find_start(&mut Cursor::new(&fixture)) else {
        panic!("the fixture has a start");
    };
    (fixture, start)
}

/// Where the last message the key holds ends.
fn key_end(start: &Start) -> usize {
    let (at, len) = *start.message_spans.last().unwrap();
    at as usize + len
}

#[test]
fn the_fixtures_start_is_its_server_info_then_its_first_playback_messages() {
    let (fixture, start) = fixture_start();
    let info_at = start.server_info_at as usize;
    assert_eq!(fixture[info_at], 11, "svc_serverinfo");
    assert!(
        dod::server_info::read_server_info(&fixture[info_at..]).is_some(),
        "a server info reads there"
    );
    assert!(start.server_info.ends_with(b".bsp\0"));
    // At least the fewest, and on through the first with entities in it.
    let lengths: Vec<usize> = start.message_spans.iter().map(|s| s.1).collect();
    assert!(lengths.len() >= PLAYBACK_MESSAGES);
    assert!(lengths.iter().any(|l| *l > CONTENT_BYTES));
    if lengths.len() > PLAYBACK_MESSAGES {
        let (last, before) = lengths.split_last().unwrap();
        assert!(*last > CONTENT_BYTES && before.iter().all(|l| *l <= CONTENT_BYTES));
    }
    let (first_at, _) = start.message_spans[0];
    assert_eq!(fixture[first_at as usize], SVC_TIME);
    assert!(first_at > start.server_info_at);
    let mut expected = Vec::new();
    for &(at, len) in &start.message_spans {
        expected.extend_from_slice(&(len as u32).to_le_bytes());
        expected.extend_from_slice(&fixture[at as usize..at as usize + len]);
    }
    assert_eq!(start.messages, expected);
}

#[test]
fn an_end_trim_and_a_cut_keep_the_key() {
    let (fixture, start) = fixture_start();
    let whole = key_of(&fixture).unwrap();
    // Cut a long way past the start, mid-frame: a trimmed or damaged copy.
    let cut = &fixture[..fixture.len() / 3];
    assert_eq!(key_of(cut).as_deref(), Some(whole.as_str()));
    // Cut just after the last message the key holds ends.
    let just = &fixture[..key_end(&start)];
    assert_eq!(key_of(just).as_deref(), Some(whole.as_str()));
}

#[test]
fn a_cut_before_the_last_message_the_key_holds_has_no_key() {
    // Never a shorter key, which could match another recording's start.
    let (fixture, start) = fixture_start();
    assert_eq!(key_of(&fixture[..key_end(&start) - 1]), None);
}

#[test]
fn a_recording_started_at_another_server_time_has_another_key() {
    // Two recordings by one player in one map load share the signon; the
    // playback's first server time tells them apart.
    let (mut fixture, start) = fixture_start();
    let whole = key_of(&fixture).unwrap();
    let time_at = start.message_spans[0].0 as usize + 1;
    let later = f32::from_le_bytes(fixture[time_at..time_at + 4].try_into().unwrap()) + 25.0;
    fixture[time_at..time_at + 4].copy_from_slice(&later.to_le_bytes());
    assert_ne!(key_of(&fixture).unwrap(), whole);
}

#[test]
fn another_map_load_or_other_playback_messages_at_the_same_time_have_another_key() {
    let (fixture, start) = fixture_start();
    let whole = key_of(&fixture).unwrap();

    // The server's spawn count, right after the protocol: a restarted
    // server reaching the same map at another count.
    let mut other_load = fixture.clone();
    let spawn_at = start.server_info_at as usize + 5;
    other_load[spawn_at] ^= 0x01;
    assert_ne!(key_of(&other_load).unwrap(), whole);

    // The protocol, which the old-build fix rewrites in a copy (#1540): the
    // same recording.
    let mut other_protocol = fixture.clone();
    let protocol_at = start.server_info_at as usize + 1;
    other_protocol[protocol_at] = if fixture[protocol_at] == 48 { 47 } else { 48 };
    assert_eq!(key_of(&other_protocol).unwrap(), whole);

    // An HLTV proxy's clock is rounded and its first playback message is
    // often the clock alone, so two matches on one map load can start
    // alike: a later message (other players, other entities) differs.
    for n in [0, 1, PLAYBACK_MESSAGES - 1] {
        let (at, len) = start.message_spans[n];
        let mut other = fixture.clone();
        other[at as usize + len - 1] ^= 0x01;
        assert_ne!(key_of(&other).unwrap(), whole, "message {n}");
    }
}

/// A frame header of `kind`, then `body`.
fn frame(kind: u8, body: &[u8]) -> Vec<u8> {
    let mut bytes = vec![kind];
    bytes.extend_from_slice(&[0u8; 8]);
    bytes.extend_from_slice(body);
    bytes
}

/// The fixture's header, `frame`, then some zeros.
fn one_frame(frame: &[u8]) -> Vec<u8> {
    let mut bytes = crate::test_support::ci_fixture()[..HEADER_BYTES as usize].to_vec();
    bytes.extend_from_slice(frame);
    bytes.extend_from_slice(&[0u8; 64]);
    bytes
}

/// A network frame whose message length is `length`.
fn network(length: i32) -> Vec<u8> {
    let mut body = vec![0u8; NETMSG_LENGTH_AT];
    body.extend_from_slice(&length.to_le_bytes());
    frame(1, &body)
}

#[test]
fn starts_that_cannot_be_walked_have_no_key_and_never_panic() {
    let fixture = crate::test_support::ci_fixture();
    let header = HEADER_BYTES as usize;
    let mut junk = fixture[..header].to_vec();
    junk.extend_from_slice(&[0xee; 4096]);
    let mut torn = fixture[..header].to_vec();
    torn.extend_from_slice(&[1, 0, 0]);
    let cases: Vec<(&str, Vec<u8>)> = vec![
        (
            "before the first playback message",
            fixture[..30_000].to_vec(),
        ),
        ("not frames", junk),
        ("a message longer than any", one_frame(&network(i32::MAX))),
        ("a message of length -1", one_frame(&network(-1))),
        (
            "a sound sample of length -1",
            one_frame(&frame(8, &[0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff])),
        ),
        (
            "a sound sample of i32::MAX",
            one_frame(&frame(8, &[0, 0, 0, 0, 0xff, 0xff, 0xff, 0x7f])),
        ),
        (
            "a demo buffer of size -1",
            one_frame(&frame(9, &[0xff, 0xff, 0xff, 0xff])),
        ),
        ("ends inside a frame header", torn),
        ("the header alone", fixture[..header].to_vec()),
        ("shorter than the header", fixture[..100].to_vec()),
        ("empty", Vec::new()),
    ];
    for (what, bytes) in cases {
        assert_eq!(key_of(&bytes), None, "{what}");
    }
}

/// A reader that fails with an I/O error, not the file's end, once it has
/// given `good` bytes.
struct FailsAfter {
    inner: Cursor<Vec<u8>>,
    good: u64,
}

impl Read for FailsAfter {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let at = self.inner.position();
        if at >= self.good {
            return Err(std::io::Error::other("the drive went away"));
        }
        let n = buf.len().min((self.good - at) as usize);
        self.inner.read(&mut buf[..n])
    }
}

impl Seek for FailsAfter {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.inner.seek(to)
    }
}

#[test]
fn a_read_error_is_returned_not_taken_for_no_key() {
    let (fixture, start) = fixture_start();
    let first_at = start.message_spans[0].0;
    let mut failing = FailsAfter {
        inner: Cursor::new(fixture.clone()),
        good: first_at,
    };
    assert!(recording_key(&mut failing).is_err());
    // The file ending at that same place is a cut: no key, for good.
    assert_eq!(key_of(&fixture[..first_at as usize]), None);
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
    // And the server its first server info names, with its spawn count.
    let (_, start) = fixture_start();
    let info_at = start.server_info_at as usize;
    let server = roster.server.expect("the fixture's start names its server");
    assert_eq!(
        server.spawn_count,
        dod::le::i32_at(&fixture, info_at + 5).unwrap()
    );
    let host_at = info_at + super::super::roster::GAME_DIR_AT;
    let game_dir_end = host_at + fixture[host_at..].iter().position(|&b| b == 0).unwrap() + 1;
    let host_end = game_dir_end
        + fixture[game_dir_end..]
            .iter()
            .position(|&b| b == 0)
            .unwrap();
    assert_eq!(
        server.name,
        String::from_utf8_lossy(&fixture[game_dir_end..host_end]).trim()
    );
    assert!(!server.name.is_empty());
}

/// A network frame carrying `message`.
fn network_with(message: &[u8]) -> Vec<u8> {
    let mut bytes = network(message.len() as i32);
    bytes.extend_from_slice(message);
    bytes
}

/// The fixture up to its first playback frame, then 12 clock-only playback
/// messages (an HLTV start whose players stand still), then `content` (the
/// first frame with entities), then one more message. Also where the
/// content message starts.
fn clock_only_start(content: &[u8]) -> (Vec<u8>, usize) {
    let (fixture, start) = fixture_start();
    let first_frame = start.message_spans[0].0 as usize - FRAME_HEADER_BYTES - NETMSG_INFO_BYTES;
    let mut bytes = fixture[..first_frame].to_vec();
    for n in 0..12u8 {
        let mut clock = vec![SVC_TIME];
        clock.extend_from_slice(&(30.03f32 + f32::from(n) * 0.01).to_le_bytes());
        clock.extend_from_slice(&[0u8; 7]);
        bytes.extend_from_slice(&network_with(&clock));
    }
    bytes.extend_from_slice(&network_with(content));
    let content_at = bytes.len() - content.len();
    bytes.extend_from_slice(&network_with(&[SVC_TIME; 20]));
    bytes.extend_from_slice(&[0u8; 64]);
    (bytes, content_at)
}

#[test]
fn a_clock_only_start_is_read_on_to_the_first_frame_with_entities() {
    let content = [SVC_TIME; 100];
    let (bytes, content_at) = clock_only_start(&content);
    let Ok(start) = find_start(&mut Cursor::new(&bytes)) else {
        panic!("the start has a key");
    };
    assert_eq!(start.message_spans.len(), 13);
    assert_eq!(start.message_spans[12], (content_at as u64, content.len()));
    let whole = key_of(&bytes).unwrap();

    // Two matches that start alike differ in their first frame with entities.
    let mut other = bytes.clone();
    other[content_at + 50] ^= 0x01;
    assert_ne!(key_of(&other).unwrap(), whole);
    // A message after it is not in the key.
    let mut after = bytes.clone();
    after[content_at + content.len() + FRAME_HEADER_BYTES + NETMSG_INFO_BYTES + 5] ^= 0x01;
    assert_eq!(key_of(&after).unwrap(), whole);
    // Cut before that frame ends: no key, never the clock-only one.
    assert_eq!(key_of(&bytes[..content_at + content.len() - 1]), None);
}

#[test]
fn the_start_gives_the_user_ids_of_the_players_with_a_steamid() {
    // The fixture's recorder is its one player with a SteamID64 (the others
    // are bots): user id 3 in the LOADING section's userinfo.
    let (fixture, start) = fixture_start();
    let sid = "76561197961831029";
    assert_eq!(start.user_ids, BTreeMap::from([(sid.to_string(), 3)]));
    let server = read_start(&mut Cursor::new(&fixture))
        .unwrap()
        .and_then(|s| s.server)
        .unwrap();
    assert_eq!(server.user_ids, start.user_ids);

    // Another user id there: the user ids change, the key does not (a
    // reconnect is the same recording's start in every other byte).
    let first_playback = start.message_spans[0].0 as usize;
    let info_at = start.server_info_at as usize;
    let message_at = (info_at..first_playback)
        .find(|&at| {
            let text = &fixture[at + 6..first_playback];
            let text = &text[..text.iter().position(|&b| b == 0).unwrap_or(0)];
            fixture[at] == super::super::roster::SVC_UPDATE_USER_INFO
                && text.len() <= super::super::roster::MAX_USER_INFO
                && text.windows(sid.len()).any(|w| w == sid.as_bytes())
        })
        .expect("the recorder's userinfo is in the LOADING section");
    let mut other = fixture.clone();
    other[message_at + 2..message_at + 6].copy_from_slice(&9i32.to_le_bytes());
    let changed = read_start(&mut Cursor::new(&other)).unwrap().unwrap();
    assert_eq!(
        changed.server.unwrap().user_ids,
        BTreeMap::from([(sid.to_string(), 9)])
    );
    assert_eq!(Some(changed.key), key_of(&fixture));
}
