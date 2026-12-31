//! Repairs of demos a connection stall stops (#2297): the fixture with its
//! names made old, and stalls built packet by packet.

use super::old_names::{rename_old_updates, restate_old_names};
use super::tests::{playback_frames, repair};
use super::*;
use crate::entity_replay::tests::{changes, delta, full};
use dem::bit::BitSliceCast;
use dem::nbit_num;
use dem::types::{
    Delta, EngineMessage, Frame, FrameData, MessageData, NetMessage, SvcClientData,
    SvcDeltaPacketEntities, SvcHltv, SvcTime,
};
use std::collections::BTreeSet;

/// The packet every entity update and client data of `demo` names, by the
/// naming packet's sequence number.
fn names(demo: &Demo) -> Vec<(u32, u8)> {
    let mut names = Vec::new();
    for (sequence, messages) in crate::server_frames::packets(demo) {
        for message in messages {
            let NetMessage::EngineMessage(message) = message else {
                continue;
            };
            let name = match &**message {
                EngineMessage::SvcDeltaPacketEntities(update) => Some(&update.delta_sequence),
                EngineMessage::SvcClientData(data) => data.delta_update_mask.as_ref(),
                _ => None,
            };
            names.extend(name.map(|name| (sequence, name.to_u8())));
        }
    }
    names
}

/// The fixture as a server would have written it to a stalled recorder: from
/// its middle on, every name is 64 packets older than the packet the update
/// builds on, and each update declares `more` entities than it holds.
fn stalled_fixture(more: u32) -> Vec<u8> {
    let bytes = crate::tests_fixture::fixture();
    let mut demo = dem::open_demo_from_bytes(&bytes).expect("parses");
    let frames = &mut demo.directory.entries[1].frames;
    let middle = frames.len() / 2;
    let mut renamed = 0;
    for frame in &mut frames[middle..] {
        let FrameData::NetworkMessage(packet) = &mut frame.frame_data else {
            continue;
        };
        let MessageData::Parsed(messages) = packet.1.messages_mut() else {
            continue;
        };
        // Client data stands beside the entity update it is built with.
        let is_update = |m: &NetMessage| matches!(m, NetMessage::EngineMessage(m) if matches!(**m, EngineMessage::SvcDeltaPacketEntities(_)));
        if !messages.iter().any(is_update) {
            continue;
        }
        for message in messages {
            let NetMessage::EngineMessage(message) = message else {
                continue;
            };
            let older = |name: u8| dem::nbit_num!(name.wrapping_sub(64), 8);
            match &mut **message {
                EngineMessage::SvcDeltaPacketEntities(update) => {
                    update.delta_sequence = older(update.delta_sequence.to_u8());
                    let count = update.entity_count.to_u32() + more;
                    update.entity_count = dem::nbit_num!(count, 16);
                    renamed += 1;
                }
                EngineMessage::SvcClientData(data) => {
                    data.delta_update_mask =
                        data.delta_update_mask.as_ref().map(|n| older(n.to_u8()));
                }
                _ => {}
            }
        }
    }
    assert!(renamed > 1000, "{renamed}");
    demo.write_to_bytes_reusing_source_cancellable(&bytes, &|| false)
        .expect("writes")
        .expect("not cancelled")
}

/// Nothing is cut out: the repair gives every update the name of the packet
/// it was built on, which is what the healthy fixture names.
#[test]
fn a_connection_stall_is_repaired_by_naming_the_packets_the_server_used() {
    let healthy = dem::open_demo_from_bytes(&crate::tests_fixture::fixture()).expect("parses");
    assert_eq!(stall_stop_secs(&healthy), None);
    let stalled = stalled_fixture(0);
    let at = stall_stop_secs(&dem::open_demo_from_bytes(&stalled).expect("parses"));
    assert!(at.is_some_and(|at| at > 0.0), "{at:?}");

    let outcome = repair(&stalled).expect("repairs");
    let RepairOutcome::Repaired { bytes, report } = outcome else {
        panic!("not repaired: {outcome:?}");
    };
    assert!(report.stall_updates > 1000, "{report:?}");
    assert!(report.holes.is_empty() && !report.ends_at_last_hole);
    assert_eq!(report.percent_kept(), 100.0);
    let repaired = dem::open_demo_from_bytes(&bytes).expect("parses");
    assert_eq!(stall_stop_secs(&repaired), None);
    assert_eq!(names(&repaired), names(&healthy));
    assert_eq!(playback_frames(&bytes), playback_frames(&stalled));
    assert_eq!(repair(&bytes).expect("repairs"), RepairOutcome::NotDamaged);
}

