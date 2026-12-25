//! `viewdemo` plays through a long stall in a recorder's connection instead
//! of stopping there (part of #2297).
//!
//! ## The fault
//!
//! During such a stall a server names a packet it no longer has as the one an
//! update is built on, while it really used the newer packet in the same slot
//! of its ring (`analysis::server_frames` has the whole story). `Core.dll`'s
//! `Server` believes the name: `ParseDeltaPacketEntities` and
//! `ParseClientData` look it up in a table of the last 256 packets
//! (`m_SeqNrMap`). Built on the old packet, the update can hold fewer
//! entities than it declares, and the game is sent that many blank ones:
//! "Server disconnected", or `svc_bad` under `dem_forcehltv 1`.
//! `solifotw-greetz1` stops at 5:35:53 this way.
//!
//! ## The fix: the table leads to the packets the server had
//!
//! `Server::ProcessMessage(seqNr)` reads one packet's messages, then stores
//! what it built (`World::AddFrame(&this->m_Frame)`). Two detours per build:
//!
//! - On its store of `seqNr`, before the messages are read, [`before_packet`]
//!   makes every name 64 or more packets back lead to the packet the server
//!   really used, or to the newest recorded one before it when that one was
//!   lost (`analysis::server_frames::PacketHistory`). Both lookups then find
//!   the right one, unchanged.
//! - Just before `AddFrame`, [`before_add_frame`] lowers the entity count to
//!   the entities the packet holds when it ends in blank ones, and the demo
//!   plays on. That happens when an entity entered in a lost packet and hasn't
//!   changed since: neither the update nor the packet standing in has it, and
//!   it is missing until an update lists it. (One that did change is listed,
//!   and built from only the fields that changed, as in the stock game: it can
//!   show in the wrong place for a moment.)
//!
//! The first stub (the second pushes `this->m_Frame` in place of the first
//! two arguments, with `mov ecx, [esi+0x140]` as its stolen bytes):
//!
//! ```asm
//!         mov  [esi+0x18d4], <seq>    ; the stolen bytes: this->m_Frame.seqnr
//!         pushfd                      ; the je after the span reads a cmp before it
//!         pushad
//!         push <seq>
//!         lea  eax, [esi+<table>]     ; this->m_SeqNrMap
//!         push eax
//!         lea  eax, [esi+<is_hltv>]   ; this->m_IsHLTV
//!         push eax
//!         mov  eax, before_packet
//!         call eax                    ; cdecl
//!         add  esp, 12
//!         popad
//!         popfd
//!         jmp  dword ptr [RESUME]     ; the je
//! ```
//!
//! An HLTV demo (`m_IsHLTV`, set by its `svc_hltv`) is left alone: the proxy
//! that wrote it finds the packet it builds on by its whole number, and sends
//! a full update when it no longer has it, so its names are always right. A
//! POV demo under `dem_forcehltv 1` isn't one, and is fixed too.
//!
//! It is on by default, like `demo_directory_reset`: a recorded packet less
//! than 64 back is found under its own name, and a count that is met stays as
//! it is, so a recording without such a stall plays as before. Two kinds of
//! file differ without one: a damaged demo with a packet short of entities
//! plays on where it stopped, and in Studio's repaired copies the frames that
//! fill a hole (`analysis::repair`), whose client data names one packet for the
//! whole hole, build it on the packet the game's own ring of 64 would.
//! `GOLDSRC_HOOKS_DEMO_OLD_UPDATES=0` turns it off for a session.
//!
//! ## When it installs
//!
//! `Core.dll` loads at the first `viewdemo`; [`poll`] looks it up each frame,
//! as `fast_load` does. The demo's packets are read over the frames that
//! follow, so the patch is in long before the first 64.
//!
//! ## Every engine build
//!
//! The pre-Anniversary (281 KB) and 25th Anniversary (192 KB) `Core.dll` are
//! different compiles with different layouts: the entity buffer before the
//! table holds 256 entities in one and 1024 in the other. So each build
//! carries its own offsets, and [`install_at`] patches only when the same
//! function also uses both of them, and holds the `AddFrame` call, after the
//! first site. The 2017 build (7561) gets the patch only if it passes the same
//! checks. `tools/verify_demo_old_updates_offsets.py` checks the sites, the
//! stubs' registers and every offset against a real `Core.dll`.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use analysis::server_frames::{FrameTable, PacketHistory};

