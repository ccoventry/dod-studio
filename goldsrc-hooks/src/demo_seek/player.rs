//! The calls into `DemoPlayer.dll`'s `IDemoPlayer` and its HLTV world that
//! [`super`] drives: finding the player, reading its clock, pausing, and
//! landing a seek. 32-bit x86 only; other targets get the stub in
//! `demo_seek.rs`.

use std::ffi::c_void;

use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};

use super::chain::{counted_from, in_flight, stepped_seek, steps};
use super::rewind::{
    FEED_CLEAR_FRAMES, feed_clear_at, recording_start, rewind_base, rewind_step, rewinds, shortened,
};
use super::*;

type CreateInterfaceFn = unsafe extern "C" fn(*const c_char, *mut i32) -> *mut c_void;
// `bool` crosses as a byte in a 4-byte slot. On return MSVC sets only `al`
// (the Anniversary `IsActive` is `cmp; setne al; ret`), while rustc takes a
// `u8`/`bool` return as already widened to 32 bits -- so read all of `eax`
// and keep the low byte, see [`is_set`].
type SetWorldTimeFn = unsafe extern "thiscall" fn(*mut c_void, f64, u32);
type ByteFn = unsafe extern "thiscall" fn(*mut c_void) -> u32;
type TimeFn = unsafe extern "thiscall" fn(*mut c_void) -> f64;
type SetPausedFn = unsafe extern "thiscall" fn(*mut c_void, u32);
type SetTimeScaleFn = unsafe extern "thiscall" fn(*mut c_void, f32);
type TimeScaleFn = unsafe extern "thiscall" fn(*mut c_void) -> f32;
type FrameByTimeFn = unsafe extern "thiscall" fn(*mut c_void, f64) -> *const u8;

/// The `IDemoPlayer` singleton, once `DemoPlayer.dll` is loaded and is a
/// build in [`BUILDS`].
pub(crate) fn find() -> Result<(*mut c_void, &'static Build), String> {
    let module = unsafe { GetModuleHandleA(c"DemoPlayer.dll".as_ptr() as *const u8) };
    if module.is_null() {
        return Err("DemoPlayer.dll is not loaded; start the demo with viewdemo".into());
    }
    let Some((stamp, size)) = (unsafe { crate::pe::image_identity(module as *mut u8) }) else {
        return Err("DemoPlayer.dll has no readable PE header".into());
    };
    let Some(build) = BUILDS
        .iter()
        .find(|b| b.time_date_stamp == stamp && b.size_of_image == size)
    else {
        return Err(crate::pe::unknown_build(
            "DemoPlayer.dll",
            Some((stamp, size)),
        ));
    };
    let Some(create) =
        (unsafe { GetProcAddress(module, c"CreateInterface".as_ptr() as *const u8) })
    else {
        return Err("DemoPlayer.dll exports no CreateInterface".into());
    };
    // Safety: the export's signature is the Source/GoldSrc interface
    // factory's, and this build is one the verify script checked.
    let create: CreateInterfaceFn = unsafe { std::mem::transmute(create) };
    let player = unsafe { create(c"demoplayer001".as_ptr(), std::ptr::null_mut()) };
    if player.is_null() {
        return Err("DemoPlayer.dll did not hand out demoplayer001".into());
    }
    Ok((player, build))
}

/// A `bool` an MSVC method returned: `al`, whatever the rest of `eax` holds.
fn is_set(eax: u32) -> bool {
    eax & 0xff != 0
}

/// Slot `index` of `object`'s vftable.
unsafe fn slot<F: Copy>(object: *mut c_void, index: usize) -> F {
    unsafe {
        let vftable = *(object as *const *const usize);
        std::mem::transmute_copy(&*vftable.add(index))
    }
}

/// While a `viewdemo` demo is still being read: how much of it the
/// player holds, in seconds (end minus start of the buffered world).
pub(super) fn buffered_while_loading() -> Option<f64> {
    let (player, _) = find().ok()?;
    // Safety: the same slots `seek` uses, checked against both builds.
    unsafe {
        let is_active: ByteFn = slot(player, SLOT_IS_ACTIVE);
        let is_loading: ByteFn = slot(player, SLOT_IS_LOADING);
        if !is_set(is_active(player)) || !is_set(is_loading(player)) {
            return None;
        }
        let get_start: TimeFn = slot(player, SLOT_GET_START_TIME);
        let get_end: TimeFn = slot(player, SLOT_GET_END_TIME);
        Some(get_end(player) - get_start(player))
    }
}

