//! R&D for #1021: rename one player in a COPY of a demo, to a name of any
//! length, by rewriting the messages that carry the name rather than
//! hex-editing bytes in place.
//!
//!     cargo run --release -p analysis --example rename_player_probe -- dump <in.dem>
//!     cargo run --release -p analysis --example rename_player_probe -- rename <in.dem> <out.dem> <who> <new name>
//!
//! `who` is a 1-based slot, a SteamID64, `STEAM_0:Y:Z`, or `self` (the
//! recording player of a POV demo: `svc_serverinfo`'s player index, which the
//! engine keeps as `cl.playernum`).
//!
//! What it rewrites:
//! - the `name` value in every `svc_updateuserinfo` for that player (the
//!   engine copies it into `cl.players[i].name[32]`, so it keeps 31 bytes);
//! - `SayText` from that player: the server baked the sender's name into the
//!   text;
//! - `TextMsg` arguments that are exactly the old name (join/team lines).
//!
//! The writer recomputes every length a hex edit leaves stale: each user
//! message's size byte, each frame's message length, each directory entry's
//! offset and length, and the header's directory offset. Frames it didn't
//! touch are copied verbatim from the input. Then the copy is parsed again
//! and checked against the original frame by frame. Nothing here says the
//! copy plays in the game: that needs an in-game test.

use dem::open_demo_from_bytes;
use dem::types::{Demo, EngineMessage, FrameData, MessageData, NetMessage, UserMessage};

const SAYTEXT: &[u8] = b"SayText";
const TEXTMSG: &[u8] = b"TextMsg";
/// The engine reads a variable user message's size as one byte.
const USER_MSG_MAX: usize = 255;
/// `cl.players[i].name` is `char[32]`; `CL_UpdateUserinfo` copies 31 bytes
/// (PRE `hw.dll+0x1ab0b`, Anniversary `+0x1a9022`: `push 0x1f`).
const ENGINE_NAME_MAX: usize = 31;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("dump") if args.len() == 2 => dump(&args[1]),
        Some("rename") if args.len() == 5 => rename(&args[1], &args[2], &args[3], &args[4]),
        _ => {
            eprintln!(
                "usage: rename_player_probe dump <in.dem>\n       rename_player_probe rename <in.dem> <out.dem> <slot|steamid|self> <new name>"
            );
            std::process::exit(2);
        }
    }
}

fn user_msg_name(m: &UserMessage) -> &[u8] {
    let end = m.name.iter().position(|&b| b == 0).unwrap_or(m.name.len());
    &m.name[..end]
}

/// `(key, value)` pairs of a `\k\v\k\v` info string, NUL and all stripped.
fn info_pairs(info: &[u8]) -> Vec<(Vec<u8>, Vec<u8>)> {
    let end = info.iter().position(|&b| b == 0).unwrap_or(info.len());
    let text = info[..end].strip_prefix(b"\\").unwrap_or(&info[..end]);
    let parts: Vec<&[u8]> = text.split(|&b| b == b'\\').collect();
    parts
        .chunks(2)
        .filter(|c| c.len() == 2)
        .map(|c| (c[0].to_vec(), c[1].to_vec()))
        .collect()
}

fn info_get(info: &[u8], key: &[u8]) -> Option<Vec<u8>> {
    info_pairs(info)
        .into_iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v)
}

/// The info string with `key`'s value replaced, NUL-terminated as the parser
/// keeps it.
fn info_set(info: &[u8], key: &[u8], value: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for (k, v) in info_pairs(info) {
        out.push(b'\\');
        out.extend_from_slice(&k);
        out.push(b'\\');
        out.extend_from_slice(if k == key { value } else { &v });
    }
    out.push(0);
    out
}

fn steam64_from_classic(text: &str) -> Option<u64> {
    let rest = text.strip_prefix("STEAM_")?;
    let mut it = rest.split(':');
    let _universe: u64 = it.next()?.parse().ok()?;
    let y: u64 = it.next()?.parse().ok()?;
    let z: u64 = it.next()?.parse().ok()?;
    Some(76_561_197_960_265_728 + z * 2 + y)
}

