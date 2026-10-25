//! Which viewmodel animations a POV demo plays with no matching button
//! press: the other direction from `pov_event_audit` (#1036). For every
//! animation the recorder's viewmodel plays back, it prints one `ANIM` line
//! (TSV) with the buttons the recorder's usercmds held just before it and
//! the server-side signs beside it:
//!
//!     ANIM demo recorder src weapon kind label t a1 a2 rl wsel body_melee
//!          body_shoot shot reload draw alive near script iparam1 fparam1
//!          fparam2 bparam1 punch_x gap_ms next buttons impulse n_usercmds
//!          con_attack con_attack2 con_reload console_cmds
//!
//! `src` is `wa` (`Dem_WeaponAnim`), `svc` (`svc_weaponanim`) or `ev` (a
//! replayed `Dem_Event` weapon script, which plays its animation itself:
//! `k43.sc`, `garand.sc`, `kar.sc`, `enfield.sc` play the melee animation
//! when `iparam1 == 1`, else the shot; `melee.sc` / `knife.sc` the slash).
//! `a1` / `a2` / `rl`: IN_ATTACK / IN_ATTACK2 / IN_RELOAD held in a usercmd
//! in the 0.5 s before (to +0.05 s); `wsel`: a usercmd's `weapon_select`.
//! `body_melee` / `body_shoot`: the recorder's body entered a melee / shoot
//! sequence within 0.6 s; `shot`: the active gun's clip dropped by one within
//! 0.3 s; `reload` / `draw`: `m_fInReload` 0 -> 1 / `m_iId` changed within
//! 0.8 s. `near`: death/spawn within 1 s, edge (first 3 s / last 2 s).
//! `punch_x`: the client's `punchangle.x` (refparams) on the last frame
//! before. `gap_ms`: the longest gap between packets within 0.5 s. `next`:
//! the same sequence index read in the next viewmodel within 0.5 s (a switch
//! records the new weapon's draw while the old viewmodel is up). `con_*`:
//! `+attack` / `+attack2` / `+reload` in the `Dem_ConsoleCommand` frames of
//! the same window, the press record to trust: a melee clears the usercmd's
//! IN_ATTACK2 bit itself.
//!
//! `SHOWN` lines: stretches of frames on which the viewmodel showed a melee
//! sequence put there by a sequence index (not a melee event), with the
//! viewmodel up, how long, and whether `+attack2` came before. `SVCEV` lines
//! (POV and HLTV): every rifle fire script the server sent, with its args and
//! the nearest body sequence its entity entered. `--dump <from> <to>` prints
//! the frames of a stretch instead.
//!
//!     cargo run --release -p analysis --example phantom_anim_audit -- --models <dod/models dir> <demo>...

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

fn fires_rounds(id: i32) -> bool {
    matches!(id, 3..=12 | 17 | 18 | 20..=31 | 35 | 36 | 38)
}

fn kind_of(label: &str) -> &'static str {
    if label.starts_with("smash") || label.starts_with("stab") || label.starts_with("slash") {
        "melee"
    } else if label.contains("reload") || label == "insert" || label == "start_reload" {
        "reload"
    } else if label.contains("draw") {
        "draw"
    } else if label.contains("shoot") || label == "launch" || label == "fire" {
        "shoot"
    } else if label.contains("pinpull") || label.contains("throw") {
        "nade"
    } else if label.contains("uptodown")
        || label.contains("downtoup")
        || label.contains("up_to_down")
        || label.contains("down_to_up")
    {
        "updown"
    } else if label.contains("idle") || label == "aimed" {
        "idle"
    } else {
        "other"
    }
}

/// What a replayed weapon event plays on the local viewmodel (the shared
/// `ev_dod.cpp` branches).
fn event_anim(script: &str, iparam1: i32) -> Option<(&'static str, &'static str)> {
    let stem = script
        .strip_prefix("events/weapons/")?
        .strip_suffix(".sc")?;
    Some(match stem {
        "k43" | "garand" | "kar" | "enfield" if iparam1 == 1 => ("melee", "ev_melee"),
        "melee" | "knife" => ("melee", "ev_slash"),
        _ => ("shoot", "ev_shoot"),
    })
}

/// A rifle fire script the server sent (another player's shot or melee, or
/// in an HLTV demo anyone's).
struct SvcEv {
    t: f32,
    script: String,
    ent: Option<i32>,
    packet_index: Option<usize>,
    iparam1: i32,
    fparam1: f32,
    fparam2: f32,
    bparam1: i32,
}