/// `None` before the session's first demo too: the player reads its start and
/// end times through its world, which is null until then.
pub(super) fn clock() -> Option<Clock> {
    let (player, _) = find().ok()?;
    // Safety: the field and every slot are checked against both builds by
    // tools/verify_demo_seek_offsets.py, and `find` refused any other.
    unsafe {
        let world = *((player as *const u8).add(FIELD_WORLD) as *const *mut c_void);
        if world.is_null() {
            return None;
        }
        let is_active: ByteFn = slot(player, SLOT_IS_ACTIVE);
        let is_loading: ByteFn = slot(player, SLOT_IS_LOADING);
        let is_paused: ByteFn = slot(player, SLOT_IS_PAUSED);
        let get_now: TimeFn = slot(player, SLOT_GET_WORLD_TIME);
        let get_start: TimeFn = slot(player, SLOT_GET_START_TIME);
        let get_end: TimeFn = slot(player, SLOT_GET_END_TIME);
        let get_scale: TimeScaleFn = slot(player, SLOT_GET_TIME_SCALE);
        Some(Clock {
            active: is_set(is_active(player)),
            loading: is_set(is_loading(player)),
            paused: is_set(is_paused(player)),
            now: get_now(player),
            start: get_start(player),
            end: get_end(player),
            time_scale: get_scale(player),
        })
    }
}

/// What a waiting seek watches (#928): the clock, and whether it sits
/// just before a frame, where a gap jump lands it.
pub(super) fn look() -> Option<Look> {
    let c = clock()?;
    let mut before_frame = false;
    if let Ok((player, _)) = find() {
        // Safety: the field and slot `skip_gap` reads, checked against
        // both builds by tools/verify_demo_seek_offsets.py.
        unsafe {
            let world = *((player as *const u8).add(FIELD_WORLD) as *const *mut c_void);
            if !world.is_null() {
                let frame_by_time: FrameByTimeFn = slot(world, WORLD_SLOT_GET_FRAME_BY_TIME);
                let frame = frame_by_time(world, c.now);
                if !frame.is_null() {
                    let ahead = f64::from((frame as *const f32).read_unaligned()) - c.now;
                    before_frame = (0.0..=0.02).contains(&ahead);
                }
            }
        }
    }
    Some(Look {
        active: c.active,
        loading: c.loading,
        paused: c.paused,
        now: c.now,
        scale: c.time_scale,
        before_frame,
    })
}

/// [`super::skip_gap`]'s look and jump: the clock before and after.
pub(super) fn skip_gap() -> Option<(f64, f64)> {
    // Safety: a plain lookup of a loaded module by name.
    if unsafe { GetModuleHandleA(c"Core.dll".as_ptr() as *const u8) }.is_null() {
        return None;
    }
    let (player, _) = find().ok()?;
    // Safety: the slots and fields `seek` uses, checked against both
    // builds by tools/verify_demo_seek_offsets.py.
    unsafe {
        let is_active: ByteFn = slot(player, SLOT_IS_ACTIVE);
        let is_paused: ByteFn = slot(player, SLOT_IS_PAUSED);
        if !is_set(is_active(player)) || is_set(is_paused(player)) {
            return None;
        }
        let world = *((player as *const u8).add(FIELD_WORLD) as *const *mut c_void);
        if world.is_null() {
            return None;
        }
        let get_now: TimeFn = slot(player, SLOT_GET_WORLD_TIME);
        let now = get_now(player);
        let frame_by_time: FrameByTimeFn = slot(world, WORLD_SLOT_GET_FRAME_BY_TIME);
        let frame = frame_by_time(world, now);
        if frame.is_null() {
            return None;
        }
        let frame_time = (frame as *const f32).read_unaligned();
        let frame_seq = (frame.add(FRAME_SEQ_NR) as *const u32).read_unaligned();
        let sent_seq =
            ((player as *const u8).add(FIELD_LAST_FRAME_SEQ_NR) as *const u32).read_unaligned();
        let to = gap_landing(now, frame_time, frame_seq, sent_seq)?;
        let set_world_time: SetWorldTimeFn = slot(player, SLOT_SET_WORLD_TIME);
        set_world_time(player, to, 0);
        Some((now, to))
    }
}

pub(super) fn set_paused(paused: bool) -> Result<(), String> {
    let (player, _) = find()?;
    // Safety: as in `clock`.
    unsafe {
        let set: SetPausedFn = slot(player, SLOT_SET_PAUSED);
        set(player, paused as u32);
    }
    Ok(())
}

pub(super) fn set_time_scale(scale: f32) -> Result<(), String> {
    let (player, _) = find()?;
    // Safety: as in `clock`.
    unsafe {
        let set: SetTimeScaleFn = slot(player, SLOT_SET_TIME_SCALE);
        set(player, scale);
    }
    Ok(())
}

