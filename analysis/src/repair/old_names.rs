//! Repairing updates that name a packet the server no longer had (#2297), so
//! `viewdemo` plays on past a recorder's connection stall without DoD
//! Studio too.
//!
//! The server built each such update on the newer packet in the same slot of
//! its ring (`server_frames` has the whole story). The repair names that
//! packet, or the newest recorded one before it when it was lost. It is what
//! `goldsrc-hooks`' `demo_old_updates` does while such a demo plays, written
//! into a copy, with two differences, since `playdemo` plays the copy too:
//!
//! - `playdemo` throws away an update that names a packet 63 or more back
//!   (`CL_FlushEntityPacket`) and keeps an empty one in its place. The last
//!   packet before the slot is written again is 63 back, and the updates after
//!   it can be built on it, so it gets a nearer name as well: the oldest
//!   recorded packet less than 63 back.
//! - `hw.dll` allocates a packet from its declared count, so the count is set
//!   to what the update holds, more or fewer: an entity that entered or left
//!   in a lost packet is in no update.

use std::collections::VecDeque;

use dem::bit::BitSliceCast;
use dem::nbit_num;
use dem::types::{Demo, EngineMessage, FrameData, MessageData, NetMessage};

use crate::server_frames::{SERVER_FRAMES, ViewdemoWorld, packets_back, slot_packets_back};

/// `playdemo` throws away an update that names a packet this far back.
const THROWN_AWAY_FROM: u32 = SERVER_FRAMES - 1;

/// Where a message is in a demo: its directory entry, frame and place in the
/// frame's messages.
type Place = (usize, usize, usize);

/// Gives every update of `demo` that names a packet the server no longer had,
/// or one `playdemo` throws away, the name of the packet nearest to the one it
/// was built on, with the client data beside it, and sets those updates' counts
/// to what they hold. Returns how many updates it changed.
pub(crate) fn restate_old_names(demo: &mut Demo) -> usize {
    let changes = find_old_names(demo);
    let mut updates = 0;
    for &(place, name) in &changes {
        edit_message(demo, place, |message| match message {
            EngineMessage::SvcDeltaPacketEntities(update) => {
                update.delta_sequence = nbit_num!(name, 8);
                updates += 1;
            }
            EngineMessage::SvcClientData(data) => {
                data.delta_update_mask = Some(nbit_num!(name, 8));
            }
            _ => {}
        });
    }
    if let Some(&(first, _)) = changes.first() {
        restate_counts(demo, first);
    }
    updates
}

/// Every network packet of `demo` with entities or without: its entry and
/// frame, its sequence number and its messages.
fn packets(demo: &Demo) -> impl Iterator<Item = (usize, usize, u32, &[NetMessage])> {
    let entries = demo.directory.entries.iter().enumerate();
    entries.flat_map(|(entry, e)| {
        e.frames.iter().enumerate().filter_map(move |(frame, f)| {
            let FrameData::NetworkMessage(packet) = &f.frame_data else {
                return None;
            };
            let MessageData::Parsed(messages) = &packet.1.messages else {
                return None;
            };
            let sequence = packet.1.sequence_info.incoming_sequence as u32;
            Some((entry, frame, sequence, messages.as_slice()))
        })
    })
}

