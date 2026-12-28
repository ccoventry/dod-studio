use super::*;
use crate::entity_replay::tests::{changes, delta, full};
use crate::tests_fixture::fixture;
use dem::nbit_num;
use dem::types::{Demo, FrameData, MessageData, NetMessage};

/// The demo player reading packets: its table, the fix, and every packet it
/// stored, whose number is its place in the list from 1.
#[derive(Default)]
struct Reader {
    table: Option<FrameTable>,
    history: PacketHistory,
    stored: Vec<u32>,
    /// What the table holds with nothing repointed.
    own: Vec<u32>,
}

impl Reader {
    fn of(sequences: impl IntoIterator<Item = u32>) -> Self {
        let mut reader = Self::default();
        sequences.into_iter().for_each(|s| reader.read(s));
        reader
    }

    /// The table as the packet `sequence` finds it.
    fn before(&mut self, sequence: u32) -> &mut FrameTable {
        let table = self.table.get_or_insert([0; 256]);
        self.history.repoint(table, sequence);
        table
    }

    fn read(&mut self, sequence: u32) {
        let number = self.stored.len() as u32 + 1;
        self.before(sequence)[low_byte(sequence)] = number;
        self.own.resize(256, 0);
        self.own[low_byte(sequence)] = number;
        self.stored.push(sequence);
    }

    /// The packet an update of `sequence` on the name `back` packets behind it
    /// is built on.
    fn base(&mut self, sequence: u32, back: u32) -> Option<u32> {
        let number = self.before(sequence)[low_byte(sequence.wrapping_sub(back))];
        (number != 0).then(|| self.stored[number as usize - 1])
    }
}

/// greetz1's case: 88001 names 87935, 66 back, and its slot had held 87999
/// since. Neither 87999 nor 88000 was recorded, so 87998 stands in.
#[test]
fn an_old_name_leads_to_the_packet_that_took_its_slot() {
    assert_eq!(Reader::of(87_900..88_001).base(88_001, 66), Some(87_999));
    assert_eq!(Reader::of(87_900..87_999).base(88_001, 66), Some(87_998));
}

#[test]
fn a_name_the_server_still_had_is_left_alone() {
    for back in 1..SERVER_FRAMES {
        let base = Reader::of(1000..1200).base(1200, back);
        assert_eq!(base, Some(1200 - back), "{back} back");
    }
}

/// 128 and 192 back share the slot of 64 back, the one the packet itself went
/// into: the server compared it with itself, so the packet before is nearest.
#[test]
fn a_name_several_rounds_back_leads_to_the_newest_round() {
    let newest = [
        (0, 1), // 256 back, in a stall that long: the packet names itself.
        (64, 1),
        (65, 1),
        (127, 63),
        (128, 1),
        (129, 1),
        (193, 1),
        (255, 63),
    ];
    for (back, newest) in newest {
        let base = Reader::of(1000..1300).base(1300, back);
        assert_eq!(base, Some(1300 - newest), "{back} back");
    }
}

/// A connection that drops both ways: the last packet the server knew of, 190,
/// is older than the last one recorded, 200, and none came for longer than the
/// server remembers.
#[test]
fn a_loss_longer_than_the_server_remembers_leads_to_the_last_packet_before_it() {
    assert_eq!(Reader::of(100..=200).base(271, 81), Some(200));
    let mut nothing_newer = Reader::of(100..=200);
    assert_eq!(nothing_newer.base(271, 71), Some(200));
}