/// An entity that entered in a packet that never arrived: no name brings it
/// back, so the count is what the update holds.
#[test]
fn a_stall_that_lost_an_entity_declares_what_it_holds() {
    let outcome = repair(&stalled_fixture(1)).expect("repairs");
    let RepairOutcome::Repaired { bytes, .. } = outcome else {
        panic!("not repaired: {outcome:?}");
    };
    let repaired = dem::open_demo_from_bytes(&bytes).expect("parses");
    let healthy = dem::open_demo_from_bytes(&crate::tests_fixture::fixture()).expect("parses");
    assert_eq!(
        StallCheck::of(&repaired).checks,
        StallCheck::of(&healthy).checks
    );
}

/// A demo with holes, or cut off, gets the stall put right as well: the game
/// would throw its updates away, which a repair never allows.
#[test]
fn a_stalled_demo_that_is_damaged_too_is_repaired_for_both() {
    let stalled = stalled_fixture(0);
    let mut with_a_hole = stalled.clone();
    let at = stalled.len() / 4;
    with_a_hole[at..at + 300_000].fill(0xEE);
    let cut_off = stalled[..stalled.len() * 9 / 10].to_vec();
    for (bytes, holes) in [(with_a_hole, 1), (cut_off, 0)] {
        let outcome = repair(&bytes).expect("repairs");
        let RepairOutcome::Repaired { bytes, report } = outcome else {
            panic!("not repaired: {outcome:?}");
        };
        assert_eq!(report.holes.len(), holes, "{report:?}");
        assert!(report.stall_updates > 1000, "{report:?}");
        assert_eq!(report.checks.discarded_packets, 0, "{report:?}");
        assert_eq!(report.checks.count_disagreements, 0, "{report:?}");
        let repaired = dem::open_demo_from_bytes(&bytes).expect("parses");
        assert_eq!(stall_stop_secs(&repaired), None);
    }
}

/// The packet the recorder's last acknowledgement was for, in [`stall`].
const HELD: u32 = 1000;

/// A stall as a server writes it: every update up to `last` names [`HELD`] and
/// is built on the packet its slot of 64 held by then ([`recorded`]).
fn stall(last: u32, lost: &[u32], world: impl Fn(u32) -> BTreeSet<u16>) -> Demo {
    let base_of = |sequence: u32| {
        let since = sequence - HELD;
        match since % 64 {
            0 => sequence,
            slot if since > 64 => sequence - slot,
            _ => HELD,
        }
    };
    recorded(last, lost, world, |_| HELD, base_of)
}