/// The x86 register numbers a build may keep `seqNr` in.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Reg {
    Ebx = 3,
    Ebp = 5,
}

/// One `Core.dll` build's `Server::ProcessMessage`.
struct Build {
    name: &'static str,
    /// The state test, the load of `seqNr`, its store and the first read of
    /// the packet. Unique in that build's `Core.dll`, and matching nothing in
    /// the other's.
    pattern: &'static str,
    /// Where the stolen bytes start within `pattern`.
    site: usize,
    /// `mov [esi+0x18d4], <sequence>`.
    stolen: [u8; STOLEN_LEN],
    /// The register holding `seqNr`; `esi` holds the server in both builds.
    sequence: Reg,
    /// `m_SeqNrMap`'s offset in the server.
    table: u32,
    /// `m_IsHLTV`'s offset in the server.
    is_hltv: u32,
}

/// `mov [reg+disp32], reg` is six bytes.
const STOLEN_LEN: usize = 6;
const _: () = assert!(STOLEN_LEN >= 5, "a jmp rel32 needs 5 bytes");

/// How far past the site `ProcessMessage` tests `m_IsHLTV`, calls `AddFrame`
/// and stores the packet's number in the table: within `0x1f9` bytes in both
/// builds.
const FUNCTION_REST: usize = 0x200;

/// `this->m_World->AddFrame(&this->m_Frame)`, the same bytes in both builds:
/// `mov ecx, [esi+0x140]; lea eax, [esi+0x18d0]; push eax; mov edx, [ecx];
/// call [edx+0x114]`. The second detour takes the first instruction.
const ADD_FRAME: [u8; 21] = [
    0x8b, 0x8e, 0x40, 0x01, 0x00, 0x00, 0x8d, 0x86, 0xd0, 0x18, 0x00, 0x00, 0x50, 0x8b, 0x11, 0xff,
    0x92, 0x14, 0x01, 0x00, 0x00,
];

/// `m_Frame`'s offset in the server, in both builds.
const FRAME: u32 = 0x18d0;

/// The builds the fix knows, tried in order.
const BUILDS: [Build; 2] = [
    Build {
        name: "pre-Anniversary",
        // mov eax, [esi+0x1794]; mov ebp, [esp+0xc]; cmp eax, 2; push edi;
        // the store; je; mov ecx, [esi+0x16dc4]; mov al, [ecx+4];
        // test al, al; jne
        pattern: "8B 86 94 17 00 00 8B 6C 24 0C 83 F8 02 57 \
                  89 AE D4 18 00 00 0F 84 ?? ?? ?? ?? \
                  8B 8E C4 6D 01 00 8A 41 04 84 C0 75",
        site: 14,
        stolen: [0x89, 0xae, 0xd4, 0x18, 0x00, 0x00],
        sequence: Reg::Ebp,
        table: 0x17d34,
        is_hltv: 0x16dd8,
    },
    Build {
        name: "25th Anniversary",
        // cmp [esi+0x1794], 2; push ebx; mov ebx, [ebp+8]; push edi;
        // the store; je; mov ecx, [esi+0x569c4]; cmp [ecx+4], 0; jne
        pattern: "83 BE 94 17 00 00 02 53 8B 5D 08 57 \
                  89 9E D4 18 00 00 0F 84 ?? ?? ?? ?? \
                  8B 8E C4 69 05 00 80 79 04 00 75",
        site: 12,
        stolen: [0x89, 0x9e, 0xd4, 0x18, 0x00, 0x00],
        sequence: Reg::Ebx,
        table: 0x57934,
        is_hltv: 0x569d8,
    },
];

/// Whether to install at all -- `GOLDSRC_HOOKS_DEMO_OLD_UPDATES=0` turns it
/// off.
pub static ENABLED: AtomicBool = AtomicBool::new(true);

