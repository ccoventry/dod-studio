//! Repairing updates that name a packet the server no longer had (#2297), so
//! `viewdemo` plays on past a recorder's connection stall without DoD
//! Studio too.
//!
//! The server built each such update on the newer packet in the same slot of
//! its ring (`server_frames` has the whole story). The repair names that
//! packet, or the newest recorded one before it when it was lost, and
//! restates the declared entity count where an entity that entered in the
//! lost packet is missing. It is what `goldsrc-hooks`' `demo_old_updates` does
//! while such a demo plays, written into a copy.

use std::collections::VecDeque;

use dem::bit::BitSliceCast;
use dem::nbit_num;
use dem::types::{Demo, EngineMessage, FrameData, MessageData, NetMessage};

use crate::server_frames::{SERVER_FRAMES, ViewdemoWorld, packets_back, slot_packets_back};

/// One message to change.
struct Change {
    entry: usize,
    frame: usize,
    message: usize,
    /// The low byte of the packet to name instead.
    name: u8,
}

/// Names the packet the server really used in every update of `demo` that
/// names an older one, and restates the counts that then still come up short.
/// Returns how many messages it changed.
pub(crate) fn restate_old_names(demo: &mut Demo) -> usize {
    let changes = find_old_names(demo);
    for change in &changes {
        with_message(demo, change, |message| match message {
            EngineMessage::SvcDeltaPacketEntities(update) => {
                update.delta_sequence = nbit_num!(change.name, 8);
            }
            EngineMessage::SvcClientData(data) => {
                data.delta_update_mask = Some(nbit_num!(change.name, 8));
            }
            _ => {}
        });
    }
    restate_short_counts(demo, &changes);
    changes.len()
}

/// Every update and client data of `demo` that names a packet the server no
/// longer had, with the recorded packet nearest to the one it used. One with
/// no such packet recorded is left as it is.
fn find_old_names(demo: &Demo) -> Vec<Change> {
    let mut changes = Vec::new();
    // The packets a name can lead to, newest last: `viewdemo` stores only
    // those with an entity update.
    let mut recorded: VecDeque<u32> = VecDeque::new();
    for (entry, e) in demo.directory.entries.iter().enumerate() {
        for (frame, f) in e.frames.iter().enumerate() {
            let FrameData::NetworkMessage(packet) = &f.frame_data else {
                continue;
            };
            let sequence = packet.1.sequence_info.incoming_sequence as u32;
            let MessageData::Parsed(messages) = &packet.1.messages else {
                continue;
            };
            // Numbers that start over (a new map): nothing before counts.
            if recorded.back().is_some_and(|last| sequence <= *last) {
                recorded.clear();
            }
            let mut has_entities = false;
            for (message, m) in messages.iter().enumerate() {
                let NetMessage::EngineMessage(m) = m else {
                    continue;
                };
                let name = match &**m {
                    EngineMessage::SvcPacketEntities(_) => {
                        has_entities = true;
                        None
                    }
                    EngineMessage::SvcDeltaPacketEntities(update) => {
                        has_entities = true;
                        Some(update.delta_sequence.to_u8())
                    }
                    EngineMessage::SvcClientData(data) => {
                        data.delta_update_mask.as_ref().map(|name| name.to_u8())
                    }
                    _ => None,
                };
                let Some(back) = name.map(|name| packets_back(sequence, name)) else {
                    continue;
                };
                if back < SERVER_FRAMES {
                    continue;
                }
                let at_least = slot_packets_back(back);
                let nearest = recorded
                    .iter()
                    .rev()
                    .find(|recorded| sequence - **recorded >= at_least)
                    .filter(|recorded| sequence - **recorded <= 0xff);
                if let Some(nearest) = nearest {
                    changes.push(Change {
                        entry,
                        frame,
                        message,
                        name: (*nearest & 0xff) as u8,
                    });
                }
            }
            if has_entities {
                if recorded.len() > SERVER_FRAMES as usize {
                    recorded.pop_front();
                }
                recorded.push_back(sequence);
            }
        }
    }
    changes
}

/// Lowers the declared count of each changed update that still holds fewer
/// entities than it declares.
fn restate_short_counts(demo: &mut Demo, changes: &[Change]) {
    let mut world = ViewdemoWorld::stock();
    let mut changes = changes.iter().peekable();
    let mut short = Vec::new();
    for (entry, e) in demo.directory.entries.iter().enumerate() {
        for (frame, f) in e.frames.iter().enumerate() {
            let FrameData::NetworkMessage(packet) = &f.frame_data else {
                continue;
            };
            let sequence = packet.1.sequence_info.incoming_sequence as u32;
            let MessageData::Parsed(messages) = &packet.1.messages else {
                continue;
            };
            for (message, m) in messages.iter().enumerate() {
                let NetMessage::EngineMessage(m) = m else {
                    continue;
                };
                let built = world.build(sequence, m);
                let is_here =
                    |c: &&Change| (c.entry, c.frame, c.message) == (entry, frame, message);
                if let Some(change) = changes.next_if(is_here)
                    && let Some(built) = built
                    && built.held < built.declared
                {
                    short.push((change, built.held));
                }
            }
        }
    }
    for (change, held) in short {
        with_message(demo, change, |message| {
            if let EngineMessage::SvcDeltaPacketEntities(update) = message {
                update.entity_count = nbit_num!(held, 16);
            }
        });
    }
}

/// Edits the message `change` is about.
fn with_message(demo: &mut Demo, change: &Change, edit: impl FnOnce(&mut EngineMessage)) {
    let frame = &mut demo.directory.entries[change.entry].frames[change.frame];
    if let FrameData::NetworkMessage(packet) = &mut frame.frame_data
        && let MessageData::Parsed(messages) = packet.1.messages_mut()
        && let NetMessage::EngineMessage(message) = &mut messages[change.message]
    {
        edit(message);
    }
}