/// A full packet [`HELD`], then an update for each packet `p` up to `last` that
/// names `name_of(p)` and is built on `base_of(p)`, with client data beside it.
/// Packet `p` holds the entities `world(p)`; the packets in `lost` never
/// reached the recorder. Each packet's clock is its number.
fn recorded(
    last: u32,
    lost: &[u32],
    world: impl Fn(u32) -> BTreeSet<u16>,
    name_of: impl Fn(u32) -> u32,
    base_of: impl Fn(u32) -> u32,
) -> Demo {
    let mut demo = dem::open_demo_from_bytes(&crate::tests_fixture::fixture()).expect("parses");
    let frame = demo.directory.entries[1]
        .frames
        .iter()
        .find(|f| matches!(f.frame_data, FrameData::NetworkMessage(_)))
        .expect("a network frame")
        .clone();
    let packet = |sequence: u32, messages: Vec<EngineMessage>| {
        let mut frame = frame.clone();
        if let FrameData::NetworkMessage(packet) = &mut frame.frame_data {
            packet.1.sequence_info.incoming_sequence = sequence as i32;
            let messages = messages.into_iter().map(Box::new);
            *packet.1.messages_mut() =
                MessageData::Parsed(messages.map(NetMessage::EngineMessage).collect());
        }
        frame
    };
    let moved = || delta(&[("origin[0]", 1.0)]);
    let entities: Vec<(u16, Delta)> = world(HELD).into_iter().map(|e| (e, moved())).collect();
    let mut frames = vec![packet(HELD, vec![full(&entities)])];
    for sequence in HELD + 1..=last {
        if lost.contains(&sequence) {
            continue;
        }
        let (name, base) = (name_of(sequence), base_of(sequence));
        let (old, new) = (world(base), world(sequence));
        let mut listed: Vec<(u16, Option<Delta>)> = old
            .symmetric_difference(&new)
            .map(|e| (*e, new.contains(e).then(moved)))
            .collect();
        if base != sequence && !listed.iter().any(|(e, _)| *e == 3) {
            listed.push((3, Some(moved())));
        }
        listed.sort_by_key(|(e, _)| *e);
        let mut update = changes(name as i32, &listed);
        if let EngineMessage::SvcDeltaPacketEntities(update) = &mut update {
            update.entity_count = nbit_num!(new.len(), 16);
        }
        let client_data = SvcClientData {
            has_delta_update_mask: true,
            delta_update_mask: Some(nbit_num!(name & 0xff, 8)),
            client_data: Delta::default(),
            weapon_data: None,
        };
        let time = SvcTime {
            time: sequence as f32,
        };
        frames.push(packet(
            sequence,
            vec![
                EngineMessage::SvcTime(time),
                EngineMessage::SvcClientData(client_data),
                update,
            ],
        ));
        // The engine writes a second frame of a packet now and then.
        frames.push(packet(sequence, Vec::new()));
    }
    demo.directory.entries.truncate(2);
    demo.directory.entries[0].frames.clear();
    demo.directory.entries[1].frames = frames;
    demo
}

/// The entity update in `frame`, if it holds one.
fn update_of(frame: &mut Frame) -> Option<&mut SvcDeltaPacketEntities> {
    let FrameData::NetworkMessage(packet) = &mut frame.frame_data else {
        return None;
    };
    let MessageData::Parsed(messages) = packet.1.messages_mut() else {
        return None;
    };
    messages.iter_mut().find_map(|message| match message {
        NetMessage::EngineMessage(message) => match &mut **message {
            EngineMessage::SvcDeltaPacketEntities(update) => Some(update),
            _ => None,
        },
        _ => None,
    })
}

/// 47 entities, and 7 more from the 10th packet of the stall on: greetz1's
/// numbers.
fn greetz1(packet: u32) -> BTreeSet<u16> {
    let last = if packet < HELD + 10 { 47 } else { 54 };
    (1..=last).collect()
}

/// Repairs `demo` in place and gives what its checks say.
fn repaired(demo: &mut Demo) -> Vec<Refusal> {
    let before = StallCheck::of(demo);
    assert!(before.stop_secs.is_some(), "{before:?}");
    assert!(restate_old_names(demo) > 0);
    let after = StallCheck::of(demo);
    assert_eq!(after.checks.discarded_packets, 0, "{after:?}");
    assert_eq!(after.checks.count_disagreements, 0, "{after:?}");
    after.refusals(&before)
}