#[derive(Clone, Copy, Debug)]
enum Who {
    Slot(u8),
    Steam(u64),
    SelfPov,
}

fn parse_who(text: &str) -> Who {
    if text.eq_ignore_ascii_case("self") {
        return Who::SelfPov;
    }
    if let Some(id) = steam64_from_classic(text) {
        return Who::Steam(id);
    }
    match text.parse::<u64>() {
        Ok(n @ 1..=32) => Who::Slot(n as u8),
        Ok(n) if n > 76_561_197_960_265_728 => Who::Steam(n),
        _ => panic!("{text:?} is not a slot 1-32, a SteamID or self"),
    }
}

fn recorder_index(demo: &Demo) -> Option<u8> {
    for_each_message(demo, |_, m| match m {
        NetMessage::EngineMessage(em) => match &**em {
            EngineMessage::SvcServerInfo(si) => Some(si.player_index),
            _ => None,
        },
        _ => None,
    })
}

/// Calls `f` on every parsed message until it returns `Some`.
fn for_each_message<T>(demo: &Demo, mut f: impl FnMut(f32, &NetMessage) -> Option<T>) -> Option<T> {
    for entry in &demo.directory.entries {
        for frame in &entry.frames {
            let FrameData::NetworkMessage(bt) = &frame.frame_data else {
                continue;
            };
            let MessageData::Parsed(msgs) = &bt.1.messages else {
                continue;
            };
            for m in msgs {
                if let Some(t) = f(frame.time, m) {
                    return Some(t);
                }
            }
        }
    }
    None
}

fn lossy(b: &[u8]) -> String {
    String::from_utf8_lossy(b).replace('\0', "")
}

fn dump(input: &str) {
    let bytes = std::fs::read(input).expect("read");
    let demo = open_demo_from_bytes(&bytes).expect("parse");
    println!(
        "recorder index (svc_serverinfo): {:?}",
        recorder_index(&demo)
    );
    let mut names: Vec<Vec<u8>> = Vec::new();
    for_each_message(&demo, |t, m| {
        match m {
            NetMessage::EngineMessage(em) => {
                if let EngineMessage::SvcUpdateUserInfo(ui) = &**em {
                    let info = ui.user_info.as_slice();
                    let name = info_get(info, b"name").unwrap_or_default();
                    let sid = info_get(info, b"*sid").unwrap_or_default();
                    println!(
                        "t={t:8.2} userinfo slot {:>2} id {:>5} len {:>3} name {:?} *sid {} hash {:02x?}",
                        ui.index as u32 + 1,
                        ui.id,
                        info.len(),
                        lossy(&name),
                        lossy(&sid),
                        &ui.cd_key_hash.as_slice()[..4.min(ui.cd_key_hash.as_slice().len())]
                    );
                    if name.len() >= 3 && !names.contains(&name) {
                        names.push(name);
                    }
                }
            }
            NetMessage::UserMessage(um) => {
                let n = user_msg_name(um);
                if n == SAYTEXT || n == TEXTMSG || n == b"CapMsg" || n == b"DeathMsg" {
                    let hit = names.iter().any(|nm| contains(&um.data, nm));
                    if n != b"DeathMsg" && (hit || n == b"CapMsg") {
                        println!(
                            "t={t:8.2} {} {:02x?} {:?}",
                            lossy(n),
                            &um.data[..1.min(um.data.len())],
                            lossy(&um.data)
                        );
                    }
                }
            }
        }
        None::<()>
    });
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && hay.windows(needle.len()).any(|w| w == needle)
}

fn replace_all(hay: &[u8], old: &[u8], new: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(hay.len());
    let mut i = 0;
    while i < hay.len() {
        if hay[i..].starts_with(old) {
            out.extend_from_slice(new);
            i += old.len();
        } else {
            out.push(hay[i]);
            i += 1;
        }
    }
    out
}