/// One frame of a stepped seek: `Ok(true)` once it has landed and a frame
/// has passed since.
pub(super) fn step(seek: &mut Pending) -> Result<bool, String> {
    let (player, _) = find()?;
    // Safety: the slots `seek` uses, checked against both builds, and
    // `m_LastFrameTime`, which `seek`'s skip already writes.
    unsafe {
        let is_active: ByteFn = slot(player, SLOT_IS_ACTIVE);
        if !is_set(is_active(player)) {
            return Err("the demo stopped".into());
        }
        // One step per datagram: two steps sent together could overflow.
        // A rewind's start frame goes first, or the first step would be
        // a backward jump that replays nothing.
        let last_frame_time =
            ((player as *const u8).add(FIELD_LAST_FRAME_TIME) as *const f64).read_unaligned();
        let ready = match seek.rewind_from {
            Some(from) => rewound(last_frame_time, from),
            None => sent(last_frame_time, seek.last_set),
        };
        let ready = ready && bodies::ready_to_step();
        if !ready && seek.waited < MAX_WAIT_FRAMES {
            seek.waited += 1;
            return Ok(false);
        }
        seek.waited = 0;
        seek.rewind_from = None;
        if seek.landed {
            return Ok(true);
        }
        let get_now: TimeFn = slot(player, SLOT_GET_WORLD_TIME);
        let set_world_time: SetWorldTimeFn = slot(player, SLOT_SET_WORLD_TIME);
        let cleared = seek.feed.cleared >= FEED_CLEAR_FRAMES;
        let now = get_now(player);
        let next = rewind_step(now, seek.target, seek.feed.at, cleared);
        let t = match shortened(next, now, bodies::short_steps_from(seek.target)) {
            Step::To(t) => t,
            Step::ClearFeed => {
                // The kills the steps replayed too early to still be up
                // at the target (module doc).
                seek.feed.cleared += 1;
                if let Err(why) = crate::deathmsg::clear_for_rewind(seek.last_set, seek.feed.keep) {
                    crate::debug::report(&format!(
                        "demo_seek: could not empty the kill feed before the seek lands: {why}"
                    ));
                }
                return Ok(false);
            }
            Step::Land(t) => {
                seek.landed = true;
                t
            }
        };
        crate::deathmsg::seek_restamp::step_to(t);
        bodies::step_to(t);
        set_world_time(player, t, 0);
        seek.last_set = t;
    }
    seek.steps += 1;
    Ok(false)
}

/// [`recording_start`] of the demo in the player.
pub(super) fn recording_starts() -> Option<f64> {
    let (player, _) = find().ok()?;
    // Safety: `find` handed the player out and refused any build but the
    // checked ones.
    unsafe {
        let get_start: TimeFn = slot(player, SLOT_GET_START_TIME);
        recording_start_in(player, get_start(player))
    }
}

/// [`recording_start`] in `player`'s world, or `None` with no world.
///
/// # Safety
/// `player` is the demo player [`find`] handed out.
unsafe fn recording_start_in(player: *mut c_void, start: f64) -> Option<f64> {
    // Safety: the field and slot `skip_gap` reads, checked against both
    // builds by tools/verify_demo_seek_offsets.py.
    unsafe {
        let world = *((player as *const u8).add(FIELD_WORLD) as *const *mut c_void);
        if world.is_null() {
            return None;
        }
        let frame_by_time: FrameByTimeFn = slot(world, WORLD_SLOT_GET_FRAME_BY_TIME);
        recording_start(start, |t| {
            let frame = frame_by_time(world, t);
            (!frame.is_null()).then(|| (frame as *const f32).read_unaligned())
        })
    }
}