/// `solifotw-greetz1`'s stall. `playdemo` throws away the update exactly 63
/// back too, and the ones after it are built on that packet, so it needs a
/// nearer name for them to hold what they declare there.
#[test]
fn a_stall_whose_slot_packet_was_lost_builds_on_the_one_before_it() {
    let mut demo = stall(HELD + 84, &[HELD + 64, HELD + 65], greetz1);
    // The first update past the ring: 66 back, as in greetz1.
    assert_eq!(stall_stop_secs(&demo), Some((HELD + 66) as f32));
    assert_eq!(repaired(&mut demo), []);
    let names = names(&demo);
    let name_of = |sequence: u32| -> Vec<u32> {
        let named = names.iter().filter(|(s, _)| *s == sequence);
        named
            .map(|(s, name)| s - crate::server_frames::packets_back(*s, *name))
            .collect()
    };
    // Client data, then the update.
    assert_eq!(name_of(HELD + 62), [HELD, HELD]);
    assert_eq!(name_of(HELD + 63), [HELD, HELD + 1]);
    assert_eq!(name_of(HELD + 66), [HELD + 63, HELD + 63]);
    assert_eq!(name_of(HELD + 84), [HELD + 63, HELD + 63]);
}

/// Entity 60 enters and entity 5 leaves in the lost packet, each alone: no
/// update lists it, and the count is what the update holds either way.
#[test]
fn an_entity_that_entered_or_left_in_a_lost_packet_is_counted_as_held() {
    for (entered, left) in [(true, false), (false, true)] {
        let world = |packet: u32| {
            let mut entities = greetz1(packet);
            if packet >= HELD + 64 {
                if entered {
                    entities.insert(60);
                }
                if left {
                    entities.remove(&5);
                }
            }
            entities
        };
        let mut demo = stall(HELD + 90, &[HELD + 64], world);
        assert_eq!(repaired(&mut demo), [], "entered {entered}, left {left}");
    }
}

/// Past 256 packets the one-byte names wrap: an update can look a few packets
/// old, be built on one of hundreds before, and stop `viewdemo`.
#[test]
fn a_stall_long_enough_to_wrap_the_names_is_found_and_repaired() {
    let slots: Vec<u32> = (1..=5).map(|round| HELD + 64 * round).collect();
    let mut demo = stall(HELD + 330, &slots, greetz1);
    assert_eq!(repaired(&mut demo), []);
    // The names before the wrap alone are fine, the ones after it stop.
    let world = |packet: u32| match packet {
        p if p >= HELD + 256 => (1..=60).collect(),
        _ => (1..=47).collect(),
    };
    let mut demo = stall(HELD + 330, &slots, world);
    assert!(stall_stop_secs(&demo).is_some_and(|at| at > (HELD + 256) as f32));
    assert_eq!(repaired(&mut demo), []);
}

/// The packet 256 after the held one names itself, and the ones after that
/// look recent: 0 to 62 back, whether the packet they lead to arrived or not.
#[test]
fn a_stall_longer_than_a_name_holds_what_it_declares_whatever_was_lost() {
    for (last, lost) in [
        (HELD + 310, HELD + 64),
        (HELD + 330, HELD + 256),
        (HELD + 400, HELD + 320),
    ] {
        let mut demo = stall(last, &[lost], greetz1);
        assert_eq!(repaired(&mut demo), [], "{lost} lost, up to {last}");
        if lost == HELD + 256 {
            // 63 back by its low byte, and that packet was lost: client data
            // and update both get the one after it.
            let nearer = (HELD + 257) & 0xff;
            let named = names(&demo).into_iter().filter(|(s, _)| *s == HELD + 319);
            let named: Vec<u32> = named.map(|(_, name)| name.into()).collect();
            assert_eq!(named, [nearer, nearer]);
        }
    }
}

/// A hole too short for a snapshot stays a gap in the repaired copy, with the
/// updates after it on packets it lost: not a stall to offer a repair for.
#[test]
fn a_gap_left_by_a_hole_is_not_taken_for_a_stall() {
    let world = |packet: u32| -> BTreeSet<u16> {
        let last = if packet < HELD + 200 { 47 } else { 54 };
        (1..=last).collect()
    };
    let lost: Vec<u32> = (HELD + 300..HELD + 380).collect();
    let mut demo = recorded(HELD + 599, &lost, world, |p| p - 1, |p| p - 1);
    entity_count::restate_entity_counts(&mut demo);
    assert_eq!(stall_stop_secs(&demo), None);
}

