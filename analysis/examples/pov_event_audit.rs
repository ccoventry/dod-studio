//! Which of a POV recorder's own actions have no client record in the demo
//! (#1036), using the server-side evidence `ds_spec_match_pov`'s detectors
//! read in HLTV demos.
//!
//! A POV demo plays the recorder's actions from two kinds of record:
//!
//! - the **client's**: a `Dem_Event` frame (a weapon's fire script, the
//!   melee script) and `Dem_WeaponAnim` frames, which the recorder's own
//!   weapon prediction wrote, and `Dem_Sound` frames (footsteps, jumps). The
//!   viewmodel animation carries the sounds the viewmodel's `.mdl` names
//!   (bolt, reload, draw), so a missing animation is a missing sound too. A
//!   shot's and a melee swing's animation is not a `Dem_WeaponAnim`: the
//!   replayed event script plays it (`shot_anim` / `melee_anim` are near 100%
//!   "miss" by construction, and say only whether the server sent one);
//! - the **server's**: `svc_weaponanim` (also played back), `svc_sound`,
//!   `svc_clientdata` (clip, reload flag, active weapon, fov) and the
//!   recorder's own entity in the packet entities (body sequence), which is
//!   what an HLTV demo also has and what the match_pov detectors use.
//!
//! For each server-side sign that the recorder did something, this looks
//! for the client record that plays it inside a window, and prints one
//! `EVID` line per sign (TSV):
//!
//!     EVID demo recorder action weapon t status delay_ms flags
//!
//! `status` is `ok` (the client's record), `ok_server` (only an
//! `svc_weaponanim`), `late` (only inside the wide window) or `miss`. `flags`
//! say whether a second server signal backs the sign (`body`: the body
//! sequence, or the third-person weapon model for a draw), whether the
//! recorder died or spawned within a second (`death`, `spawn`), or the sign
//! is in the first 3 s or last 2 s (`edge`). Everything is on the `svc_time`
//! clock, the demo bar's. Signs are taken only while the recorder is alive
//! and not watching someone in-eye (`iuser1` 0): otherwise the clientdata is
//! the other player's.
//!
//! Actions and their evidence:
//!
//! | action | server sign | client record |
//! | --- | --- | --- |
//! | `shot_event` | active gun's `m_iClip` drops by one | `Dem_Event` weapon fire script |
//! | `shot_anim` | same | a `shoot*` / `launch` / `fire` animation (see above) |
//! | `reload` | `m_fInReload` 0 -> 1 | viewmodel `*reload*` / `insert` animation |
//! | `draw` | `m_iId` changes from one weapon to another | a `*draw*` sequence index of the new weapon's viewmodel |
//! | `melee_event` | body enters `*_stab`, `*_swing`, `*_knife_shoot`, `*_spade_shoot` | any `Dem_Event` weapon script (a rifle's stab plays its own fire script) |
//! | `melee_anim` | same | `stab*` / `smash*` / `slash*` (see above) |
//! | `nade_pinpull` | body enters a grenade attack (82-96) | viewmodel `*pinpull` in the 6 s before |
//! | `nade_throw` | same | viewmodel `*throw` (a hand grenade has none: it goes to `draw`) |
//! | `nade_follow` | same | any viewmodel animation 0.25-0.85 s after (the throw lands at +0.5 s) |
//! | `bipod_down` / `bipod_up` | body prefix stand/crouch/prone <-> bipod/sandbag on a bipod weapon | `uptodown` / `downtoup` |
//! | `rocket_up` / `rocket_down` | body enters / leaves `*_zoom` on a rocket | `down_to_up` / `up_to_down` |
//! | `zoom` | `svc_clientdata` fov changes | the client's own recorded fov (`ClientData` frame) changes |
//! | `empty_sound` / `empty_event` | attack pressed with the server's clip at 0, no reload | a `Dem_Sound` (not a footstep) / any weapon `Dem_Event` |
//! | `other_shot` | another player's body restarts a bullet `*_shoot` sequence (`missing_shots`' signal) | an `svc_event` fire script for that entity within 0.2 s |
//! | `other_kill` | a gun kill by another player (`in_packet`: the killer is in the recorder's entity list) | an `svc_event` fire script of the killer's in the 0.4 s before |
//!
//! An `svc_event` names its entity by `entindex` or by its place in the
//! packet's entity list (`packet_index`), resolved against the list as it
//! stands after that packet.
//!
//! `--dump <from> <to>` prints every record and sign in that stretch of the
//! first demo instead.
//!
//!     cargo run --release -p analysis --example pov_event_audit -- --models <dod/models dir> <demo>...

use dem::bit::BitSliceCast;
use dem::open_demo_from_bytes;
use dem::types::{Delta, EngineMessage, FrameData, MessageData, NetMessage};
use std::collections::HashMap;

fn clean(s: &str) -> String {
    s.trim_matches(|c: char| c == '\0' || c.is_whitespace())
        .to_string()
}

fn field_i32(delta: &Delta, name: &str) -> Option<i32> {
    delta
        .iter()
        .find(|(k, _)| clean(k) == name)
        .map(|(_, v)| match v.len() {
            4 => i32::from_le_bytes([v[0], v[1], v[2], v[3]]),
            2 => i16::from_le_bytes([v[0], v[1]]) as i32,
            1 => v[0] as i8 as i32,
            _ => 0,
        })
}

fn field_f32(delta: &Delta, name: &str) -> Option<f32> {
    delta
        .iter()
        .find(|(k, _)| clean(k) == name)
        .filter(|(_, v)| v.len() == 4)
        .map(|(_, v)| f32::from_le_bytes([v[0], v[1], v[2], v[3]]))
}