/// A stretch of frames the viewmodel showed a melee sequence that a
/// sequence index (not a melee event) put there.
struct Shown {
    start: f32,
    end: f32,
    frames: usize,
    vm: String,
    seq: i32,
    label: String,
    src: &'static str,
    set_at: f32,
    weapon: i32,
}

struct Rec {
    t: f32,
    src: &'static str,
    weapon: i32,
    kind: &'static str,
    label: String,
    script: String,
    args: (i32, f32, f32, i32),
    seq: i32,
    alive: bool,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let models_at = args
        .iter()
        .position(|a| a == "--models")
        .expect("--models <dod/models dir>");
    let models_dir = std::path::PathBuf::from(&args[models_at + 1]);
    let dump = args.iter().position(|a| a == "--dump").map(|i| {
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
        let mut names: HashMap<u8, String> = HashMap::new();
        let mut recorder: i32 = -1;
        let mut hltv = false;
        let mut recs: Vec<Rec> = Vec::new();
        let mut pending: Vec<usize> = Vec::new();
        let mut client_vm = String::new();
        // (t, buttons, weapon_select, punch_x)
        let mut cmds: Vec<(f32, u16, i8, f32, i8)> = Vec::new();
        let mut packet_times: Vec<f32> = Vec::new();
        let mut cur_id = 0i32;
        let mut health = 100f32;
        let mut deadflag = 0i32;
        let mut iuser1 = 0i32;
        let mut alive = true;
        let mut clip: HashMap<u32, i32> = HashMap::new();
        let mut in_reload: HashMap<u32, bool> = HashMap::new();
        let mut body_seq: i32 = -1;
        let mut body_melee: Vec<f32> = Vec::new();
        let mut body_shoot: Vec<f32> = Vec::new();
        let mut shots: Vec<f32> = Vec::new();
        let mut reloads: Vec<f32> = Vec::new();
        let mut draws: Vec<f32> = Vec::new();
        let mut deaths: Vec<f32> = Vec::new();
        let mut spawns: Vec<f32> = Vec::new();
        let mut first_t: Option<f32> = None;
        let mut last_t = 0f32;
        let mut svc_time = 0f32;
        let mut svc_events: Vec<SvcEv> = Vec::new();
        let mut pending_svc: Vec<usize> = Vec::new();
        let mut ent_set: std::collections::BTreeSet<u16> = std::collections::BTreeSet::new();
        let mut other_seq: HashMap<i32, i32> = HashMap::new();
        // (t, entity, body label entered)
        let mut body_entries: Vec<(f32, i32, String)> = Vec::new();
        // The client's viewmodel over time, for labelling a `Dem_WeaponAnim`
        // that belongs to the weapon being switched to.
        let mut vm_changes: Vec<(f32, String)> = Vec::new();
        // The recorder's own console commands (`Dem_ConsoleCommand`: the
        // `+attack2` a key bind runs is recorded here, while the usercmd's
        // IN_ATTACK2 bit is often already cleared by the melee itself).
        let mut console: Vec<(f32, String)> = Vec::new();
        // The viewmodel's current sequence: (index, or the event that set
        // it, when set, by what).
        let mut disp: (i32, Option<&'static str>, f32, &'static str) = (-1, None, 0.0, "-");
        let mut open_disp: Option<Shown> = None;
        let mut shown: Vec<Shown> = Vec::new();

        for entry in &demo.directory.entries {
            for frame in &entry.frames {
                if let FrameData::NetworkMessage(bt) = &frame.frame_data
                    && let MessageData::Parsed(msgs) = &bt.1.messages
                {
                    for m in msgs {
                        if let NetMessage::EngineMessage(em) = m
                            && let EngineMessage::SvcTime(st) = &**em
                        {
                            svc_time = st.time;
                            packet_times.push(st.time);
                        }
                    }
                }
                let t = svc_time;
                if let Some((from, to)) = dump
                    && t >= from
                    && t <= to
                {
                    match &frame.frame_data {
                        FrameData::NetworkMessage(bt) => {
                            let uc = &bt.1.info.usercmd;
                            println!(
                                "{t:9.3} net  ftime {:.4} buttons {:#06x} msec {} imp {} wsel {} vm {}",
                                frame.time,
                                uc.buttons,
                                uc.msec,
                                uc.impulse,
                                uc.weapon_select,
                                models
                                    .get(&(bt.1.info.viewmodel as u32))
                                    .map_or("-", String::as_str)
                            );
                        }
                        FrameData::Event(ev) => println!(
                            "{t:9.3} Dem_Event {} ent {} ip1 {} fp {:.4} {:.4} bp1 {}",
                            events.get(&(ev.index as u32)).map_or("?", String::as_str),
                            ev.args.entity_index,
                            ev.args.iparam1,
                            ev.args.fparam1,
                            ev.args.fparam2,
                            ev.args.bparam1
                        ),
                        FrameData::WeaponAnimation(wa) => {
                            println!("{t:9.3} Dem_WeaponAnim seq {}", wa.anim)
                        }
                        FrameData::ConsoleCommand(c) => println!(
                            "{t:9.3} cmd {}",
                            clean(&String::from_utf8_lossy(&c.command.0))
                        ),
                        _ => {}
                    }
                }
                match &frame.frame_data {
                    FrameData::Event(ev) => {
                        if let Some(name) = events.get(&(ev.index as u32))
                            && let Some((kind, src)) = event_anim(name, ev.args.iparam1)
                        {
                            let _ = src;
                            recs.push(Rec {
                                t,
                                src: "ev",
                                weapon: cur_id,
                                kind,
                                label: src.to_string(),
                                script: name.trim_start_matches("events/weapons/").to_string(),
                                args: (
                                    ev.args.iparam1,
                                    ev.args.fparam1,
                                    ev.args.fparam2,
                                    ev.args.bparam1,
                                ),
                                seq: -1,
                                alive,
                            });
                            disp = (-1, Some(src), t, "ev");
                        }
                    }
                    FrameData::ConsoleCommand(c) => {
                        console.push((t, clean(&String::from_utf8_lossy(&c.command.0))));
                    }
                    FrameData::WeaponAnimation(wa) => {
                        pending.push(recs.len());
                        recs.push(Rec {
                            t,
                            src: "wa",
                            weapon: cur_id,
                            kind: "",
                            label: String::new(),
                            script: String::new(),
                            args: (0, 0.0, 0.0, 0),
                            seq: wa.anim,
                            alive,
                        });
                        disp = (wa.anim, None, t, "wa");
                    }
                    FrameData::NetworkMessage(bt) => {
                        recorder = bt.1.info.refparams.player_num + 1;
                        let uc = &bt.1.info.usercmd;
                        cmds.push((
                            t,
                            uc.buttons,
                            uc.weapon_select,
                            bt.1.info
                                .refparams
                                .punch_angle
                                .first()
                                .copied()
                                .unwrap_or(0.0),
                            uc.impulse,
                        ));
                        if let Some(name) = models.get(&(bt.1.info.viewmodel as u32))
                            && *name != client_vm
                        {
                            client_vm = name.clone();
                            vm_changes.push((t, name.clone()));
                        }
                        // What the viewmodel shows on this frame: the last
                        // sequence index set, read in the model now up.
                        if disp.1.is_none() && disp.0 >= 0 && alive {
                            let label = labels_of(&client_vm)
                                .get(disp.0 as usize)
                                .cloned()
                                .unwrap_or_default();
                            if kind_of(&label) == "melee" {
                                match &mut open_disp {
                                    Some(o) if o.vm == client_vm && o.seq == disp.0 => {
                                        o.end = t;
                                        o.frames += 1;
                                    }
                                    _ => {
                                        if let Some(o) = open_disp.take() {
                                            shown.push(o);
                                        }
                                        open_disp = Some(Shown {
                                            start: t,
                                            end: t,
                                            frames: 1,
                                            vm: client_vm.clone(),
                                            seq: disp.0,
                                            label,
                                            src: disp.3,
                                            set_at: disp.2,
                                            weapon: cur_id,
                                        });
                                    }
                                }
                            } else if let Some(o) = open_disp.take() {
                                shown.push(o);
                            }
                        } else if let Some(o) = open_disp.take() {
                            shown.push(o);
                        }
                        for i in pending_svc.drain(..) {
                            let e = &mut svc_events[i];
                            if e.ent.is_none() {
                                e.ent = e
                                    .packet_index
                                    .and_then(|i| ent_set.iter().nth(i))
                                    .map(|x| i32::from(*x));
                            }
                        }
                        for i in pending.drain(..) {
                            let r = &mut recs[i];
                            r.label = labels_of(&client_vm)
                                .get(r.seq as usize)
                                .cloned()
                                .unwrap_or_else(|| format!("#{}", r.seq));
                            r.kind = kind_of(&r.label);
                            r.script = client_vm.trim_start_matches("models/").to_string();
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
                                    && let [_, victim, ..] = um.data[..]
                                    && i32::from(victim) == recorder
                                {
                                    deaths.push(t);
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
                                EngineMessage::SvcEvent(e) => {
                                    for ev in &e.events {
                                        let Some(n) = events.get(&ev.event_index.to_u32()) else {
                                            continue;
                                        };
                                        let stem = n
                                            .trim_start_matches("events/weapons/")
                                            .trim_end_matches(".sc");
                                        if !matches!(
                                            stem,
                                            "k43" | "garand" | "kar" | "enfield" | "m1carbine"
                                        ) {
                                            continue;
                                        }
                                        let d = ev.delta.as_ref();
                                        let gi = |k: &str| d.and_then(|d| field_i32(d, k));
                                        let gf = |k: &str| d.and_then(|d| field_f32(d, k));
                                        let packet_index =
                                            ev.packet_index.as_ref().map(|b| b.to_u32() as usize);
                                        svc_events.push(SvcEv {
                                            t,
                                            script: stem.to_string(),
                                            ent: gi("entindex").filter(|e| *e > 0),
                                            packet_index,
                                            iparam1: gi("iparam1").unwrap_or(0),
                                            fparam1: gf("fparam1").unwrap_or(0.0),
                                            fparam2: gf("fparam2").unwrap_or(0.0),
                                            bparam1: gi("bparam1").unwrap_or(0),
                                        });
                                        pending_svc.push(svc_events.len() - 1);
                                    }
                                }
                                EngineMessage::SvcWeaponAnim(wa) => {
                                    pending.push(recs.len());
                                    recs.push(Rec {
                                        t,
                                        src: "svc",
                                        weapon: cur_id,
                                        kind: "",
                                        label: String::new(),
                                        script: String::new(),
                                        args: (0, 0.0, 0.0, 0),
                                        seq: i32::from(wa.sequence_number),
                                        alive,
                                    });
                                    disp = (i32::from(wa.sequence_number), None, t, "svc");
                                }
                                EngineMessage::SvcClientData(cd) => {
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
                                    alive = now_alive;
                                    if let Some(id) = field_i32(&cd.client_data, "m_iId")
                                        && id != cur_id
                                    {
                                        if id > 0 && cur_id > 0 && alive {
                                            draws.push(t);
                                        }
                                        cur_id = id;
                                    }
                                    for w in cd.weapon_data.iter().flatten() {
                                        let slot = w.weapon_index.to_u32();
                                        if let Some(r) = field_i32(&w.weapon_data, "m_fInReload") {
                                            let was =
                                                in_reload.insert(slot, r != 0).unwrap_or(false);
                                            if !was && r != 0 && slot as i32 == cur_id && alive {
                                                reloads.push(t);
                                            }
                                        }
                                        if let Some(c) = field_i32(&w.weapon_data, "m_iClip") {
                                            let old = clip.insert(slot, c);
                                            if old == Some(c + 1)
                                                && slot as i32 == cur_id
                                                && fires_rounds(cur_id)
                                                && alive
                                            {
                                                shots.push(t);
                                            }
                                        }
                                    }
                                }
                                EngineMessage::SvcPacketEntities(pe) => {
                                    ent_set =
                                        pe.entity_states.iter().map(|es| es.entity_index).collect();
                                    for es in &pe.entity_states {
                                        others(
                                            &es.delta,
                                            es.entity_index,
                                            t,
                                            &player_labels,
                                            &mut other_seq,
                                            &mut body_entries,
                                        );
                                        if i32::from(es.entity_index) == recorder {
                                            body(
                                                &es.delta,
                                                t,
                                                &player_labels,
                                                &mut body_seq,
                                                &mut body_melee,
                                                &mut body_shoot,
                                            );
                                        }
                                    }
                                }
                                EngineMessage::SvcDeltaPacketEntities(pe) => {
                                    for es in &pe.entity_states {
                                        if es.remove_entity {
                                            ent_set.remove(&es.entity_index);
                                            continue;
                                        }
                                        ent_set.insert(es.entity_index);
                                        if let Some(d) = &es.delta {
                                            others(
                                                d,
                                                es.entity_index,
                                                t,
                                                &player_labels,
                                                &mut other_seq,
                                                &mut body_entries,
                                            );
                                        }
                                        if i32::from(es.entity_index) == recorder
                                            && let Some(d) = &es.delta
                                        {
                                            body(
                                                d,
                                                t,
                                                &player_labels,
                                                &mut body_seq,
                                                &mut body_melee,
                                                &mut body_shoot,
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
        // Every rifle fire script the server sent, with the body sequence its
        // entity entered nearest to it (within 0.4 s).
        for e in &svc_events {
            let ent = e.ent.unwrap_or(-1);
            let lo = body_entries.partition_point(|b| b.0 < e.t - 0.4);
            let body = body_entries[lo..]
                .iter()
                .take_while(|b| b.0 <= e.t + 0.4)
                .filter(|b| b.1 == ent)
                .min_by(|a, b| (a.0 - e.t).abs().total_cmp(&(b.0 - e.t).abs()))
                .map_or("-".to_string(), |b| {
                    format!("{}@{:.0}", b.2, (b.0 - e.t) * 1000.0)
                });
            println!(
                "SVCEV\t{short}\t{}\t{:.3}\t{}\t{ent}\t{}\t{:.4}\t{:.4}\t{}\t{body}",
                if hltv { "HLTV" } else { "POV" },
                e.t,
                e.script,
                e.iparam1,
                e.fparam1,
                e.fparam2,
                e.bparam1
            );
        }
        if hltv {
            eprintln!("{short}: HLTV, no ANIM lines");
            continue;
        }
        let name = names
            .get(&((recorder - 1) as u8))
            .cloned()
            .unwrap_or_else(|| format!("ent{recorder}"));
        let first = first_t.unwrap_or(0.0);
        let near = |list: &[f32], t: f32, lo: f32, hi: f32| {
            list.iter().any(|&x| x - t >= lo && x - t <= hi)
        };
        let yn = |b: bool| if b { "1" } else { "0" };
        println!("INFO\t{short}\t{name}\trecs {}", recs.len());
        if let Some(o) = open_disp.take() {
            shown.push(o);
        }
        for s in &shown {
            let clo = console.partition_point(|c| c.0 < s.set_at - 0.5);
            let chi = console.partition_point(|c| c.0 <= s.start + 0.05);
            let a2 = console[clo..chi].iter().any(|c| c.1 == "+attack2");
            let lo = cmds.partition_point(|c| c.0 < s.set_at - 0.5);
            let hi = cmds.partition_point(|c| c.0 <= s.start + 0.05);
            let b2 = cmds[lo..hi].iter().any(|c| c.1 & 2048 != 0);
            println!(
                "SHOWN\t{short}\t{name}\t{}\t{}\t{}\t{}\t{:.3}\t{:.3}\t{:.0}\t{}\t{}\t{:.3}\t{}",
                weapon_name(s.weapon),
                s.vm.trim_start_matches("models/"),
                s.seq,
                s.label,
                s.start,
                s.end,
                (s.end - s.start) * 1000.0,
                s.frames,
                s.src,
                s.set_at,
                if a2 || b2 { "a2" } else { "-" }
            );
        }
        for r in &recs {
            if r.label.is_empty() {
                continue;
            }
            // Buttons in [-0.5, +0.05]: cmds are in time order.
            let lo = cmds.partition_point(|c| c.0 < r.t - 0.5);
            let hi = cmds.partition_point(|c| c.0 <= r.t + 0.05);
            let win = &cmds[lo..hi];
            let held = |bit: u16| win.iter().any(|c| c.1 & bit != 0);
            let wsel = win.iter().any(|c| c.2 != 0);
            let btn = win.iter().fold(0u16, |a, c| a | c.1);
            let imp = win.iter().map(|c| c.4).find(|&i| i != 0).unwrap_or(0);
            let ncmd = win.len();
            // Console commands in the same window: the press record that
            // survives the weapon code clearing a button bit.
            let clo = console.partition_point(|c| c.0 < r.t - 0.5);
            let chi = console.partition_point(|c| c.0 <= r.t + 0.05);
            let cwin: Vec<&str> = console[clo..chi]
                .iter()
                .map(|c| c.1.as_str())
                .filter(|c| {
                    !matches!(
                        *c,
                        "+forward"
                            | "-forward"
                            | "+back"
                            | "-back"
                            | "+moveleft"
                            | "-moveleft"
                            | "+moveright"
                            | "-moveright"
                            | "+duck"
                            | "-duck"
                            | "+jump"
                            | "-jump"
                            | "+speed"
                            | "-speed"
                            | "+showscores"
                            | "-showscores"
                    )
                })
                .collect();
            let has = |w: &str| cwin.contains(&w);
            let c_a1 = has("+attack");
            let c_a2 = has("+attack2");
            let c_rl = has("+reload");
            let cmds_s = if cwin.is_empty() {
                "-".to_string()
            } else {
                cwin.join(";")
            };
            let punch = cmds[..cmds.partition_point(|c| c.0 <= r.t)]
                .last()
                .map_or(0.0, |c| c.3);
            let plo = packet_times.partition_point(|&p| p < r.t - 0.5);
            let phi = packet_times.partition_point(|&p| p <= r.t + 0.5);
            let gap = packet_times[plo..phi]
                .windows(2)
                .map(|w| w[1] - w[0])
                .fold(0f32, f32::max);
            // The same sequence index in the next viewmodel the client shows
            // within 0.5 s, if it changes: a switch records the new weapon's
            // draw while the old viewmodel is still up.
            let next = if r.src == "ev" {
                "-".to_string()
            } else {
                let model = format!("models/{}", r.script);
                vm_changes
                    .iter()
                    .find(|(vt, vm)| *vt >= r.t && *vt <= r.t + 0.5 && *vm != model)
                    .map_or("-".to_string(), |(_, vm)| {
                        format!(
                            "{}:{}",
                            vm.trim_start_matches("models/"),
                            labels_of(vm)
                                .get(r.seq as usize)
                                .cloned()
                                .unwrap_or_else(|| format!("#{}", r.seq))
                        )
                    })
            };
            let mut nearf: Vec<&str> = Vec::new();
            if near(&deaths, r.t, -1.0, 1.0) {
                nearf.push("death");
            }
            if near(&spawns, r.t, -1.0, 1.5) {
                nearf.push("spawn");
            }
            if r.t - first < 3.0 || last_t - r.t < 2.0 {
                nearf.push("edge");
            }
            println!(
                "ANIM\t{short}\t{name}\t{}\t{}\t{}\t{}\t{:.3}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:.4}\t{:.4}\t{}\t{:.2}\t{:.0}\t{next}\t{btn:#06x}\t{imp}\t{ncmd}\t{}\t{}\t{}\t{cmds_s}",
                r.src,
                weapon_name(r.weapon),
                r.kind,
                r.label,
                r.t,
                yn(held(1)),
                yn(held(2048)),
                yn(held(8192)),
                yn(wsel),
                yn(near(&body_melee, r.t, -0.6, 0.6)),
                yn(near(&body_shoot, r.t, -0.6, 0.6)),
                yn(near(&shots, r.t, -0.3, 0.3)),
                yn(near(&reloads, r.t, -0.8, 0.8)),
                yn(near(&draws, r.t, -0.8, 0.8)),
                yn(r.alive),
                if nearf.is_empty() {
                    "-".to_string()
                } else {
                    nearf.join(",")
                },
                if r.script.is_empty() { "-" } else { &r.script },
                r.args.0,
                r.args.1,
                r.args.2,
                r.args.3,
                punch,
                gap * 1000.0,
                yn(c_a1),
                yn(c_a2),
                yn(c_rl)
            );
        }
    }
}

/// Body sequence entries of every player but by sequence change only.
fn others(
    d: &Delta,
    entity: u16,
    t: f32,
    labels: &[String],
    seqs: &mut HashMap<i32, i32>,
    out: &mut Vec<(f32, i32, String)>,
) {
    let e = i32::from(entity);
    if !(1..=32).contains(&e) {
        return;
    }
    let Some(new) = field_i32(d, "sequence") else {
        return;
    };
    if seqs.insert(e, new) == Some(new) {
        return;
    }
    let label = usize::try_from(new)
        .ok()
        .and_then(|i| labels.get(i))
        .map_or("?", String::as_str);
    out.push((t, e, label.to_string()));
}

fn body(
    d: &Delta,
    t: f32,
    labels: &[String],
    seq: &mut i32,
    body_melee: &mut Vec<f32>,
    body_shoot: &mut Vec<f32>,
) {
    let Some(new) = field_i32(d, "sequence") else {
        return;
    };
    if new == *seq {
        return;
    }
    *seq = new;
    let label = usize::try_from(new)
        .ok()
        .and_then(|i| labels.get(i))
        .map_or("", String::as_str);
    if label.ends_with("_stab")
        || label.ends_with("_swing")
        || label.ends_with("_knife_shoot")
        || label.ends_with("_spade_shoot")
    {
        body_melee.push(t);
    } else if label.ends_with("_shoot") || label.ends_with("_roll") {
        body_shoot.push(t);
    }
}