/// Numbers that start over (a new map) jump back, which is no drop.
#[test]
fn numbers_that_start_over_are_not_taken_for_a_stall() {
    let mut demo = stall(HELD + 5, &[], greetz1);
    let frames = &mut demo.directory.entries[1].frames;
    let mut map_before = frames[0].clone();
    if let FrameData::NetworkMessage(packet) = &mut map_before.frame_data {
        packet.1.sequence_info.incoming_sequence = (HELD + 40) as i32;
    }
    // The first update of the new map comes up short.
    let update = frames.iter_mut().find_map(update_of).expect("an update");
    update.entity_count = nbit_num!(60, 16);
    frames.insert(1, map_before);
    assert_eq!(stall_stop_secs(&demo), None);
}

/// Nothing arrived for more packets than a name may lead back: `playdemo`
/// throws the first updates after it away, repaired or not.
#[test]
fn a_stall_that_lost_every_packet_keeps_the_names_nothing_can_replace() {
    let lost: Vec<u32> = (HELD + 1..=HELD + 70).collect();
    let mut demo = stall(HELD + 90, &lost, greetz1);
    let before = StallCheck::of(&demo);
    let old_names = names(&demo);
    assert!(before.stop_secs.is_some());
    assert_eq!(restate_old_names(&mut demo), 20);
    let after = StallCheck::of(&demo);
    assert_eq!(after.refusals(&before), []);
    assert_eq!(names(&demo), old_names);
}

/// After 255 lost packets a name looks recent again: nothing but the drop says
/// that the update after it is short.
#[test]
fn a_drop_that_wraps_the_names_is_found_and_no_longer_stops_viewdemo() {
    let lost: Vec<u32> = (HELD + 1..=HELD + 300).collect();
    for last in [HELD + 310, HELD + 340] {
        let mut demo = stall(last, &lost, greetz1);
        let before = StallCheck::of(&demo);
        assert_eq!(before.stop_secs, Some((HELD + 301) as f32));
        assert!(restate_old_names(&mut demo) > 0);
        assert_eq!(StallCheck::of(&demo).refusals(&before), [], "up to {last}");
        let mut world = crate::server_frames::ViewdemoWorld::stock();
        for (sequence, messages) in crate::server_frames::packets(&demo) {
            for message in messages {
                if let NetMessage::EngineMessage(message) = message
                    && let Some(built) = world.build(sequence, message)
                {
                    assert!(built.held >= built.declared, "{sequence}: {built:?}");
                }
            }
        }
    }
}

/// How many updates `playdemo` throws away once a cut-off demo's repair has
/// renamed and counted: any at all refuse it.
fn thrown_away_after_repair(mut demo: Demo) -> usize {
    rename_old_updates(&mut demo);
    entity_count::restate_entity_counts(&mut demo);
    StallCheck::of(&demo).checks.discarded_packets
}

/// 61 lost packets leave the last one before the drop near enough to build
/// on; 62 don't, unless the server sends a full update and builds on that.
#[test]
fn a_cut_off_demo_is_refused_once_62_packets_were_lost() {
    let lost = |n: u32| (HELD + 1..=HELD + n).collect::<Vec<u32>>();
    // The server builds on the last packet it knows arrived, HELD, all along.
    let held = |n: u32| recorded(HELD + n + 1, &lost(n), greetz1, |_| HELD, |_| HELD);
    assert_eq!(thrown_away_after_repair(held(61)), 0);
    assert_eq!(thrown_away_after_repair(held(62)), 1);

    let back = HELD + 71;
    let known = |sequence: u32| if sequence > back { back } else { HELD };
    let mut demo = recorded(back + 20, &lost(70), greetz1, known, known);
    let first = &mut demo.directory.entries[1].frames[1];
    let FrameData::NetworkMessage(packet) = &mut first.frame_data else {
        panic!("not a network frame");
    };
    let entities: Vec<(u16, Delta)> = greetz1(back)
        .into_iter()
        .map(|e| (e, delta(&[("origin[0]", 1.0)])))
        .collect();
    *packet.1.messages_mut() =
        MessageData::Parsed(vec![NetMessage::EngineMessage(Box::new(full(&entities)))]);
    assert_eq!(thrown_away_after_repair(demo), 0);
}