/// `TextMsg`: a destination byte, then NUL-terminated strings. Arguments
/// that are exactly an old name become the new one.
fn rewrite_textmsg(data: &[u8], olds: &[Vec<u8>], new: &[u8]) -> Option<Vec<u8>> {
    let (&dest, rest) = data.split_first()?;
    let mut out = vec![dest];
    let mut changed = false;
    let mut parts: Vec<&[u8]> = rest.split(|&b| b == 0).collect();
    // `split` yields a trailing empty piece after the last NUL.
    let trailing = parts.last().is_some_and(|p| p.is_empty());
    if trailing {
        parts.pop();
    }
    for (i, p) in parts.iter().enumerate() {
        if i > 0 && olds.iter().any(|o| o.as_slice() == *p) {
            out.extend_from_slice(new);
            changed = true;
        } else {
            out.extend_from_slice(p);
        }
        out.push(0);
    }
    if !trailing {
        out.pop();
    }
    changed.then_some(out)
}

struct Edits {
    userinfo: usize,
    saytext: usize,
    textmsg: usize,
    skipped_too_long: usize,
    delta: i64,
}

fn rename(input: &str, output: &str, who: &str, new_name: &str) {
    let who = parse_who(who);
    let new = new_name.as_bytes().to_vec();
    assert!(
        !new.contains(&b'\\') && !new.contains(&0),
        "a name can't hold a backslash or NUL: the userinfo is \\key\\value"
    );
    if new.len() > ENGINE_NAME_MAX {
        println!(
            "note: {} bytes; the engine keeps the first {ENGINE_NAME_MAX} in cl.players[].name",
            new.len()
        );
    }

    let bytes = std::fs::read(input).expect("read");
    let mut demo = open_demo_from_bytes(&bytes).expect("parse");
    let recorder = recorder_index(&demo);
    println!("recorder index (svc_serverinfo): {recorder:?}");

    // Pass 1: which userinfo index is the player, and every name it had.
    let mut index: Option<u8> = match who {
        Who::Slot(s) => Some(s - 1),
        Who::SelfPov => recorder,
        Who::Steam(_) => None,
    };
    let mut olds: Vec<Vec<u8>> = Vec::new();
    for_each_message(&demo, |_, m| {
        if let NetMessage::EngineMessage(em) = m
            && let EngineMessage::SvcUpdateUserInfo(ui) = &**em
        {
            let info = ui.user_info.as_slice();
            let matches = match who {
                Who::Steam(id) => {
                    info_get(info, b"*sid").and_then(|s| lossy(&s).parse::<u64>().ok()) == Some(id)
                }
                _ => Some(ui.index) == index,
            };
            if matches {
                index.get_or_insert(ui.index);
                if let Some(n) = info_get(info, b"name")
                    && !n.is_empty()
                    && !olds.contains(&n)
                {
                    olds.push(n);
                }
            }
        }
        None::<()>
    });
    let Some(index) = index else {
        println!("no such player in this demo");
        std::process::exit(1);
    };
    println!(
        "player: userinfo index {index} (slot {}), names seen {:?}",
        index as u32 + 1,
        olds.iter().map(|n| lossy(n)).collect::<Vec<_>>()
    );

    // Pass 2: rewrite.
    let mut e = Edits {
        userinfo: 0,
        saytext: 0,
        textmsg: 0,
        skipped_too_long: 0,
        delta: 0,
    };
    for entry in demo.directory.entries.iter_mut() {
        for frame in entry.frames.iter_mut() {
            let FrameData::NetworkMessage(bt) = &mut frame.frame_data else {
                continue;
            };
            // Only take the frame's messages mutably (which drops its
            // verbatim copy) when it really holds something to change.
            let wants = match &bt.1.messages {
                MessageData::Parsed(msgs) => msgs.iter().any(|m| touches(m, index, &olds)),
                _ => false,
            };
            if !wants {
                continue;
            }
            let MessageData::Parsed(msgs) = bt.1.messages_mut() else {
                continue;
            };
            for m in msgs.iter_mut() {
                match m {
                    NetMessage::EngineMessage(em) => {
                        if let EngineMessage::SvcUpdateUserInfo(ui) = &mut **em
                            && ui.index == index
                            && info_get(ui.user_info.as_slice(), b"name").is_some()
                        {
                            let before = ui.user_info.as_slice().len();
                            let after = info_set(ui.user_info.as_slice(), b"name", &new);
                            if after.len() > 256 {
                                // CL_UpdateUserinfo copies 255 bytes: the
                                // keys after the name would be cut off.
                                e.skipped_too_long += 1;
                                continue;
                            }
                            e.delta += after.len() as i64 - before as i64;
                            ui.user_info = after.into();
                            e.userinfo += 1;
                        }
                    }
                    NetMessage::UserMessage(um) => {
                        let name = user_msg_name(um).to_vec();
                        let rewritten = if name == SAYTEXT && um.data.first() == Some(&(index + 1))
                        {
                            let mut d = um.data.clone();
                            for o in &olds {
                                d = [&d[..1], &replace_all(&d[1..], o, &new)].concat();
                            }
                            (d != um.data).then_some((d, &mut e.saytext))
                        } else if name == TEXTMSG {
                            rewrite_textmsg(&um.data, &olds, &new).map(|d| (d, &mut e.textmsg))
                        } else {
                            None
                        };
                        if let Some((d, count)) = rewritten {
                            if d.len() > USER_MSG_MAX {
                                e.skipped_too_long += 1;
                                continue;
                            }
                            e.delta += d.len() as i64 - um.data.len() as i64;
                            um.data = d;
                            *count += 1;
                        }
                    }
                }
            }
        }
    }
    println!(
        "rewrote {} userinfo, {} SayText, {} TextMsg ({} skipped as too long); payload bytes {:+}",
        e.userinfo, e.saytext, e.textmsg, e.skipped_too_long, e.delta
    );

    let out = demo
        .write_to_bytes_reusing_source_cancellable(&bytes, &|| false)
        .expect("write");
    std::fs::write(output, &out).expect("write output");
    println!(
        "wrote {output}: {} bytes ({:+} vs the input)",
        out.len(),
        out.len() as i64 - bytes.len() as i64
    );
    assert_eq!(
        out.len() as i64 - bytes.len() as i64,
        e.delta,
        "the file grew by something other than the edits"
    );

    // Control: the same writer with no edits must give back the input.
    let control = open_demo_from_bytes(&bytes).expect("parse");
    let same = control
        .write_to_bytes_reusing_source_cancellable(&bytes, &|| false)
        .expect("write");
    println!(
        "control (no edits) byte-identical to the input: {}",
        same == bytes
    );
    if same != bytes {
        let first = same.iter().zip(&bytes).position(|(x, y)| x != y);
        let differing = same.iter().zip(&bytes).filter(|(x, y)| x != y).count();
        println!(
            "  control {} bytes vs input {}; {differing} bytes differ, the first at {first:?}",
            same.len(),
            bytes.len()
        );
        if let Some(at) = first {
            let lo = at.saturating_sub(8);
            println!("  input   {:02x?}", &bytes[lo..(at + 24).min(bytes.len())]);
            println!("  control {:02x?}", &same[lo..(at + 24).min(same.len())]);
        }
    }
    let reencoded = control.write_to_bytes();
    println!(
        "control fully re-encoded byte-identical to the input: {}",
        reencoded == bytes
    );

    verify(&bytes, &out, index, &new, &olds);
}