/// Sequence labels of a GoldSrc `.mdl` (studiohdr_t numseq at 164, seqindex
/// at 168; mstudioseqdesc_t is 176 bytes with the label first).
fn mdl_labels(bytes: &[u8]) -> Option<Vec<String>> {
    if bytes.get(..4)? != b"IDST" {
        return None;
    }
    let rd = |o: usize| -> Option<usize> {
        Some(i32::from_le_bytes(bytes.get(o..o + 4)?.try_into().ok()?) as usize)
    };
    let (num, index) = (rd(164)?, rd(168)?);
    (0..num)
        .map(|i| {
            let o = index + i * 176;
            let raw = bytes.get(o..o + 32)?;
            let end = raw.iter().position(|&b| b == 0).unwrap_or(32);
            Some(String::from_utf8_lossy(&raw[..end]).to_ascii_lowercase())
        })
        .collect()
}

fn weapon_name(id: i32) -> &'static str {
    match id {
        1 => "amerknife",
        2 => "gerknife",
        3 => "colt",
        4 => "luger",
        5 => "garand",
        6 => "scopedkar",
        7 => "thompson",
        8 => "mp44",
        9 => "spring",
        10 => "kar",
        11 => "bar",
        12 => "mp40",
        13 => "handgrenade",
        14 => "stickgrenade",
        15 => "primed15",
        16 => "primed16",
        17 => "mg42",
        18 => "30cal",
        19 => "spade",
        20 => "m1carbine",
        21 => "mg34",
        22 => "greasegun",
        23 => "fg42",
        24 => "k43",
        25 => "enfield",
        26 => "sten",
        27 => "bren",
        28 => "webley",
        29 => "bazooka",
        30 => "pschreck",
        31 => "piat",
        32 => "mortar",
        35 => "scopedfg42",
        36 => "m1a1carbine",
        37 => "k98bayonet",
        38 => "scopedenfield",
        39 => "mills",
        40 => "britknife",
        42 => "buttstock",
        43 => "enfieldbayonet",
        _ => "other",
    }
}

fn is_bipod_weapon(id: i32) -> bool {
    matches!(id, 11 | 17 | 18 | 21 | 23 | 27)
}

/// Guns and rockets: not the grenades (whose "clip" drops at a throw or a
/// switch) and not the knives, spade and melee-only ids.
fn fires_rounds(id: i32) -> bool {
    matches!(id, 3..=12 | 17 | 18 | 20..=31 | 35 | 36 | 38)
}

fn is_rocket(id: i32) -> bool {
    matches!(id, 29..=31)
}

/// Fire scripts of guns and rockets: everything under `events/weapons/` but
/// melee and knife.
fn is_fire_script(name: &str) -> bool {
    name.strip_prefix("events/weapons/")
        .and_then(|s| s.strip_suffix(".sc"))
        .is_some_and(|stem| !matches!(stem, "knife" | "melee"))
}