/// The held name looks recent when the drop ends, so `playdemo` builds on
/// another packet than `viewdemo`, and no count fits both.
#[test]
fn a_drop_late_in_a_long_stall_is_refused() {
    let lost: Vec<u32> = (HELD + 201..=HELD + 270).collect();
    let mut demo = stall(HELD + 300, &lost, greetz1);
    let before = StallCheck::of(&demo);
    restate_old_names(&mut demo);
    let refusals = StallCheck::of(&demo).refusals(&before);
    assert!(
        matches!(refusals[..], [Refusal::CountsDisagree { .. }]),
        "{refusals:?}"
    );
}

/// A hole looks like a drop: it is no stall, and no update of it is renamed.
#[test]
fn a_hole_alone_is_not_reported_as_a_stall() {
    let mut bytes = crate::tests_fixture::fixture();
    let at = bytes.len() / 2;
    bytes[at..at + 300_000].fill(0xEE);
    let outcome = repair(&bytes).expect("repairs");
    let RepairOutcome::Repaired { report, .. } = outcome else {
        panic!("not repaired: {outcome:?}");
    };
    assert_eq!((report.holes.len(), report.stall_updates), (1, 0));
}

/// An update that holds more than it declares is the dangerous kind.
#[test]
fn a_wrong_count_is_told_apart_by_its_direction() {
    for (off_by, holds_more) in [(-1, true), (1, false)] {
        let mut demo = stall(HELD + 5, &[], greetz1);
        let frames = &mut demo.directory.entries[1].frames;
        let update = frames.iter_mut().rev().find_map(update_of);
        let update = update.expect("an update");
        let count = update.entity_count.to_u32() as i32 + off_by;
        update.entity_count = nbit_num!(count, 16);
        let walk = entity_count::check_entity_counts(&demo);
        let found: Vec<bool> = walk.disagreeing.into_values().collect();
        assert_eq!(found, [holds_more], "{off_by}");
    }
}

/// A new map starts its numbers over, and no name there leads to a packet of
/// the map before, near as its number is.
#[test]
fn names_after_numbers_start_over_lead_to_no_packet_of_the_map_before() {
    let lost: Vec<u32> = (HELD + 31..=HELD + 100).collect();
    let mut demo = stall(HELD + 110, &lost, greetz1);
    let old_names = names(&demo);
    let frames = &mut demo.directory.entries[1].frames;
    let mut map_before = frames[0].clone();
    if let FrameData::NetworkMessage(packet) = &mut map_before.frame_data {
        packet.1.sequence_info.incoming_sequence = (HELD + 64) as i32;
    }
    frames.insert(0, map_before);
    assert!(restate_old_names(&mut demo) > 0);
    assert_eq!(names(&demo), old_names);
}

/// Client data alone says nothing: a repair's own filler frames carry old names
/// in theirs.
#[test]
fn client_data_keeps_its_name_beside_an_update_that_keeps_its_own() {
    let mut demo = stall(HELD + 84, &[HELD + 64], greetz1);
    let frames = &mut demo.directory.entries[1].frames;
    let last = frames.iter_mut().rev().find_map(update_of);
    last.expect("an update").delta_sequence = nbit_num!((HELD + 83) & 0xff, 8);
    let old = names(&demo).split_off(names(&demo).len() - 2);
    assert!(restate_old_names(&mut demo) > 0);
    let new = names(&demo).split_off(names(&demo).len() - 2);
    assert_eq!(new, old);
}