fn touches(m: &NetMessage, index: u8, olds: &[Vec<u8>]) -> bool {
    match m {
        NetMessage::EngineMessage(em) => {
            matches!(&**em, EngineMessage::SvcUpdateUserInfo(ui) if ui.index == index)
        }
        NetMessage::UserMessage(um) => {
            let n = user_msg_name(um);
            (n == SAYTEXT || n == TEXTMSG) && olds.iter().any(|o| contains(&um.data, o))
        }
    }
}

/// Re-parses the copy and walks it beside the original: same entries, same
/// frames, same message kinds, every userinfo of the player carrying the new
/// name and every other one unchanged.
fn verify(orig_bytes: &[u8], out_bytes: &[u8], index: u8, new: &[u8], olds: &[Vec<u8>]) {
    let a = open_demo_from_bytes(orig_bytes).expect("parse original");
    let b = match open_demo_from_bytes(out_bytes) {
        Ok(b) => b,
        Err(err) => {
            println!("RE-PARSE FAILED: {err}");
            std::process::exit(1);
        }
    };
    assert_eq!(a.directory.entries.len(), b.directory.entries.len());
    let (mut frames, mut msgs, mut renamed, mut others, mut old_left) = (0, 0, 0, 0, 0);
    for (ea, eb) in a.directory.entries.iter().zip(&b.directory.entries) {
        assert_eq!(ea.frames.len(), eb.frames.len(), "frame count");
        for (fa, fb) in ea.frames.iter().zip(&eb.frames) {
            frames += 1;
            assert_eq!(fa.time.to_bits(), fb.time.to_bits(), "frame time");
            assert_eq!(fa.frame, fb.frame, "frame number");
            let (FrameData::NetworkMessage(na), FrameData::NetworkMessage(nb)) =
                (&fa.frame_data, &fb.frame_data)
            else {
                assert_eq!(
                    std::mem::discriminant(&fa.frame_data),
                    std::mem::discriminant(&fb.frame_data)
                );
                continue;
            };
            let (MessageData::Parsed(ma), MessageData::Parsed(mb)) =
                (&na.1.messages, &nb.1.messages)
            else {
                continue;
            };
            assert_eq!(ma.len(), mb.len(), "message count at t={}", fa.time);
            for (x, y) in ma.iter().zip(mb) {
                msgs += 1;
                match (x, y) {
                    (NetMessage::EngineMessage(ex), NetMessage::EngineMessage(ey)) => {
                        assert_eq!(std::mem::discriminant(&**ex), std::mem::discriminant(&**ey));
                        if let (
                            EngineMessage::SvcUpdateUserInfo(ux),
                            EngineMessage::SvcUpdateUserInfo(uy),
                        ) = (&**ex, &**ey)
                        {
                            assert_eq!(ux.index, uy.index);
                            assert_eq!(ux.id, uy.id);
                            assert_eq!(ux.cd_key_hash.as_slice(), uy.cd_key_hash.as_slice());
                            let nx = info_get(ux.user_info.as_slice(), b"name");
                            let ny = info_get(uy.user_info.as_slice(), b"name");
                            if ux.index == index && nx.is_some() {
                                assert_eq!(ny.as_deref(), Some(new), "renamed userinfo");
                                // Every other key survives, in order.
                                let px = info_pairs(ux.user_info.as_slice());
                                let py = info_pairs(uy.user_info.as_slice());
                                assert_eq!(px.len(), py.len());
                                for ((kx, vx), (ky, vy)) in px.iter().zip(&py) {
                                    assert_eq!(kx, ky);
                                    if kx != b"name" {
                                        assert_eq!(vx, vy);
                                    }
                                }
                                renamed += 1;
                            } else {
                                assert_eq!(ux.user_info.as_slice(), uy.user_info.as_slice());
                                others += 1;
                            }
                        }
                    }
                    (NetMessage::UserMessage(ux), NetMessage::UserMessage(uy)) => {
                        assert_eq!(ux.id, uy.id);
                        if ux.data != uy.data {
                            let n = user_msg_name(ux);
                            assert!(
                                n == SAYTEXT || n == TEXTMSG,
                                "unexpected change in {}",
                                lossy(n)
                            );
                        }
                        let n = user_msg_name(uy);
                        if (n == SAYTEXT && uy.data.first() == Some(&(index + 1)))
                            && olds
                                .iter()
                                .any(|o| !contains(new, o) && contains(&uy.data, o))
                        {
                            old_left += 1;
                        }
                    }
                    _ => panic!("message kind changed"),
                }
            }
        }
    }
    println!(
        "re-parse OK: {frames} frames, {msgs} messages walked; {renamed} userinfo carry the new name, \
         {others} other userinfo unchanged, {old_left} SayText from the player still hold an old name"
    );
}