/// Any weapon script: a rifle's bayonet stab or butt strike plays the
/// rifle's own fire script (`kar.sc` beside a `*_bolt_stab` body, with no
/// round fired), the knife and spade `melee.sc`.
fn is_weapon_script(name: &str) -> bool {
    name.starts_with("events/weapons/")
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Carrier {
    Client,
    Server,
}

struct Anim {
    seq: i32,
    t: f32,
    label: String,
    carrier: Carrier,
}

/// One server-side sign of an action.
struct Sign {
    t: f32,
    action: &'static str,
    weapon: i32,
    flags: Vec<&'static str>,
}

fn body_label(labels: &[String], seq: i32) -> &str {
    usize::try_from(seq)
        .ok()
        .and_then(|i| labels.get(i))
        .map_or("", String::as_str)
}

fn stance_of(label: &str) -> Option<&str> {
    label.split('_').next()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let models_at = args
        .iter()
        .position(|a| a == "--models")
        .expect("--models <dod/models dir>");
    let models_dir = std::path::PathBuf::from(&args[models_at + 1]);
    let dump_from = args.iter().position(|a| a == "--dump").map(|i| {
        (
            args[i + 1].parse::<f32>().unwrap(),
            args[i + 2].parse::<f32>().unwrap(),
        )
    });
    let demos: Vec<&String> = args
        .iter()
        .enumerate()
        .filter(|(i, a)| *i != models_at && *i != models_at + 1 && a.ends_with(".dem"))
        .map(|(_, a)| a)
        .collect();

    let mut mdl_cache: HashMap<String, Vec<String>> = HashMap::new();
    let player_labels = std::fs::read(models_dir.join("player/us-inf/us-inf.mdl"))
        .ok()
        .and_then(|b| mdl_labels(&b))
        .expect("us-inf.mdl");
    let mut labels_of = |model: &str| -> Vec<String> {
        mdl_cache
            .entry(model.to_string())
            .or_insert_with(|| {
                let file = model.strip_prefix("models/").unwrap_or(model);
                std::fs::read(models_dir.join(file))
                    .ok()
                    .and_then(|b| mdl_labels(&b))
                    .unwrap_or_default()
            })
            .clone()
    };

    for path in demos {
        let Ok(bytes) = std::fs::read(path) else {
            eprintln!("{path}: can't read");
            continue;
        };
        let Ok(demo) = open_demo_from_bytes(&bytes) else {
            eprintln!("{path}: can't parse");
            continue;
        };
        let short = path.rsplit(['/', '\\']).next().unwrap_or(path).to_string();

        let mut models: HashMap<u32, String> = HashMap::new();
        let mut events: HashMap<u32, String> = HashMap::new();
        let mut sounds: HashMap<u32, String> = HashMap::new();
        let mut names: HashMap<u8, String> = HashMap::new();
        let mut recorder: i32 = -1;
        let mut hltv = false;

        // Client records.
        let mut anims: Vec<Anim> = Vec::new();
        let mut client_events: Vec<(f32, String)> = Vec::new();
        let mut client_fov: Vec<(f32, f32)> = Vec::new();
        // Server state.
        let mut viewmodel = String::new();
        let mut cur_id = 0i32;
        let mut health = 100f32;
        let mut deadflag = 0i32;
        let mut iuser1 = 0i32;
        let mut alive = true;
        let mut clip: HashMap<u32, i32> = HashMap::new();
        let mut in_reload: HashMap<u32, bool> = HashMap::new();
        let mut server_fov = 0f32;
        let mut body_seq: i32 = -1;
        let mut body_updates = 0usize;
        let mut signs: Vec<Sign> = Vec::new();
        // Second server signals, for backing a sign: body shoot / reload
        // sequence entries and restarts, weaponmodel changes.
        let mut body_shoot: Vec<f32> = Vec::new();
        let mut body_reload: Vec<f32> = Vec::new();
        let mut held_changes: Vec<f32> = Vec::new();
        let mut grenthrow: Vec<f32> = Vec::new();
        let mut deaths: Vec<f32> = Vec::new();
        let mut spawns: Vec<f32> = Vec::new();
        let mut last_frame_val: i32 = -1;
        let mut held_model: i32 = -1;
        let mut first_t: Option<f32> = None;
        let mut last_t = 0f32;
        let mut dump: Vec<(f32, String)> = Vec::new();
        // The viewmodel the client drew on the last network frame
        // (`DemoInfo.viewmodel`, a model index): what a `Dem_WeaponAnim`
        // indexes into. The server's `clientdata.viewmodel` lags a predicted
        // switch.
        let mut client_vm = String::new();
        let mut pending: Vec<(usize, i32)> = Vec::new();
        let mut vm_of_id: HashMap<i32, String> = HashMap::new();
        let mut client_sounds: Vec<(f32, String)> = Vec::new();
        // Other players' fire events from the server (time, entindex), and
        // their body-sequence rounds: missing_shots' own signal.
        let mut server_fire: Vec<(f32, i32)> = Vec::new();
        let mut other_rounds: Vec<(f32, i32)> = Vec::new();
        let mut other_body: HashMap<i32, (i32, i32)> = HashMap::new();
        let mut pending_fire: Vec<(f32, Option<i32>, Option<usize>)> = Vec::new();
        // Every kill: (time, killer entity, DeathMsg weapon byte).
        let mut kills: Vec<(f32, i32, u8, bool)> = Vec::new();
        let mut ent_set: std::collections::BTreeSet<u16> = std::collections::BTreeSet::new();
        let mut attack_held = false;
        let mut id_since = 0f32;
        let mut svc_time = 0f32;

        for entry in &demo.directory.entries {
            for frame in &entry.frames {
                // Everything on the server's clock (`svc_time`, what the
                // demo bar shows): a network frame takes the time its own
                // packet carries, a client frame the last one received.
                if let FrameData::NetworkMessage(bt) = &frame.frame_data
                    && let MessageData::Parsed(msgs) = &bt.1.messages
                {
                    for m in msgs {
                        if let NetMessage::EngineMessage(em) = m
                            && let EngineMessage::SvcTime(st) = &**em
                        {
                            svc_time = st.time;
                        }
                    }
                }
                let t = svc_time;
                match &frame.frame_data {
                    FrameData::Event(ev) => {
                        if let Some(name) = events.get(&(ev.index as u32)) {
                            client_events.push((t, name.clone()));
                            if dump_from.is_some() {
                                dump.push((
                                    t,
                                    format!("Dem_Event {name} ent {}", ev.args.entity_index),
                                ));
                            }
                        }
                    }
                    FrameData::WeaponAnimation(wa) => {
                        // Labelled on the next network frame, whose
                        // `DemoInfo.viewmodel` already holds a predicted switch.
                        pending.push((anims.len(), wa.anim));
                        anims.push(Anim {
                            t,
                            seq: wa.anim,
                            label: String::new(),
                            carrier: Carrier::Client,
                        });
                    }
                    FrameData::ClientData(cd) => {
                        if client_fov.last().is_none_or(|(_, f)| *f != cd.fov) {
                            client_fov.push((t, cd.fov));
                        }
                    }
                    FrameData::Sound(snd) => {
                        let name = clean(&String::from_utf8_lossy(&snd.sample));
                        if dump_from.is_some() && !name.contains("pl_") {
                            dump.push((t, format!("Dem_Sound {name}")));
                        }
                        client_sounds.push((t, name));
                    }
                    FrameData::NetworkMessage(bt) => {
                        recorder = bt.1.info.refparams.player_num + 1;
                        // An attack press with the server's clip at 0 and
                        // no reload running: live, the client clicks
                        // (`PlayEmptySound`, #1029).
                        let pressed = bt.1.info.usercmd.buttons & 1 != 0;
                        if pressed
                            && !attack_held
                            && alive
                            && fires_rounds(cur_id)
                            && clip.get(&(cur_id as u32)) == Some(&0)
                            && !in_reload.get(&(cur_id as u32)).copied().unwrap_or(false)
                            && t - id_since > 1.0
                        {
                            signs.push(Sign {
                                t,
                                action: "empty",
                                weapon: cur_id,
                                flags: vec![],
                            });
                        }
                        attack_held = pressed;
                        if let Some(name) = models.get(&(bt.1.info.viewmodel as u32)) {
                            client_vm = name.clone();
                        }
                        for (ft, ent, packet_index) in pending_fire.drain(..) {
                            let ent = ent.or_else(|| {
                                packet_index
                                    .and_then(|i| ent_set.iter().nth(i))
                                    .map(|e| i32::from(*e))
                            });
                            server_fire.push((ft, ent.unwrap_or(-1)));
                        }
                        for (i, seq) in pending.drain(..) {
                            let a = &mut anims[i];
                            a.label = labels_of(&client_vm)
                                .get(seq as usize)
                                .cloned()
                                .unwrap_or_else(|| format!("#{seq}"));
                            if dump_from.is_some() {
                                let kind = if a.carrier == Carrier::Client {
                                    "Dem_WeaponAnim"
                                } else {
                                    "svc_weaponanim"
                                };
                                dump.push((a.t, format!("{kind} {client_vm} {}", a.label)));
                            }
                        }
                        if first_t.is_none() && t > 0.0 {
                            first_t = Some(t);
                        }
                        last_t = last_t.max(t);
                        let MessageData::Parsed(msgs) = &bt.1.messages else {
                            continue;
                        };
                        for m in msgs {
                            if let NetMessage::UserMessage(um) = m {
                                let name = clean(&String::from_utf8_lossy(&um.name));
                                if name == "DeathMsg"
                                    && let [killer, victim, weapon, ..] = um.data[..]
                                {
                                    if i32::from(victim) == recorder {
                                        deaths.push(t);
                                    }
                                    if killer != victim && killer != 0 {
                                        kills.push((
                                            t,
                                            i32::from(killer),
                                            weapon,
                                            ent_set.contains(&u16::from(killer)),
                                        ));
                                    }
                                }
                                continue;
                            }
                            let NetMessage::EngineMessage(em) = m else {
                                continue;
                            };
                            match &**em {
                                EngineMessage::SvcResourceList(rl) => {
                                    for r in &rl.resources {
                                        let n = clean(&r.name.get_string());
                                        match r.type_.to_u8() {
                                            2 => {
                                                models.insert(r.index.to_u32(), n);
                                            }
                                            5 => {
                                                events.insert(r.index.to_u32(), n);
                                            }
                                            0 => {
                                                sounds.insert(r.index.to_u32(), n);
                                            }
                                            _ => {}
                                        }
                                    }
                                }
                                EngineMessage::SvcDirector(_) => hltv = true,
                                EngineMessage::SvcUpdateUserInfo(u) => {
                                    let info = String::from_utf8_lossy(&u.user_info.0).to_string();
                                    let mut it = info.split('\\').skip(1);
                                    while let (Some(k), Some(v)) = (it.next(), it.next()) {
                                        if k == "name" {
                                            names.insert(u.index, clean(v));
                                        }
                                    }
                                }
                                EngineMessage::SvcWeaponAnim(wa) => {
                                    pending.push((anims.len(), i32::from(wa.sequence_number)));
                                    anims.push(Anim {
                                        t,
                                        seq: i32::from(wa.sequence_number),
                                        label: String::new(),
                                        carrier: Carrier::Server,
                                    });
                                }
                                EngineMessage::SvcEvent(e) => {
                                    for ev in &e.events {
                                        let i = ev.event_index.to_u32();
                                        let Some(n) = events.get(&i) else { continue };
                                        let ent = ev
                                            .delta
                                            .as_ref()
                                            .and_then(|d| field_i32(d, "entindex"));
                                        if dump_from.is_some() {
                                            let keys: Vec<String> = ev
                                                .delta
                                                .iter()
                                                .flat_map(|d| d.keys().map(|k| clean(k)))
                                                .collect();
                                            dump.push((
                                                t,
                                                format!(
                                                    "svc_event {n} ent {ent:?} [{}]",
                                                    keys.join(" ")
                                                ),
                                            ));
                                        }
                                        if is_fire_script(n) {
                                            // No `entindex`: the event names its
                                            // entity by place in this packet's
                                            // entity list, resolved on the next
                                            // network frame.
                                            let packet_index = ev
                                                .packet_index
                                                .as_ref()
                                                .map(|b| b.to_u32() as usize);
                                            pending_fire.push((
                                                t,
                                                ent.filter(|e| *e > 0),
                                                packet_index,
                                            ));
                                        }
                                    }
                                }
                                EngineMessage::SvcSound(s) => {
                                    if s.entity_index.to_u32() as i32 == recorder {
                                        let index = s
                                            .sound_index_long
                                            .as_ref()
                                            .map(|b| b.to_u32())
                                            .or_else(|| {
                                                s.sound_index_short.as_ref().map(|b| b.to_u32())
                                            });
                                        if index
                                            .and_then(|i| sounds.get(&i))
                                            .is_some_and(|n| n.contains("grenthrow"))
                                        {
                                            grenthrow.push(t);
                                            dump.push((t, "svc_sound grenthrow.wav".to_string()));
                                        }
                                    }
                                }
                                EngineMessage::SvcClientData(cd) => {
                                    if dump_from.is_some() {
                                        let fields: Vec<String> = cd
                                            .client_data
                                            .keys()
                                            .map(|k| clean(k))
                                            .filter(|k| {
                                                !k.starts_with("origin")
                                                    && !k.starts_with("velocity")
                                                    && !k.starts_with("punch")
                                            })
                                            .map(|k| {
                                                format!(
                                                    "{k}={}",
                                                    field_i32(&cd.client_data, &k).unwrap_or(0)
                                                )
                                            })
                                            .collect();
                                        if !fields.is_empty() {
                                            dump.push((
                                                t,
                                                format!("clientdata {}", fields.join(" ")),
                                            ));
                                        }
                                    }
                                    if let Some(i) = field_i32(&cd.client_data, "viewmodel")
                                        && let Some(name) = models.get(&(i as u32))
                                    {
                                        viewmodel = name.clone();
                                    }
                                    // Alive and playing: dead, or watching
                                    // someone in-eye (`iuser1`), the
                                    // clientdata is not the recorder's own.
                                    if let Some(h) = field_f32(&cd.client_data, "health") {
                                        health = h;
                                    }
                                    if let Some(v) = field_i32(&cd.client_data, "deadflag") {
                                        deadflag = v;
                                    }
                                    if let Some(v) = field_i32(&cd.client_data, "iuser1") {
                                        iuser1 = v;
                                    }
                                    let now_alive = health > 0.0 && deadflag == 0 && iuser1 == 0;
                                    if now_alive && !alive {
                                        spawns.push(t);
                                    }
                                    let was_alive = alive;
                                    alive = now_alive;
                                    if let Some(f) = field_f32(&cd.client_data, "fov")
                                        && f != server_fov
                                    {
                                        if server_fov != 0.0 && alive && was_alive {
                                            signs.push(Sign {
                                                t,
                                                action: "zoom",
                                                weapon: cur_id,
                                                flags: vec![if f < server_fov {
                                                    "in"
                                                } else {
                                                    "out"
                                                }],
                                            });
                                            dump.push((
                                                t,
                                                format!("server fov {server_fov} -> {f}"),
                                            ));
                                        }
                                        server_fov = f;
                                    }
                                    if let Some(id) = field_i32(&cd.client_data, "m_iId")
                                        && id != cur_id
                                    {
                                        // A switch: from a weapon to another
                                        // while alive. A spawn hands out
                                        // weapons from id 0 with `idle`.
                                        if id > 0 && cur_id > 0 && alive && was_alive {
                                            signs.push(Sign {
                                                t,
                                                action: "draw",
                                                weapon: id,
                                                flags: vec![],
                                            });
                                        }
                                        cur_id = id;
                                        id_since = t;
                                    }
                                    // Which viewmodel each weapon id draws,
                                    // for reading a draw's sequence index
                                    // in the right model (a predicted switch
                                    // records the draw before the frame
                                    // that shows the new viewmodel).
                                    if field_i32(&cd.client_data, "viewmodel").is_some()
                                        && cur_id > 0
                                        && alive
                                        && !viewmodel.is_empty()
                                    {
                                        vm_of_id.insert(cur_id, viewmodel.clone());
                                    }
                                    for w in cd.weapon_data.iter().flatten() {
                                        let slot = w.weapon_index.to_u32();
                                        if let Some(r) = field_i32(&w.weapon_data, "m_fInReload") {
                                            let was =
                                                in_reload.insert(slot, r != 0).unwrap_or(false);
                                            if !was && r != 0 && slot as i32 == cur_id && alive {
                                                signs.push(Sign {
                                                    t,
                                                    action: "reload",
                                                    weapon: cur_id,
                                                    flags: vec![],
                                                });
                                            }
                                        }
                                        if let Some(c) = field_i32(&w.weapon_data, "m_iClip") {
                                            let old = clip.insert(slot, c);
                                            if old == Some(c + 1)
                                                && slot as i32 == cur_id
                                                && fires_rounds(cur_id)
                                                && alive
                                            {
                                                signs.push(Sign {
                                                    t,
                                                    action: "shot",
                                                    weapon: cur_id,
                                                    flags: if c == 0 {
                                                        vec!["last_round"]
                                                    } else {
                                                        vec![]
                                                    },
                                                });
                                            }
                                        }
                                    }
                                }
                                EngineMessage::SvcPacketEntities(pe) => {
                                    ent_set =
                                        pe.entity_states.iter().map(|es| es.entity_index).collect();
                                    for es in &pe.entity_states {
                                        other_round(
                                            &es.delta,
                                            es.entity_index,
                                            recorder,
                                            t,
                                            &mut other_body,
                                            &mut other_rounds,
                                        );
                                        if i32::from(es.entity_index) == recorder {
                                            body_updates += 1;
                                            body(
                                                &es.delta,
                                                t,
                                                cur_id,
                                                alive,
                                                &player_labels,
                                                &mut body_seq,
                                                &mut last_frame_val,
                                                &mut held_model,
                                                &mut signs,
                                                &mut body_shoot,
                                                &mut body_reload,
                                                &mut held_changes,
                                                &mut dump,
                                            );
                                        }
                                    }
                                }
                                EngineMessage::SvcDeltaPacketEntities(pe) => {
                                    for es in &pe.entity_states {
                                        if es.remove_entity {
                                            ent_set.remove(&es.entity_index);
                                            other_body.remove(&i32::from(es.entity_index));
                                            continue;
                                        }
                                        ent_set.insert(es.entity_index);
                                        if let Some(d) = &es.delta {
                                            other_round(
                                                d,
                                                es.entity_index,
                                                recorder,
                                                t,
                                                &mut other_body,
                                                &mut other_rounds,
                                            );
                                        }
                                        if i32::from(es.entity_index) == recorder
                                            && let Some(d) = &es.delta
                                        {
                                            body_updates += 1;
                                            body(
                                                d,
                                                t,
                                                cur_id,
                                                alive,
                                                &player_labels,
                                                &mut body_seq,
                                                &mut last_frame_val,
                                                &mut held_model,
                                                &mut signs,
                                                &mut body_shoot,
                                                &mut body_reload,
                                                &mut held_changes,
                                                &mut dump,
                                            );
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        if hltv {
            eprintln!("{short}: HLTV, skipped");
            continue;
        }
        let name = names
            .get(&((recorder - 1) as u8))
            .cloned()
            .unwrap_or_else(|| format!("ent{recorder}"));
        println!(
            "INFO\t{short}\t{name}\tbody_updates {body_updates}\tclient_anims {}\tserver_anims {}\tclient_events {}\tsigns {}",
            anims
                .iter()
                .filter(|a| a.carrier == Carrier::Client)
                .count(),
            anims
                .iter()
                .filter(|a| a.carrier == Carrier::Server)
                .count(),
            client_events.len(),
            signs.len()
        );

        if let Some((from, to)) = dump_from {
            for s in &signs {
                dump.push((s.t, format!("SIGN {} {}", s.action, weapon_name(s.weapon))));
            }
            dump.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (t, line) in dump.iter().filter(|(t, _)| *t >= from && *t <= to) {
                println!("{t:9.3}  {line}");
            }
            continue;
        }

        let first = first_t.unwrap_or(0.0);
        let near = |list: &[f32], t: f32, lo: f32, hi: f32| {
            list.iter().any(|&x| x - t >= lo && x - t <= hi)
        };

        // Every check, then two passes: each sign takes the earliest unused
        // record inside its window (the client's own first, then the
        // server's `svc_weaponanim`, which plays back too); a sign still
        // without one takes any unused record inside the wide window
        // (`late`), so a record that belongs to the next sign is not
        // counted twice.
        let mut jobs: Vec<Job> = Vec::new();
        for s in &signs {
            let mut flags = s.flags.clone();
            if near(&deaths, s.t, -1.0, 1.0) {
                flags.push("death");
            }
            if near(&spawns, s.t, -1.0, 1.5) {
                flags.push("spawn");
            }
            if s.t - first < 3.0 || last_t - s.t < 2.0 {
                flags.push("edge");
            }
            let mut add =
                |action: &'static str, kind: Kind, w: [f32; 4], flags: &Vec<&'static str>| {
                    jobs.push(Job {
                        action,
                        weapon: s.weapon,
                        t: s.t,
                        window: w,
                        kind,
                        flags: flags.join(","),
                        result: None,
                    });
                };
            match s.action {
                "shot" => {
                    if near(&body_shoot, s.t, -0.35, 0.35) {
                        flags.push("body");
                    }
                    add(
                        "shot_event",
                        Kind::Event(is_fire_script),
                        [-0.45, 0.05, -1.5, 1.0],
                        &flags,
                    );
                    add(
                        "shot_anim",
                        Kind::Anim(|l| l.contains("shoot") || l == "launch" || l == "fire"),
                        [-0.45, 0.10, -1.5, 1.0],
                        &flags,
                    );
                }
                "reload" => {
                    if near(&body_reload, s.t, -0.5, 0.5) {
                        flags.push("body");
                    }
                    add(
                        "reload",
                        Kind::Anim(|l| l.contains("reload") || l == "insert"),
                        [-0.60, 0.30, -2.0, 2.0],
                        &flags,
                    );
                }
                "draw" => {
                    if near(&held_changes, s.t, -0.5, 1.5) {
                        flags.push("body");
                    }
                    add("draw", Kind::Draw, [-0.60, 0.40, -2.0, 2.0], &flags);
                }
                "melee" => {
                    add(
                        "melee_event",
                        Kind::Event(is_weapon_script),
                        [-0.60, 0.30, -1.5, 1.5],
                        &flags,
                    );
                    add(
                        "melee_anim",
                        Kind::Anim(|l| {
                            l.starts_with("stab")
                                || l.starts_with("smash")
                                || l.starts_with("slash")
                        }),
                        [-0.60, 0.30, -1.5, 1.5],
                        &flags,
                    );
                }
                "nade" => {
                    if near(&grenthrow, s.t, -0.3, 1.2) {
                        flags.push("sound");
                    }
                    add(
                        "nade_pinpull",
                        Kind::Anim(|l| l.ends_with("pinpull")),
                        [-6.0, 0.30, -10.0, 1.0],
                        &flags,
                    );
                    add(
                        "nade_throw",
                        Kind::Anim(|l| l.ends_with("throw")),
                        [-0.30, 1.0, -1.5, 2.0],
                        &flags,
                    );
                    // What the client played when the grenade left the hand,
                    // whatever it was: a hand grenade with one left goes
                    // straight to `draw`, a last one to the next weapon, a
                    // roll-out to the primed `exploding_idle` (#552).
                    add("nade_follow", Kind::AnyAnim, [0.25, 0.85, 0.0, 1.5], &flags);
                }
                "bipod_down" => add(
                    "bipod_down",
                    Kind::Anim(|l| l.starts_with("uptodown") || l.starts_with("up_to_down")),
                    [-0.80, 0.40, -2.0, 2.0],
                    &flags,
                ),
                "bipod_up" => add(
                    "bipod_up",
                    Kind::Anim(|l| l.starts_with("downtoup") || l.starts_with("down_to_up")),
                    [-0.80, 0.40, -2.0, 2.0],
                    &flags,
                ),
                "rocket_up" => add(
                    "rocket_up",
                    Kind::Anim(|l| l.starts_with("down_to_up")),
                    [-0.80, 0.40, -2.0, 2.0],
                    &flags,
                ),
                "rocket_down" => add(
                    "rocket_down",
                    Kind::Anim(|l| l.starts_with("up_to_down")),
                    [-0.80, 0.40, -2.0, 2.0],
                    &flags,
                ),
                "zoom" => add("zoom", Kind::Fov, [-0.5, 0.5, -2.0, 2.0], &flags),
                "empty" => {
                    add("empty_sound", Kind::Sound, [-0.2, 0.4, -1.0, 1.0], &flags);
                    add(
                        "empty_event",
                        Kind::Event(is_weapon_script),
                        [-0.2, 0.4, -0.5, 0.5],
                        &flags,
                    );
                }
                _ => {}
            }
        }

        let draw_seqs: HashMap<i32, Vec<i32>> = vm_of_id
            .iter()
            .map(|(id, vm)| {
                let seqs = labels_of(vm)
                    .iter()
                    .enumerate()
                    .filter(|(_, l)| l.contains("draw"))
                    .map(|(i, _)| i as i32)
                    .collect();
                (*id, seqs)
            })
            .collect();
        let mut used_anim = vec![false; anims.len()];
        let mut used_event = vec![false; client_events.len()];
        let mut used_fov = vec![false; client_fov.len()];
        for wide in [false, true] {
            for job in jobs.iter_mut().filter(|j| j.result.is_none()) {
                let [lo, hi, wlo, whi] = job.window;
                let (lo, hi) = if wide { (wlo, whi) } else { (lo, hi) };
                let inside = |rt: f32| rt - job.t >= lo && rt - job.t <= hi;
                let found = match job.kind {
                    Kind::Anim(pred) => {
                        [Carrier::Client, Carrier::Server]
                            .into_iter()
                            .find_map(|carrier| {
                                let i = anims.iter().enumerate().position(|(i, a)| {
                                    !used_anim[i]
                                        && a.carrier == carrier
                                        && inside(a.t)
                                        && pred(&a.label)
                                })?;
                                used_anim[i] = true;
                                Some((anims[i].t - job.t, carrier))
                            })
                    }
                    Kind::Draw => {
                        [Carrier::Client, Carrier::Server]
                            .into_iter()
                            .find_map(|carrier| {
                                let draws = draw_seqs.get(&job.weapon);
                                let i = anims.iter().enumerate().position(|(i, a)| {
                                    !used_anim[i]
                                        && a.carrier == carrier
                                        && inside(a.t)
                                        && (draws.is_some_and(|d| d.contains(&a.seq))
                                            || a.label.contains("draw"))
                                })?;
                                used_anim[i] = true;
                                Some((anims[i].t - job.t, carrier))
                            })
                    }
                    Kind::Event(pred) => {
                        let i = client_events
                            .iter()
                            .enumerate()
                            .position(|(i, (et, n))| !used_event[i] && inside(*et) && pred(n));
                        i.map(|i| {
                            used_event[i] = true;
                            (client_events[i].0 - job.t, Carrier::Client)
                        })
                    }
                    Kind::AnyAnim => anims
                        .iter()
                        .find(|a| inside(a.t))
                        .map(|a| (a.t - job.t, a.carrier)),
                    Kind::Sound => client_sounds
                        .iter()
                        .find(|(st, n)| inside(*st) && !n.contains("pl_") && !n.contains("jump"))
                        .map(|(st, _)| (st - job.t, Carrier::Client)),
                    Kind::Fov => {
                        let i = client_fov
                            .iter()
                            .enumerate()
                            .position(|(i, (ct, _))| !used_fov[i] && inside(*ct));
                        i.map(|i| {
                            used_fov[i] = true;
                            (client_fov[i].0 - job.t, Carrier::Client)
                        })
                    }
                };
                if let Some((delay, carrier)) = found {
                    let status = match (wide, carrier) {
                        (true, _) => "late",
                        (false, Carrier::Client) => "ok",
                        (false, Carrier::Server) => "ok_server",
                    };
                    job.result = Some((status, Some(delay)));
                }
            }
        }
        // Other players' rounds against the server's fire events for them:
        // what `missing_shots` would do in a POV demo.
        let mut used_fire = vec![false; server_fire.len()];
        for &(rt, e) in &other_rounds {
            if rt - first < 3.0 || last_t - rt < 2.0 {
                continue;
            }
            let find = |used: &[bool], want: i32, lo: f32, hi: f32| {
                server_fire.iter().enumerate().position(|(i, (ft, fe))| {
                    !used[i] && *fe == want && ft - rt >= lo && ft - rt <= hi
                })
            };
            let (status, i) = match find(&used_fire, e, -0.2, 0.2) {
                Some(i) => ("ok", Some(i)),
                None => match find(&used_fire, -1, -0.2, 0.2) {
                    Some(i) => ("ok_noent", Some(i)),
                    None => ("miss", None),
                },
            };
            if let Some(i) = i {
                used_fire[i] = true;
            }
            println!(
                "EVID\t{short}\t{name}\tother_shot\t-\t{rt:.3}\t{status}\t{}\tent{e}",
                i.map_or("-".to_string(), |i| format!(
                    "{:.0}",
                    (server_fire[i].0 - rt) * 1000.0
                ))
            );
        }
        // A gun kill by another player is a shot for sure: did a fire event
        // of the killer's come with it? (`hltv_shot_evidence_probe`'s check.)
        for &(kt, killer, weapon, in_view) in &kills {
            if killer == recorder || !fires_rounds(i32::from(weapon)) || kt - first < 3.0 {
                continue;
            }
            let found = server_fire
                .iter()
                .find(|(ft, fe)| *fe == killer && ft - kt >= -0.4 && ft - kt <= 0.05);
            println!(
                "EVID\t{short}\t{name}\tother_kill\t{}\t{kt:.3}\t{}\t{}\tent{killer}{}",
                weapon_name(i32::from(weapon)),
                if found.is_some() { "ok" } else { "miss" },
                found.map_or("-".to_string(), |(ft, _)| format!(
                    "{:.0}",
                    (ft - kt) * 1000.0
                )),
                if in_view { ",in_packet" } else { "" }
            );
        }
        for job in &jobs {
            let (status, delay) = job.result.unwrap_or(("miss", None));
            println!(
                "EVID\t{short}\t{name}\t{}\t{}\t{:.3}\t{status}\t{}\t{}",
                job.action,
                weapon_name(job.weapon),
                job.t,
                delay.map_or("-".to_string(), |d| format!("{:.0}", d * 1000.0)),
                job.flags
            );
        }
    }
}

#[derive(Clone, Copy)]
enum Kind {
    Anim(fn(&str) -> bool),
    Event(fn(&str) -> bool),
    Fov,
    /// Any animation, without taking it from another sign.
    AnyAnim,
    /// A sequence index that is a `*draw*` in the new weapon's own viewmodel.
    Draw,
    /// A `Dem_Sound` frame that is not a footstep or a jump.
    Sound,
}

struct Job {
    action: &'static str,
    weapon: i32,
    t: f32,
    /// Normal window (lo, hi) and wide window, seconds from the sign.
    window: [f32; 4],
    kind: Kind,
    flags: String,
    result: Option<(&'static str, Option<f32>)>,
}

/// Another player's round, as `missing_shots` reads it in an HLTV demo: the
/// body entering a bullet weapon's `*_shoot` sequence (30-32, 36-37, 41-81),
/// or `frame` stepping back inside one.
fn other_round(
    d: &Delta,
    entity: u16,
    recorder: i32,
    t: f32,
    state: &mut HashMap<i32, (i32, i32)>,
    rounds: &mut Vec<(f32, i32)>,
) {
    let e = i32::from(entity);
    if !(1..=32).contains(&e) || e == recorder {
        return;
    }
    let (seq, frame) = (field_i32(d, "sequence"), field_i32(d, "frame"));
    if seq.is_none() && frame.is_none() {
        return;
    }
    let bullet = |s: i32| matches!(s, 30..=32 | 36..=37 | 41..=81);
    let (old_seq, old_frame) = state.get(&e).copied().unwrap_or((-1, -1));
    let new_seq = seq.unwrap_or(old_seq);
    let new_frame = frame.unwrap_or(old_frame);
    let restart = if new_seq != old_seq {
        bullet(new_seq) && old_seq >= 0
    } else {
        bullet(new_seq) && frame.is_some() && new_frame < old_frame
    };
    if restart {
        rounds.push((t, e));
    }
    state.insert(e, (new_seq, new_frame));
}

/// The recorder's own entity: body sequence entries that are signs, and the
/// backing signals.
#[allow(clippy::too_many_arguments)]
fn body(
    d: &Delta,
    t: f32,
    cur_id: i32,
    alive: bool,
    labels: &[String],
    seq: &mut i32,
    last_frame: &mut i32,
    held: &mut i32,
    signs: &mut Vec<Sign>,
    body_shoot: &mut Vec<f32>,
    body_reload: &mut Vec<f32>,
    held_changes: &mut Vec<f32>,
    dump: &mut Vec<(f32, String)>,
) {
    if let Some(w) = field_i32(d, "weaponmodel")
        && w != *held
    {
        *held = w;
        held_changes.push(t);
    }
    let frame = field_i32(d, "frame");
    let Some(new) = field_i32(d, "sequence") else {
        // A restart inside the same shoot sequence: frame steps back.
        if let Some(f) = frame {
            if f < *last_frame && body_label(labels, *seq).ends_with("_shoot") {
                body_shoot.push(t);
            }
            *last_frame = f;
        }
        return;
    };
    if let Some(f) = frame {
        *last_frame = f;
    }
    if new == *seq {
        return;
    }
    let old = std::mem::replace(seq, new);
    let label = body_label(labels, new).to_string();
    let old_label = body_label(labels, old).to_string();
    dump.push((t, format!("body {old_label} -> {label}")));
    if label.ends_with("_shoot") || label.ends_with("_roll") {
        body_shoot.push(t);
    }
    if label.contains("reload") || label.contains("zoomload") {
        body_reload.push(t);
    }
    if !alive {
        return;
    }
    let mut sign = |action: &'static str| {
        signs.push(Sign {
            t,
            action,
            weapon: cur_id,
            flags: vec![],
        })
    };
    if (82..=96).contains(&new) {
        sign("nade");
    }
    if label.ends_with("_stab")
        || label.ends_with("_swing")
        || label.ends_with("_knife_shoot")
        || label.ends_with("_spade_shoot")
    {
        sign("melee");
    }
    let deployed = |l: &str| matches!(stance_of(l), Some("bipod" | "sandbag"));
    let upright = |l: &str| matches!(stance_of(l), Some("stand" | "crouch" | "prone"));
    if is_bipod_weapon(cur_id) {
        if deployed(&label) && upright(&old_label) {
            sign("bipod_down");
        } else if upright(&label) && deployed(&old_label) {
            sign("bipod_up");
        }
    }
    if is_rocket(cur_id) {
        let zoomed =
            |l: &str| l.ends_with("_zoom") || l.ends_with("_zoomload") || l.ends_with("_shoot");
        let lowered = |l: &str| l.ends_with("_aim") || l.ends_with("_reload");
        if zoomed(&label) && lowered(&old_label) && label.ends_with("_zoom") {
            sign("rocket_up");
        } else if lowered(&label) && zoomed(&old_label) && label.ends_with("_aim") {
            sign("rocket_down");
        }
    }
}