/// Packets come and go as in a bad connection; every old name must lead to
/// the newest recorded packet at or before the slot's, and every other name
/// where it leads with no fix, even when its packet was never recorded.
#[test]
fn every_name_leads_to_the_nearest_recorded_packet_whatever_is_lost() {
    for burst in [0, 20, 63, 64, 100, 150, 300] {
        // A fixed sequence of pseudo-random numbers, the same every run.
        let mut random = 12345u32;
        let mut reader = Reader::default();
        for sequence in 1000..9000u32 {
            random = random.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            reader.own.resize(256, 0);
            let in_burst = sequence % 1000 < burst;
            if in_burst || (random >> 16).is_multiple_of(10) {
                continue;
            }
            let table = *reader.before(sequence);
            assert_eq!(
                table[low_byte(sequence)],
                reader.stored.len() as u32,
                "{sequence} names itself: the newest"
            );
            for back in 1..=0xff {
                let in_slot = match back % SERVER_FRAMES {
                    _ if back < SERVER_FRAMES => back,
                    0 => 1,
                    slot => slot,
                };
                let at = reader.stored.partition_point(|s| *s <= sequence - in_slot);
                let nearest = at.checked_sub(1).map(|at| reader.stored[at]);
                let base = match table[low_byte(sequence.wrapping_sub(back))] {
                    0 => None,
                    number => Some(reader.stored[number as usize - 1]),
                };
                let what = format!("{sequence}, {back} back, burst {burst}");
                if back < SERVER_FRAMES {
                    let own = reader.own[low_byte(sequence - back)];
                    assert_eq!(table[low_byte(sequence - back)], own, "{what}");
                } else {
                    assert_eq!(base, nearest, "{what}");
                }
            }
            reader.read(sequence);
        }
    }
}

/// `Core.dll` stores no packet without entities.
#[test]
fn a_packet_that_was_not_stored_is_not_led_to() {
    let mut reader = Reader::of(1000..1199);
    reader.before(1199);
    assert_eq!(reader.base(1200, 65), Some(1198));
    assert_eq!(reader.base(1200, 1), None, "as in Core.dll");
}

/// The next demo of a session, and a demo whose numbers start over.
#[test]
fn numbers_that_start_over_forget_the_packets_before() {
    for clears_table in [true, false] {
        let mut reader = Reader::of(1000..1300);
        if clears_table {
            reader.table = None;
            reader.own.clear();
        }
        reader.stored.clear();
        for sequence in (5000..5100).filter(|s| s % 7 != 0) {
            reader.read(sequence);
        }
        assert_eq!(reader.base(5100, 66), Some(5098), "{clears_table}");
        let table = *reader.before(5100);
        for name in (1..SERVER_FRAMES).map(|back| low_byte(5100 - back)) {
            assert_eq!(table[name], reader.own[name], "{name}, {clears_table}");
        }
    }
}

#[test]
fn no_packets_and_a_wrapped_sequence_are_safe() {
    assert_eq!(Reader::default().base(0, 200), None);
    let across = (u32::MAX - 69..=u32::MAX).chain(0..5);
    assert_eq!(Reader::of(across).base(5, 66), Some(3));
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
    let messages = [(10, full(&few)), (74, full(&many)), (76, update)];
    let held = |world| build_all(world, &messages)[2].0;
    let built = |held| Some(Built { declared: 54, held });
    assert_eq!(held(ViewdemoWorld::stock()), built(47));
    assert_eq!(held(ViewdemoWorld::repointed()), built(54));
}

/// The packet in the slot never reached the recorder, and an entity entered
/// in it: the update doesn't list it, so the packet standing in is one short.
/// `demo_old_updates` lowers the count for this case.
#[test]
fn an_entity_that_entered_in_a_lost_packet_is_still_missing() {
    let entity = |index: u16| (index, delta(&[("origin[0]", 1.0)]));
    let before: Vec<_> = (1..=54).map(entity).collect();
    let mut update = changes(10, &[(3, Some(delta(&[("origin[0]", 2.0)])))]);
    if let EngineMessage::SvcDeltaPacketEntities(u) = &mut update {
        u.entity_count = nbit_num!(55, 16);
    }
    let messages = [(10, full(&before)), (73, full(&before)), (76, update)];
    assert_eq!(
        build_all(ViewdemoWorld::repointed(), &messages)[2].0,
        Some(Built {
            declared: 55,
            held: 54
        })
    );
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
            let number = world.table[low_byte(*sequence)] as usize;
            (built, world.packets[number].clone())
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
    for mut world in [ViewdemoWorld::stock(), ViewdemoWorld::repointed()] {
        for (sequence, message) in &original {
            world.begin_packet(*sequence);
            world.build(*sequence, message);
        }
        let kept = world.packets.iter().filter(|p| !p.is_empty()).count();
        assert!(kept <= 256 + 65, "{kept} packets kept");
    }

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
