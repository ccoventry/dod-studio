use super::*;
use crate::entity_replay::tests::{changes, delta, full};
use crate::tests_fixture::fixture;
use dem::nbit_num;
use dem::types::{Demo, FrameData, MessageData, NetMessage};

/// A table in which the demo player read `sequences`, in order.
fn table_of(sequences: impl IntoIterator<Item = u32>) -> FrameTable {
    let mut table = [0; 256];
    for (at, sequence) in sequences.into_iter().enumerate() {
        table[(sequence & 0xff) as usize] = at as u32 + 1;
    }
    table
}

fn repointed(mut table: FrameTable, sequence: u32) -> FrameTable {
    repoint_old_names(&mut table, sequence);
    table
}

/// greetz1's case: 88001 names 87935, 66 back, and its slot had held 87999
/// since. Neither 87999 nor 88000 was recorded, so 87998 stands in.
#[test]
fn an_old_name_leads_to_the_packet_that_took_its_slot() {
    let all = table_of(87_900..88_001);
    let id_of = |sequence: u32| sequence - 87_900 + 1;
    let name = (87_935u32 & 0xff) as usize;
    assert_eq!(all[name], id_of(87_935));
    assert_eq!(repointed(all, 88_001)[name], id_of(87_999));

    let lost_two = table_of(87_900..87_999);
    assert_eq!(repointed(lost_two, 88_001)[name], id_of(87_998));
}

#[test]
fn a_name_the_server_still_had_is_left_alone() {
    let table = table_of(1000..1200);
    let after = repointed(table, 1200);
    for back in 1..SERVER_FRAMES {
        let slot = ((1200 - back) & 0xff) as usize;
        assert_eq!(after[slot], table[slot], "{back} back");
    }
}

/// 128 and 192 back share the slot of 64 back.
#[test]
fn a_name_several_rounds_back_leads_to_the_newest_round() {
    let after = repointed(table_of(1000..1300), 1300);
    let id_of = |sequence: u32| sequence - 1000 + 1;
    for (back, newest) in [(65, 1), (129, 1), (193, 1), (255, 63), (127, 63)] {
        let slot = ((1300 - back) & 0xff) as usize;
        assert_eq!(after[slot], id_of(1300 - newest), "{back} back");
    }
}

/// The slot the packet itself went into: the server compared it with itself.
#[test]
fn a_name_exactly_64_back_leads_to_the_packet_before() {
    let after = repointed(table_of(1000..1200), 1200);
    assert_eq!(after[((1200 - 64) & 0xff) as usize], 200, "1199");
}

/// Nothing was recorded since the named packet, so there is nothing nearer.
#[test]
fn a_name_with_nothing_newer_keeps_its_packet() {
    let table = table_of(1000..1100);
    let after = repointed(table, 1200);
    assert_eq!(after[(1099 & 0xff) as usize], 100);
}

/// An entry a lost packet left from 256 back never counts as recent.
#[test]
fn a_lost_packets_old_entry_is_not_taken_for_a_new_one() {
    let table = table_of((1000..1300).filter(|s| *s != 1299));
    let after = repointed(table, 1300);
    let newest = table[(1298 & 0xff) as usize];
    assert_eq!(after[((1300 - 65) & 0xff) as usize], newest);
}

/// The first packets of a demo, and the numbers' wrap at `u32::MAX`.
#[test]
fn an_empty_table_and_a_wrapped_sequence_are_safe() {
    assert_eq!(repointed([0; 256], 0), [0; 256]);
    assert_eq!(repointed([0; 256], u32::MAX), [0; 256]);
    let across = table_of((u32::MAX - 69..=u32::MAX).chain(0..5));
    let after = repointed(across, 5);
    assert_eq!(after[((5u32.wrapping_sub(66)) & 0xff) as usize], 74, "3");
}

/// The server builds on the newer packet and names the older: built by the
/// name, the update holds fewer entities than it declares.
#[test]
fn an_update_on_a_reused_slot_holds_what_it_declares_again() {
    let entity = |index: u16| (index, delta(&[("origin[0]", 1.0)]));
    let few: Vec<_> = (1..=47).map(entity).collect();
    let many: Vec<_> = (1..=54).map(entity).collect();
    let mut update = changes(10, &[(3, Some(delta(&[("origin[0]", 2.0)])))]);
    if let EngineMessage::SvcDeltaPacketEntities(u) = &mut update {
        u.entity_count = nbit_num!(54, 16);
    }
    let held = |mut world: ViewdemoWorld| {
        world.build(10, &full(&few));
        world.build(74, &full(&many));
        world.begin_packet(76);
        world.build(76, &update)
    };
    let built = |held| Some(Built { declared: 54, held });
    assert_eq!(held(ViewdemoWorld::stock()), built(47));
    assert_eq!(held(ViewdemoWorld::repointed()), built(54));
}

/// Every entity message of `demo`, with its packet's sequence number.
fn entity_messages(demo: &Demo) -> Vec<(u32, EngineMessage)> {
    let mut found = Vec::new();
    for frame in demo.directory.entries.iter().flat_map(|e| &e.frames) {
        let FrameData::NetworkMessage(packet) = &frame.frame_data else {
            continue;
        };
        let MessageData::Parsed(messages) = &packet.1.messages else {
            continue;
        };
        for message in messages {
            if let NetMessage::EngineMessage(message) = message
                && matches!(
                    **message,
                    EngineMessage::SvcPacketEntities(_) | EngineMessage::SvcDeltaPacketEntities(_)
                )
            {
                let sequence = packet.1.sequence_info.incoming_sequence as u32;
                found.push((sequence, (**message).clone()));
            }
        }
    }
    found
}

/// What each update builds, and the entities it then holds.
fn build_all(
    mut world: ViewdemoWorld,
    messages: &[(u32, EngineMessage)],
) -> Vec<(Option<Built>, Vec<u16>)> {
    messages
        .iter()
        .map(|(sequence, message)| {
            world.begin_packet(*sequence);
            let built = world.build(*sequence, message);
            (built, world.named((*sequence & 0xff) as u8).to_vec())
        })
        .collect()
}

/// A real recording, with every update from the middle on naming the packet
/// 64 before the one it was built on, as a stalled server would: read by the
/// names it comes apart, and repointed it is the original again.
#[test]
fn a_recording_with_old_names_builds_as_the_original_did() {
    let demo = dem::open_demo_from_bytes(&fixture()).unwrap();
    let original = entity_messages(&demo);
    let built = build_all(ViewdemoWorld::stock(), &original);
    assert!(
        built
            .iter()
            .all(|(b, _)| b.is_some_and(|b| b.declared == b.held))
    );
    assert_eq!(built, build_all(ViewdemoWorld::repointed(), &original));

    let mut old_names = original.clone();
    let mut renamed = 0;
    for (sequence, message) in old_names.iter_mut().skip(original.len() / 2) {
        if let EngineMessage::SvcDeltaPacketEntities(update) = message {
            let name = update.delta_sequence.to_u8();
            assert!(packets_back(*sequence, name) < SERVER_FRAMES);
            update.delta_sequence = nbit_num!(name.wrapping_sub(64), 8);
            renamed += 1;
        }
    }
    assert!(renamed > 1000, "{renamed}");
    let by_name = build_all(ViewdemoWorld::stock(), &old_names);
    assert!(
        by_name
            .iter()
            .flat_map(|(b, _)| b)
            .any(|b| b.held != b.declared)
    );
    assert_eq!(build_all(ViewdemoWorld::repointed(), &old_names), built);
}