/// Where the first stub jumps back to: the instruction after the store.
static RESUME: AtomicUsize = AtomicUsize::new(0);
/// Where the second stub jumps back to: the `lea` of `m_Frame`.
static RESUME_ADD_FRAME: AtomicUsize = AtomicUsize::new(0);
/// The `Core.dll` the patch is in, and where its jump is; 0 when it isn't.
static PATCHED_BASE: AtomicUsize = AtomicUsize::new(0);
static PATCHED_AT: AtomicUsize = AtomicUsize::new(0);
/// The `Core.dll` the last failed install was on, so a failure is logged once.
static FAILED_BASE: AtomicUsize = AtomicUsize::new(0);
/// Set once the "off" line is logged.
static REPORTED_OFF: AtomicBool = AtomicBool::new(false);
static BUILD_NAME: Mutex<&str> = Mutex::new("");
/// The packets `Core.dll` has read of the demo being loaded.
static HISTORY: Mutex<Option<PacketHistory>> = Mutex::new(None);
/// How many packets had their entity count lowered, for `ds_debug_status`.
static SHORTENED: AtomicU32 = AtomicU32::new(0);

type BeforePacket = unsafe extern "C" fn(*const u8, *mut FrameTable, u32);
type BeforeAddFrame = unsafe extern "C" fn(*const u8, *mut Frame);

/// The start of `m_Frame`, the packet `Core.dll` is building (`frame_t`).
#[repr(C)]
struct Frame {
    _time: f32,
    _sequence: u32,
    _delta: u32,
    entities: *const Entity,
    entities_size: u32,
    entity_count: u32,
}

/// One entity of a packet being built (`entity_state_t`).
#[repr(C)]
#[derive(Clone, Copy)]
struct Entity {
    _type: u32,
    /// 0 for a blank one: the buffer is cleared for the declared count, and
    /// filled from the start.
    number: u32,
    _rest: [u8; 0x14c],
}

const _: () = assert!(size_of::<Entity>() == 0x154);
#[cfg(target_arch = "x86")]
const _: () = assert!(
    std::mem::offset_of!(Frame, entities) == 0xc
        && std::mem::offset_of!(Frame, entities_size) == 0x10
        && std::mem::offset_of!(Frame, entity_count) == 0x14
);

/// Called by the first stub before `Core.dll` reads the packet `sequence`, on
/// the engine's thread: about 200 table writes a packet.
///
/// Safety: only the stub calls it, with the addresses of the server's
/// `m_IsHLTV` and `m_SeqNrMap`, which outlive the call and which no other
/// thread touches.
unsafe extern "C" fn before_packet(is_hltv: *const u8, table: *mut FrameTable, sequence: u32) {
    let mut history = HISTORY.lock().unwrap_or_else(PoisonError::into_inner);
    // Safety: see above; the table is 256 aligned dwords.
    unsafe {
        if *is_hltv == 0 {
            history
                .get_or_insert_default()
                .repoint(&mut *table, sequence);
        } else {
            *history = None;
        }
    }
}