/// Every message to rename, with the low byte of the packet to name instead,
/// in the demo's order. An update with nothing nearer recorded is left as it
/// is. Client data is renamed only beside an update that is: a repair's own
/// filler frames carry old names in theirs on purpose (`snapshot.rs`).
fn find_old_names(demo: &Demo) -> Vec<(Place, u8)> {
    let mut changes = Vec::new();
    // The packets a name can lead to, newest last: `viewdemo` stores only
    // those with an entity update.
    let mut recorded: VecDeque<u32> = VecDeque::new();
    for (entry, frame, sequence, messages) in packets(demo) {
        // Numbers that start over (a new map): nothing before counts. The
        // same number twice is one packet in two frames.
        if recorded.back().is_some_and(|last| sequence < *last) {
            recorded.clear();
        }
        let mut has_entities = false;
        let mut client_data = None;
        let mut update = None;
        for (message, m) in messages.iter().enumerate() {
            let NetMessage::EngineMessage(m) = m else {
                continue;
            };
            let place = (entry, frame, message);
            match &**m {
                EngineMessage::SvcPacketEntities(_) => has_entities = true,
                EngineMessage::SvcDeltaPacketEntities(u) => {
                    has_entities = true;
                    let back = packets_back(sequence, u.delta_sequence.to_u8());
                    update = nearest_name(&recorded, sequence, back, THROWN_AWAY_FROM)
                        .map(|name| (place, name));
                }
                EngineMessage::SvcClientData(data) => {
                    client_data = data.delta_update_mask.as_ref().and_then(|name| {
                        let back = packets_back(sequence, name.to_u8());
                        // `playdemo` throws no client data away: 63 back is
                        // the server's own name for it.
                        nearest_name(&recorded, sequence, back, SERVER_FRAMES)
                            .map(|name| (place, name))
                    });
                }
                _ => {}
            }
        }
        if update.is_some() {
            changes.extend(client_data);
            changes.extend(update);
        }
        if has_entities && recorded.back() != Some(&sequence) {
            if recorded.len() == SERVER_FRAMES as usize {
                recorded.pop_front();
            }
            recorded.push_back(sequence);
        }
    }
    changes
}

/// The low byte of the packet a name `back` packets behind `sequence` should
/// give, or `None` to leave it: it is less than `limit` back, or nothing
/// recorded is. The packet is the newest one of `recorded` in the name's slot
/// of the server's ring or before it, or, when that is `limit` or more back,
/// the oldest one that isn't.
fn nearest_name(recorded: &VecDeque<u32>, sequence: u32, back: u32, limit: u32) -> Option<u8> {
    if back < limit {
        return None;
    }
    let behind = |packet: &u32| sequence.wrapping_sub(*packet);
    let usable = || recorded.iter().filter(|p| (1..limit).contains(&behind(p)));
    let nearest = usable()
        .rev()
        .find(|p| behind(p) >= slot_packets_back(back))
        .or_else(|| usable().next())?;
    Some((nearest & 0xff) as u8)
}

/// Sets the declared count of every update from `first` on to what it holds.
/// Not only of the renamed ones: a stall of 256 packets or more wraps the
/// one-byte names, and an update in it can look recent and still come up short.
fn restate_counts(demo: &mut Demo, first: Place) {
    let mut world = ViewdemoWorld::stock();
    let mut wrong = Vec::new();
    for (entry, frame, sequence, messages) in packets(demo) {
        for (message, m) in messages.iter().enumerate() {
            let NetMessage::EngineMessage(m) = m else {
                continue;
            };
            let built = world.build(sequence, m);
            let place = (entry, frame, message);
            if let Some(built) = built
                && place >= first
                && matches!(**m, EngineMessage::SvcDeltaPacketEntities(_))
                && built.held != built.declared
            {
                wrong.push((place, built.held));
            }
        }
    }
    for (place, held) in wrong {
        edit_message(demo, place, |message| {
            if let EngineMessage::SvcDeltaPacketEntities(update) = message {
                update.entity_count = nbit_num!(held, 16);
            }
        });
    }
}

/// Edits the engine message at `place`.
fn edit_message(
    demo: &mut Demo,
    (entry, frame, message): Place,
    edit: impl FnOnce(&mut EngineMessage),
) {
    let frame = &mut demo.directory.entries[entry].frames[frame];
    if let FrameData::NetworkMessage(packet) = &mut frame.frame_data
        && let MessageData::Parsed(messages) = packet.1.messages_mut()
        && let NetMessage::EngineMessage(message) = &mut messages[message]
    {
        edit(message);
    }
}