#[test]
fn an_hltv_demo_is_never_taken_for_stalled() {
    let mut demo = stall(HELD + 84, &[HELD + 64], greetz1);
    let frame = &mut demo.directory.entries[1].frames[0];
    if let FrameData::NetworkMessage(packet) = &mut frame.frame_data
        && let MessageData::Parsed(messages) = packet.1.messages_mut()
    {
        let hltv = EngineMessage::SvcHltv(SvcHltv { mode: 0 });
        messages.push(NetMessage::EngineMessage(Box::new(hltv)));
    }
    assert_eq!(stall_stop_secs(&demo), None);
    let old = names(&demo);
    assert_eq!(restate_old_names(&mut demo), 0);
    assert_eq!(names(&demo), old);
}

/// The scan reads it off the file, for Studio's queue to carry.
#[test]
fn an_analysis_says_where_a_stall_stops_the_demo() {
    let at = |bytes: &[u8]| {
        let analysis = crate::Analysis::try_from_bytes(bytes).expect("analyses");
        analysis.demo_info.stall_stop_secs
    };
    assert!(at(&stalled_fixture(0)).is_some_and(|at| at > 0.0));
    assert_eq!(at(&crate::tests_fixture::fixture()), None);
}

/// A result may have the original's faults, none of its own.
#[test]
fn a_stalls_repair_is_refused_for_what_it_makes_worse() {
    let check = |frames, discarded_packets, disagreeing: &[(usize, bool)], stop_secs| StallCheck {
        checks: RepairChecks {
            frames,
            discarded_packets,
            ..Default::default()
        },
        disagreeing: disagreeing
            .iter()
            .map(|(frame, holds_more)| ((1, *frame, 0), *holds_more))
            .collect(),
        stop_secs,
    };
    let old = [(4, false), (5, true), (6, true)];
    let before = check(10, 3, &old, Some(1.0));
    let refused = |after: StallCheck| after.refusals(&before);
    assert_eq!(refused(check(10, 3, &old, None)), []);
    assert_eq!(refused(check(10, 3, &[(5, false)], None)), []);
    assert_eq!(refused(check(10, 0, &[], None)), []);
    assert_eq!(
        refused(check(9, 0, &[], None)),
        [Refusal::FramesLost {
            kept: 10,
            parsed: 9
        }]
    );
    assert_eq!(
        refused(check(10, 5, &[], None)),
        [Refusal::PacketsDiscarded { count: 2 }]
    );
    // Fewer than before, and one of them new.
    assert_eq!(
        refused(check(10, 0, &[(4, false), (7, false)], None)),
        [Refusal::CountsDisagree { count: 1 }]
    );
    // It declared more than it held, and now holds more than it declares.
    assert_eq!(
        refused(check(10, 0, &[(4, true)], None)),
        [Refusal::CountsDisagree { count: 1 }]
    );
    assert_eq!(
        refused(check(10, 0, &[], Some(2.0))),
        [Refusal::StillStalls { at_secs: 2.0 }]
    );
}

/// The search for the directory puts a stalled demo right without looking for
/// gaps, and the frames behind a stray section end were gone: a stall and a
/// wrong address at once keep every frame too.
#[test]
fn a_stalled_demo_with_a_stray_section_end_keeps_what_follows_it() {
    use super::frame_walk::{DEMO_HEADER_SIZE, DIRECTORY_OFFSET_POS, NEXT_SECTION};
    let mut bytes = stalled_fixture(1);
    let frames = playback_frames(&bytes).len();
    let end = super::frame_walk::frames_end(&bytes);
    let (starts, _) = super::frame_walk::frame_starts(&bytes, DEMO_HEADER_SIZE, end);
    let at = starts[starts.len() * 3 / 4];
    let stray = [NEXT_SECTION, 0, 0, 0, 0, 0, 0, 0, 0];
    bytes.splice(at..at, stray);
    bytes[DIRECTORY_OFFSET_POS..DEMO_HEADER_SIZE].fill(0);
    let RepairOutcome::Repaired { bytes, report } = repair(&bytes).unwrap() else {
        panic!("not repaired");
    };
    let kept = playback_frames(&bytes).len();
    assert!(kept + 1 >= frames, "{kept} of {frames}: {report:?}");
}