/// Called by the second stub before `Core.dll` stores the packet it built, on
/// the engine's thread: one entity read unless the packet is short.
///
/// Safety: only the stub calls it, with the addresses of the server's
/// `m_IsHLTV` and `m_Frame`; the frame's entities are its own buffer, which
/// holds the declared count.
unsafe extern "C" fn before_add_frame(is_hltv: *const u8, frame: *mut Frame) {
    // Safety: see above.
    unsafe {
        let frame = &mut *frame;
        if *is_hltv != 0 || frame.entities.is_null() {
            return;
        }
        let declared = frame.entity_count as usize;
        let mut held = declared;
        while held > 0 && (*frame.entities.add(held - 1)).number == 0 {
            held -= 1;
        }
        // Nothing but blanks: the packet it was built on isn't in the demo,
        // and it is left as `Core.dll` builds it.
        if held > 0 && held < declared {
            frame.entity_count = held as u32;
            frame.entities_size = (held * size_of::<Entity>()) as u32;
            SHORTENED.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// What a stub hands its callback, pushed in the order given (last argument
/// first).
#[derive(Clone, Copy)]
enum Push {
    Register(Reg),
    /// The address of the server's field at this offset.
    ServerField(u32),
}

/// A stub, hand-assembled; see the module doc for the listing.
fn stub(stolen: &[u8], pushes: &[Push], callback: usize, resume_slot: usize) -> Vec<u8> {
    let mut code = stolen.to_vec();
    code.extend_from_slice(&[0x9c, 0x60]); // pushfd; pushad
    for push in pushes {
        match *push {
            Push::Register(register) => code.push(0x50 | register as u8),
            Push::ServerField(offset) => {
                code.extend_from_slice(&[0x8d, 0x86]); // lea eax, [esi+disp32]
                code.extend_from_slice(&offset.to_le_bytes());
                code.push(0x50); // push eax
            }
        }
    }
    code.push(0xb8); // mov eax, imm32
    code.extend_from_slice(&(callback as u32).to_le_bytes());
    code.extend_from_slice(&[0xff, 0xd0]); // call eax
    code.extend_from_slice(&[0x83, 0xc4, 4 * pushes.len() as u8]); // add esp, n
    code.extend_from_slice(&[0x61, 0x9d]); // popad; popfd
    code.extend_from_slice(&[0xff, 0x25]); // jmp dword ptr [abs32]
    code.extend_from_slice(&(resume_slot as u32).to_le_bytes());
    code
}

/// The stub on `build`'s store of `seqNr`.
fn packet_stub(build: &Build, callback: usize, resume_slot: usize) -> Vec<u8> {
    let pushes = [
        Push::Register(build.sequence),
        Push::ServerField(build.table),
        Push::ServerField(build.is_hltv),
    ];
    stub(&build.stolen, &pushes, callback, resume_slot)
}

/// The stub on `build`'s `AddFrame` call.
fn add_frame_stub(build: &Build, callback: usize, resume_slot: usize) -> Vec<u8> {
    let pushes = [Push::ServerField(FRAME), Push::ServerField(build.is_hltv)];
    stub(&ADD_FRAME[..STOLEN_LEN], &pushes, callback, resume_slot)
}

/// Where in `code` the `AddFrame` call starts, when it holds exactly one.
fn find_add_frame(code: &[u8]) -> Option<usize> {
    let mut found = code
        .windows(ADD_FRAME.len())
        .enumerate()
        .filter(|(_, bytes)| *bytes == ADD_FRAME)
        .map(|(at, _)| at);
    found.next().filter(|_| found.next().is_none())
}

/// Whether `code` holds `offset` as an operand's displacement.
fn uses_offset(code: &[u8], offset: u32) -> bool {
    code.windows(4).any(|bytes| bytes == offset.to_le_bytes())
}

/// Finds `ProcessMessage` with the first of [`BUILDS`] whose signature
/// matches, checks the layout, and patches it. Returns the build's name, the
/// patched address and the stub's.
fn install_at(base: usize) -> Result<(&'static str, usize, usize), String> {
    let mut misses = Vec::new();
    for build in &BUILDS {
        // Safety: `base` is a module handle the loader gave us.
        let found = match unsafe { crate::scan::find_unique(base, build.pattern) } {
            Ok(found) => found,
            Err(why) => {
                misses.push(format!("{} signature: {why}", build.name));
                continue;
            }
        };
        let target = found + build.site;
        // Safety: inside the match, which is longer than site + stolen, and
        // the function goes on past `FUNCTION_REST` in the builds it matches.
        let (present, rest) = unsafe {
            (
                std::slice::from_raw_parts(target as *const u8, STOLEN_LEN),
                std::slice::from_raw_parts(target as *const u8, FUNCTION_REST),
            )
        };
        if present != build.stolen {
            return Err(format!(
                "expected {:02x?} at +{:#x}, found {present:02x?}",
                build.stolen,
                target - base
            ));
        }
        for (what, offset) in [("packet table", build.table), ("HLTV flag", build.is_hltv)] {
            if !uses_offset(rest, offset) {
                return Err(format!(
                    "ProcessMessage at +{:#x} has no {what} at {offset:#x}",
                    target - base
                ));
            }
        }
        let Some(add_frame) = find_add_frame(rest) else {
            return Err(format!(
                "ProcessMessage at +{:#x} has no AddFrame call",
                target - base
            ));
        };
        let add_frame = target + add_frame;
        RESUME.store(target + STOLEN_LEN, Ordering::Release);
        RESUME_ADD_FRAME.store(add_frame + STOLEN_LEN, Ordering::Release);
        let packet = packet_stub(
            build,
            before_packet as BeforePacket as usize,
            RESUME.as_ptr() as usize,
        );
        let count = add_frame_stub(
            build,
            before_add_frame as BeforeAddFrame as usize,
            RESUME_ADD_FRAME.as_ptr() as usize,
        );
        // Safety: both spans were checked byte for byte above, and nothing
        // branches into them -- checked by
        // tools/verify_demo_old_updates_offsets.py. The count's goes first:
        // alone, it only touches packets that would stop the demo.
        let detour = unsafe {
            crate::detour::install(add_frame, STOLEN_LEN, &count)?;
            crate::detour::install(target, STOLEN_LEN, &packet)
        }
        .map_err(|why| format!("{why} (packets short of entities are still completed)"))?;
        // Never undone (see `detour::Detour`): a `Core.dll` unloaded under it
        // takes the jump with it, and the stub page stays, unreachable.
        return Ok((build.name, target, detour.stub_address()));
    }
    Err(misses.join("; "))
}

#[cfg(target_arch = "x86")]
fn core_dll() -> usize {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleA;
    // Safety: a plain lookup of a loaded module by name.
    unsafe { GetModuleHandleA(c"Core.dll".as_ptr() as *const u8) as usize }
}

#[cfg(not(target_arch = "x86"))]
fn core_dll() -> usize {
    0
}

/// Installs the patch when `Core.dll` is loaded and doesn't have it. Runs
/// every frame from `commands::poll`: a module lookup, and a one-byte read
/// once the patch is in.
pub fn poll() {
    if !ENABLED.load(Ordering::Relaxed) {
        if !REPORTED_OFF.swap(true, Ordering::Relaxed) {
            unsafe {
                crate::debug::report(
                    "demo_old_updates: off (GOLDSRC_HOOKS_DEMO_OLD_UPDATES=0) -- viewdemo can stop where the recorder's connection stalled (#2297)",
                )
            };
        }
        return;
    }
    let base = core_dll();
    if base == 0 {
        PATCHED_BASE.store(0, Ordering::Relaxed);
        return;
    }
    if PATCHED_BASE.load(Ordering::Relaxed) == base {
        let at = PATCHED_AT.load(Ordering::Relaxed);
        // Safety: `at` is inside the module just found loaded at `base`.
        if unsafe { *(at as *const u8) } == 0xe9 {
            return;
        }
    }
    if FAILED_BASE.load(Ordering::Relaxed) == base {
        return;
    }
    match install_at(base) {
        Ok((build, at, stub)) => {
            PATCHED_BASE.store(base, Ordering::Relaxed);
            PATCHED_AT.store(at, Ordering::Relaxed);
            if let Ok(mut name) = BUILD_NAME.lock() {
                *name = build;
            }
            unsafe {
                crate::debug::report(&format!(
                    "demo_old_updates: installed ({build} Core.dll, Server::ProcessMessage at +{:#x}, stub {stub:#x}) (#2297)",
                    at - base
                ))
            };
        }
        Err(why) => {
            FAILED_BASE.store(base, Ordering::Relaxed);
            unsafe {
                crate::debug::report(&format!(
                    "demo_old_updates: not installed -- {why}; viewdemo can stop where the recorder's connection stalled (#2297)"
                ))
            };
        }
    }
}

/// The `ds_debug_status` line, or `None` while `Core.dll` isn't patched.
pub fn status_line() -> Option<String> {
    if PATCHED_BASE.load(Ordering::Relaxed) == 0 {
        return None;
    }
    let build = BUILD_NAME.lock().map(|name| *name).unwrap_or_default();
    let shortened = SHORTENED.load(Ordering::Relaxed);
    Some(format!(
        "demo old updates: on ({build} Core.dll), viewdemo plays through a recorder's connection stall; packets short of entities: {shortened}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stub_assembles_to_what_the_module_doc_claims() {
        #[rustfmt::skip]
        let pre = vec![
            0x89, 0xae, 0xd4, 0x18, 0x00, 0x00, // mov  [esi+0x18d4], ebp
            0x9c, 0x60,                         // pushfd; pushad
            0x55,                               // push ebp
            0x8d, 0x86, 0x34, 0x7d, 0x01, 0x00, // lea  eax, [esi+0x17d34]
            0x50,                               // push eax
            0x8d, 0x86, 0xd8, 0x6d, 0x01, 0x00, // lea  eax, [esi+0x16dd8]
            0x50,                               // push eax
            0xb8, 0x44, 0x33, 0x22, 0x11,       // mov  eax, before_packet
            0xff, 0xd0,                         // call eax
            0x83, 0xc4, 0x0c,                   // add  esp, 12
            0x61, 0x9d,                         // popad; popfd
            0xff, 0x25, 0x88, 0x77, 0x66, 0x55, // jmp  dword [RESUME]
        ];
        assert_eq!(packet_stub(&BUILDS[0], 0x1122_3344, 0x5566_7788), pre);
        let post = packet_stub(&BUILDS[1], 0x1122_3344, 0x5566_7788);
        assert_eq!(post.len(), pre.len());
        assert_eq!(post[..STOLEN_LEN], BUILDS[1].stolen);
        assert_eq!(post[8], 0x53, "push ebx");
        assert_eq!(post[11..15], 0x57934_u32.to_le_bytes());
        assert_eq!(post[18..22], 0x569d8_u32.to_le_bytes());
        assert_eq!(post[22..], pre[22..]);

        #[rustfmt::skip]
        let add_frame = vec![
            0x8b, 0x8e, 0x40, 0x01, 0x00, 0x00, // mov  ecx, [esi+0x140]
            0x9c, 0x60,                         // pushfd; pushad
            0x8d, 0x86, 0xd0, 0x18, 0x00, 0x00, // lea  eax, [esi+0x18d0]
            0x50,                               // push eax
            0x8d, 0x86, 0xd8, 0x6d, 0x01, 0x00, // lea  eax, [esi+0x16dd8]
            0x50,                               // push eax
            0xb8, 0x44, 0x33, 0x22, 0x11,       // mov  eax, before_add_frame
            0xff, 0xd0,                         // call eax
            0x83, 0xc4, 0x08,                   // add  esp, 8
            0x61, 0x9d,                         // popad; popfd
            0xff, 0x25, 0x88, 0x77, 0x66, 0x55, // jmp  dword [RESUME_ADD_FRAME]
        ];
        assert_eq!(
            add_frame_stub(&BUILDS[0], 0x1122_3344, 0x5566_7788),
            add_frame
        );
    }

    /// Runs each stub the way the game would and looks at what the callback
    /// got and what the game gets back.
    #[cfg(target_arch = "x86")]
    #[test]
    fn the_stubs_run_and_give_everything_back() {
        use windows_sys::Win32::System::Memory::{
            MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc,
        };
        static GOT: [AtomicUsize; 3] = [const { AtomicUsize::new(0) }; 3];
        unsafe extern "C" fn three(a: usize, b: usize, c: usize) {
            for (got, value) in GOT.iter().zip([a, b, c]) {
                got.store(value, Ordering::Relaxed);
            }
        }
        unsafe extern "C" fn two(a: usize, b: usize) {
            unsafe { three(a, b, 0) }
        }
        let got = || GOT.each_ref().map(|g| g.load(Ordering::Relaxed));
        /// A runnable copy of `code`, never freed.
        fn runnable(code: &[u8]) -> usize {
            // Safety: a fresh page of our own, longer than any code here.
            unsafe {
                let page = VirtualAlloc(
                    std::ptr::null(),
                    4096,
                    MEM_COMMIT | MEM_RESERVE,
                    PAGE_EXECUTE_READWRITE,
                ) as *mut u8;
                assert!(!page.is_null() && code.len() < 4096);
                std::ptr::copy_nonoverlapping(code.as_ptr(), page, code.len());
                page as usize
            }
        }
        /// The registers a run left: eax, esi (the server), ebx, ecx, edx, edi,
        /// ebp, and whether the zero flag was set. `esp` is checked by getting
        /// back at all.
        fn run(stub: usize, server: usize, zero: bool) -> [u32; 8] {
            let resume = RETURN.load(Ordering::Relaxed);
            assert_ne!(resume, 0);
            let mut out = [0u32; 8];
            // cmp al, 1; then the registers; then the stub, whose last jump
            // lands on `ret`.
            // Safety: the stub ends at a `ret`, and every register it or the
            // code around it changes is saved here.
            unsafe {
                std::arch::asm!(
                    "pushad",
                    "push edi",
                    "mov esi, ecx",
                    "mov ebx, 0x1111",
                    "mov ecx, 0x2222",
                    "mov ebp, 0x4444",
                    "mov edi, 0x5555",
                    "push edx",
                    "mov edx, 0x3333",
                    "cmp al, 1",
                    "call dword ptr [esp]",
                    "pushfd",
                    "push ebp",
                    "push edi",
                    "push edx",
                    "push ecx",
                    "push ebx",
                    "push esi",
                    "push eax",
                    "mov esi, esp",
                    "mov edi, [esp+36]",
                    "mov ecx, 8",
                    "cld",
                    "rep movsd",
                    "add esp, 40",
                    "popad",
                    in("eax") u32::from(zero),
                    in("ecx") server,
                    in("edx") stub,
                    in("edi") out.as_mut_ptr(),
                );
            }
            out[7] = (out[7] >> 6) & 1;
            out
        }
        static RETURN: AtomicUsize = AtomicUsize::new(0);
        RETURN.store(runnable(&[0xc3]), Ordering::Relaxed);

        for build in &BUILDS {
            let mut server = vec![0u32; 0x5_8000 / 4];
            let at = server.as_mut_ptr() as usize;
            let resume = RETURN.as_ptr() as usize;
            let packet = runnable(&packet_stub(build, three as *const () as usize, resume));
            let add_frame = runnable(&add_frame_stub(build, two as *const () as usize, resume));
            let table = at + build.table as usize;
            let is_hltv = at + build.is_hltv as usize;
            let sequence = match build.sequence {
                Reg::Ebx => 0x1111,
                Reg::Ebp => 0x4444,
            };
            for zero in [false, true] {
                let after = run(packet, at, zero);
                let name = build.name;
                let zero = u32::from(zero);
                let server_at = at as u32;
                assert_eq!(got(), [is_hltv, table, sequence], "{name}");
                assert_eq!(
                    after,
                    [
                        zero, server_at, 0x1111, 0x2222, 0x3333, 0x5555, 0x4444, zero
                    ],
                    "{name}"
                );
                // Safety: ours; read through a pointer because the stub wrote
                // it behind the compiler's back.
                let stored = unsafe { server.as_ptr().add(0x18d4 / 4).read_volatile() };
                assert_eq!(stored, sequence as u32, "{name}");

                server[0x140 / 4] = 0x7777;
                std::hint::black_box(&mut server);
                let after = run(add_frame, at, zero != 0);
                assert_eq!(got(), [is_hltv, at + FRAME as usize, 0], "{name}");
                assert_eq!(
                    after,
                    [
                        zero, server_at, 0x1111, 0x7777, 0x3333, 0x5555, 0x4444, zero
                    ],
                    "{name}"
                );
            }
        }
    }

    #[test]
    fn the_add_frame_call_must_be_there_once() {
        let mut code = vec![0x90; 60];
        assert_eq!(find_add_frame(&code), None);
        code[7..28].copy_from_slice(&ADD_FRAME);
        assert_eq!(find_add_frame(&code), Some(7));
        code[30..51].copy_from_slice(&ADD_FRAME);
        assert_eq!(find_add_frame(&code), None);
        assert_eq!(ADD_FRAME[8..12], FRAME.to_le_bytes());
    }

    /// Entities 1 to 3 and two blank ones, as an update that lost two leaves
    /// the buffer.
    #[test]
    fn a_packet_that_ends_in_blank_entities_is_stored_without_them() {
        let entity = |number| Entity {
            _type: 1,
            number,
            _rest: [0; 0x14c],
        };
        let count = |numbers: &[u32], is_hltv: u8| {
            let entities: Vec<Entity> = numbers.iter().copied().map(entity).collect();
            let mut frame = Frame {
                _time: 0.0,
                _sequence: 0,
                _delta: 0,
                entities: entities.as_ptr(),
                entities_size: (entities.len() * 0x154) as u32,
                entity_count: entities.len() as u32,
            };
            // Safety: both are ours for the whole call.
            unsafe { before_add_frame(&is_hltv, &mut frame) };
            assert_eq!(frame.entities_size, frame.entity_count * 0x154);
            frame.entity_count
        };
        assert_eq!(count(&[1, 2, 3, 0, 0], 0), 3);
        assert_eq!(count(&[1, 2, 3], 0), 3);
        assert_eq!(count(&[1, 2, 3, 0, 0], 1), 5, "an HLTV demo");
        assert_eq!(count(&[0, 0], 0), 2, "nothing to keep");
        assert_eq!(count(&[], 0), 0);
    }

    #[test]
    fn each_build_steals_what_its_pattern_holds() {
        for build in &BUILDS {
            let bytes: Vec<Option<u8>> = build
                .pattern
                .split_whitespace()
                .map(|t| u8::from_str_radix(t, 16).ok())
                .collect();
            let stolen: Vec<Option<u8>> = build.stolen.iter().copied().map(Some).collect();
            assert_eq!(
                &bytes[build.site..build.site + STOLEN_LEN],
                &stolen[..],
                "{}",
                build.name
            );
            assert!(crate::scan::Pattern::parse(build.pattern).is_ok());
        }
    }

    /// The store names the register the stub pushes: `mov [esi+disp32], reg`.
    #[test]
    fn the_stolen_store_is_of_the_sequence_the_stub_pushes() {
        for build in &BUILDS {
            assert_eq!(build.stolen[0], 0x89, "mov: {}", build.name);
            let modrm = build.stolen[1];
            assert_eq!(modrm >> 6, 0b10, "disp32: {}", build.name);
            assert_eq!((modrm >> 3) & 7, build.sequence as u8, "{}", build.name);
            assert_eq!(modrm & 7, 6, "esi: {}", build.name);
        }
    }

    #[test]
    fn a_layout_the_function_does_not_use_is_refused() {
        // mov [esi+ecx*4+0x17d34], eax
        let code = [0x90, 0x89, 0x84, 0x8e, 0x34, 0x7d, 0x01, 0x00];
        assert!(uses_offset(&code, 0x17d34));
        assert!(!uses_offset(&code, 0x17d38));
        assert!(!uses_offset(&code[..7], 0x17d34));
    }

    /// Packets 1 to 80 read, then 81 naming 15 (66 back): its slot has held
    /// 79 since.
    #[test]
    fn the_callback_repoints_a_pov_demo_and_leaves_an_hltv_demo() {
        let mut read: FrameTable = [0; 256];
        for packet in 1..=80 {
            read[packet as usize] = packet;
        }
        let after = |is_hltv: u8| {
            let mut table = [0; 256];
            for packet in 1..=80 {
                // Safety: both are ours for the whole call.
                unsafe { before_packet(&is_hltv, &mut table, packet) };
                table[packet as usize] = packet;
            }
            // Safety: as above.
            unsafe { before_packet(&is_hltv, &mut table, 81) };
            table
        };
        assert_eq!(after(1), read);
        let repointed = after(0);
        assert_eq!(repointed[15], 79);
        assert_eq!(repointed[18..=80], read[18..=80]);
        assert_eq!(after(1), read, "an HLTV demo after a POV one");
    }
}