pub(super) fn seek(
    arg: f64,
    relative: bool,
    skip_between: bool,
    then: Option<String>,
) -> Result<String, String> {
    let (player, build) = find()?;
    unsafe { crate::debug::report(&format!("demo_seek: {} DemoPlayer.dll", build.name)) };
    // Safety: every slot and field below is checked against both builds by
    // tools/verify_demo_seek_offsets.py, and `find` refused any other build.
    unsafe {
        let is_active: ByteFn = slot(player, SLOT_IS_ACTIVE);
        if !is_set(is_active(player)) {
            return Err("not viewing a demo (works under viewdemo, not playdemo)".into());
        }
        let get_end: TimeFn = slot(player, SLOT_GET_END_TIME);
        let is_loading: ByteFn = slot(player, SLOT_IS_LOADING);
        if is_set(is_loading(player)) {
            return Err(format!(
                "the demo is still loading (up to {:.1} s so far); wait for \"Demo file completely loaded.\"",
                get_end(player)
            ));
        }
        let get_now: TimeFn = slot(player, SLOT_GET_WORLD_TIME);
        let get_start: TimeFn = slot(player, SLOT_GET_START_TIME);
        let (now, start, end) = (get_now(player), get_start(player), get_end(player));
        let set_world_time: SetWorldTimeFn = slot(player, SLOT_SET_WORLD_TIME);
        let mut pending = lock_or_recover(&PENDING);
        crate::deathmsg::seek_restamp::cancel(); // a stepped one notes anew from its clear
        // A seek on its way: count from where it is heading (`chain.rs`).
        let chain = in_flight(pending.as_ref());
        let to = landing(counted_from(now, chain), arg, relative, start, end);
        if rewinds(now, to, skip_between) {
            // Cleared first: a player with no `HLTV` message before the
            // landing has no zoom there.
            crate::hltv_fov::clear_logged("a backward seek");
            let hltv = engine::engfuncs().is_some_and(|e| (e.is_spectate_only)() != 0);
            let recording = if hltv {
                None
            } else {
                recording_start_in(player, start)
            };
            let base = rewind_base(start, recording, to);
            let from =
                ((player as *const u8).add(FIELD_LAST_FRAME_TIME) as *const f64).read_unaligned();
            set_world_time(player, base, 0);
            let mut seek = Pending::new(to, then, base);
            seek.rewind_from = Some(from);
            seek.feed.at = Some(feed_clear_at(to, crate::deathmsg::notice_lifetime()));
            bodies::rewind(base);
            *pending = Some(seek);
            let from_where = if recording.is_some() {
                "the first recorded frame"
            } else {
                "the start"
            };
            return Ok(format!(
                "{now:.2} -> {to:.2} s, going back: from {from_where} ({base:.2}) in steps of {STEP_SECONDS} s, so flags, scores and zoom are right (demo runs {start:.2} to {end:.2})"
            ));
        }
        // A forward seek from inside a POV demo's gap before its recording
        // (a freshly loaded, paused demo, `forcehltv_now`) starts at the
        // recording: the gap holds nothing to replay, and stepping
        // through it took 137 steps, 7.5 s (PRE). Not gated to POV: an
        // HLTV demo with a hole over 2 s in its first 30 s jumps it too,
        // and the jump's first frame still carries the reliable data of
        // the frames it passes, as any forward jump's does. A level change
        // is never in that look: viewdemo stops loading where the clock
        // turns back (#866).
        let now = match recording_start_in(player, start) {
            Some(first) if chain.is_none() && now < first && first < to => {
                set_world_time(player, first, 0);
                first
            }
            _ => now,
        };
        if steps(now, to, skip_between, chain) {
            // Each frame from here moves the clock one step (`step`).
            let lifetime = crate::deathmsg::notice_lifetime();
            *pending = Some(stepped_seek(to, then, now, chain, lifetime));
            bodies::forward(now);
            return Ok(format!(
                "{now:.2} -> {to:.2} s in steps of {STEP_SECONDS} s, emptying the kill feed on the way (demo runs {start:.2} to {end:.2})"
            ));
        }
        set_world_time(player, to, 0);
        bodies::jump(to);
        // A follow-up still waits a frame, for the landing frame to reach
        // the client; a seek that was stepping is replaced by this one.
        *pending = then.map(|then| {
            let mut seek = Pending::new(to, Some(then), to);
            seek.landed = true;
            seek
        });
        drop(pending);

        let mut skipped = "";
        if skip_between {
            let world = *((player as *const u8).add(FIELD_WORLD) as *const *mut c_void);
            if !world.is_null() {
                let frame_by_time: FrameByTimeFn = slot(world, WORLD_SLOT_GET_FRAME_BY_TIME);
                let frame = frame_by_time(world, to);
                if !frame.is_null() {
                    let landing_seq = (frame.add(FRAME_SEQ_NR) as *const u32).read_unaligned();
                    let last_seq = (player as *mut u8).add(FIELD_LAST_FRAME_SEQ_NR) as *mut u32;
                    if let Some(mark) = skip_mark(last_seq.read_unaligned(), landing_seq) {
                        last_seq.write_unaligned(mark);
                        ((player as *mut u8).add(FIELD_LAST_FRAME_TIME) as *mut f64)
                            .write_unaligned(to);
                        skipped = ", skipping what lies between";
                    }
                }
            }
        }
        Ok(format!(
            "{now:.2} -> {to:.2} s (demo runs {start:.2} to {end:.2}){skipped}"
        ))
    }
}
