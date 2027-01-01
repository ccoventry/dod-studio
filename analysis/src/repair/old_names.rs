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
//!
//! Where nothing recorded is near enough (the connection dropped completely
//! for 62 packets or more), an update keeps its name and only its count is
//! set: `playdemo` throws it away as it did before, and `viewdemo` plays on.
//! Two such cases are refused instead: a demo with holes as well, whose result
//! may hold no update that is thrown away, and packets lost that late in a
//! stall (a drop, or acknowledgements 256 or more packets late) that the name
//! looks recent again, where `playdemo` throws nothing away and holds other
//! entities than `viewdemo` does.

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

/// Puts right every update of `demo` that names a packet the server no longer
/// had, or one `playdemo` throws away: renames them ([`rename_old_updates`])
/// and sets the counts of the updates from there on to what they hold. Returns
/// how many updates the stall left like that, a renamed one or not.
pub(crate) fn restate_old_names(demo: &mut Demo) -> usize {
    let found = find_old_names(demo);
    rename(demo, &found.renames);
    if let Some(first) = found.first {
        restate_counts(demo, first);
    }
    found.old_updates
}

/// Gives every such update that a nearer packet can stand in for, and the
/// client data beside it, that packet's name, and returns how many. An HLTV
/// demo's names are always right.
pub(crate) fn rename_old_updates(demo: &mut Demo) -> usize {
    let renames = find_old_names(demo).renames;
    rename(demo, &renames)
}

/// Writes `renames` into `demo`, and returns how many are of updates.
fn rename(demo: &mut Demo, renames: &[(Place, u8)]) -> usize {
    let mut updates = 0;
    for &(place, name) in renames {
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
    updates
}

/// What [`find_old_names`] found.
#[derive(Default)]
struct OldNames {
    /// The first update with an old name, or after a drop as long as makes one:
    /// the name of the first update after 255 lost packets looks recent.
    first: Option<Place>,
    /// How many updates are like that.
    old_updates: usize,
    /// Every message to rename, with the low byte of the packet to name
    /// instead, in the demo's order.
    renames: Vec<(Place, u8)>,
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

/// Finds the old names of `demo` and what to name instead. Client data is
/// renamed only beside an update that is: a repair's own filler frames carry
/// old names in theirs on purpose (`snapshot.rs`).
fn find_old_names(demo: &Demo) -> OldNames {
    let mut found = OldNames::default();
    if crate::is_hltv_demo(demo) {
        return found;
    }
    // The packets a name can lead to, newest last: `viewdemo` stores only
    // those with an entity update, and `playdemo` empties one it throws away.
    let mut recorded: VecDeque<u32> = VecDeque::new();
    // The name of the packet a stall holds, for as long as updates give it.
    let mut held = None;
    for (entry, frame, sequence, messages) in packets(demo) {
        // Numbers that start over (a new map): nothing before counts. The
        // same number twice is one packet in two frames.
        if recorded.back().is_some_and(|last| sequence < *last) {
            recorded.clear();
            held = None;
        }
        let mut is_kept = false;
        let mut client_data = None;
        let mut update = None;
        for (message, m) in messages.iter().enumerate() {
            let NetMessage::EngineMessage(m) = m else {
                continue;
            };
            let place = (entry, frame, message);
            match &**m {
                EngineMessage::SvcPacketEntities(_) => {
                    is_kept = true;
                    held = None;
                }
                EngineMessage::SvcDeltaPacketEntities(u) => {
                    let name = u.delta_sequence.to_u8();
                    let back = packets_back(sequence, name);
                    if back == 0 || back >= THROWN_AWAY_FROM {
                        held = Some(name);
                    } else if held != Some(name) {
                        held = None;
                    }
                    // A hole looks the same, so a drop alone renames nothing.
                    let is_after_a_drop = recorded
                        .back()
                        .is_some_and(|last| sequence - last >= THROWN_AWAY_FROM);
                    if held.is_some() || is_after_a_drop {
                        found.first.get_or_insert(place);
                        found.old_updates += 1;
                    }
                    let is_old = held.is_some() && !leads_to_its_own(&recorded, sequence, back);
                    let nearest = is_old
                        .then(|| nearest_name(&recorded, sequence, back, THROWN_AWAY_FROM))
                        .flatten();
                    is_kept = !is_old || nearest.is_some();
                    update = nearest.map(|name| (place, name));
                }
                EngineMessage::SvcClientData(data) => {
                    client_data = data
                        .delta_update_mask
                        .as_ref()
                        .map(|name| (place, packets_back(sequence, name.to_u8())));
                }
                _ => {}
            }
        }
        if let Some(update) = update {
            // `playdemo` throws no client data away, so it may stay 63 back.
            if let Some((place, back)) = client_data
                && let Some(name) = nearest_name(&recorded, sequence, back, SERVER_FRAMES)
            {
                found.renames.push((place, name));
            }
            found.renames.push(update);
        }
        if is_kept && recorded.back() != Some(&sequence) {
            if recorded.len() == SERVER_FRAMES as usize {
                recorded.pop_front();
            }
            recorded.push_back(sequence);
        }
    }
    found
}

/// Whether the packet `back` packets behind `sequence` is one an update can be
/// built on under that name: recorded, and not too far back for `playdemo`.
fn leads_to_its_own(recorded: &VecDeque<u32>, sequence: u32, back: u32) -> bool {
    (1..THROWN_AWAY_FROM).contains(&back) && recorded.contains(&sequence.wrapping_sub(back))
}

/// The low byte of the packet a name `back` packets behind `sequence` should
/// give, less than `limit` back, or `None` when nothing recorded is: the newest
/// one of `recorded` in the name's slot of the server's ring or before it, or,
/// when that is too far back, the oldest one that isn't.
fn nearest_name(recorded: &VecDeque<u32>, sequence: u32, back: u32, limit: u32) -> Option<u8> {
    let at_least = slot_packets_back(back);
    let behind = |packet: &u32| sequence.wrapping_sub(*packet);
    let usable = || recorded.iter().filter(|p| (1..limit).contains(&behind(p)));
    let nearest = usable()
        .rev()
        .find(|p| behind(p) >= at_least)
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
