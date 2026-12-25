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
//! `Server::ProcessMessage(seqNr)` reads one packet's messages. One detour
//! per build, on its store of `seqNr`, hands the table to
//! [`before_packet`] first, which makes every name 64 or more packets back
//! lead to the packet the server really used
//! (`analysis::server_frames::repoint_old_names`). Both lookups then find the
//! right one, unchanged. The stub:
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
//! that wrote it keeps every packet, so its names are always right. A POV
//! demo under `dem_forcehltv 1` isn't one, and is fixed too.
//!
//! It is on by default, like `demo_directory_reset`: a name less than 64 back
//! keeps its packet, so a recording without such a stall plays exactly as
//! before. `GOLDSRC_HOOKS_DEMO_OLD_UPDATES=0` turns it off for a session.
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
//! function also uses both of them after the site ([`uses_offset`]). The 2017
//! build (7561) gets the patch only if it passes both checks.
//! `tools/verify_demo_old_updates_offsets.py` checks every fact above.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use analysis::server_frames::FrameTable;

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

/// How far past the site `ProcessMessage` tests `m_IsHLTV` and stores the
/// packet's number in the table: within `0x1f9` bytes in both builds.
const FUNCTION_REST: usize = 0x200;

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

/// Where the stub jumps back to: the instruction after the store.
static RESUME: AtomicUsize = AtomicUsize::new(0);
/// The `Core.dll` the patch is in, and where its jump is; 0 when it isn't.
static PATCHED_BASE: AtomicUsize = AtomicUsize::new(0);
static PATCHED_AT: AtomicUsize = AtomicUsize::new(0);
/// The `Core.dll` the last failed install was on, so a failure is logged once.
static FAILED_BASE: AtomicUsize = AtomicUsize::new(0);
/// Set once the "off" line is logged.
static REPORTED_OFF: AtomicBool = AtomicBool::new(false);
static BUILD_NAME: Mutex<&str> = Mutex::new("");

type BeforePacket = unsafe extern "C" fn(*const u8, *mut FrameTable, u32);

/// Called by the stub before `Core.dll` reads the packet `sequence`, on the
/// engine's thread: about 250 table reads a packet.
///
/// Safety: only the stub calls it, with the addresses of the server's
/// `m_IsHLTV` and `m_SeqNrMap`, which outlive the call and which no other
/// thread touches.
unsafe extern "C" fn before_packet(is_hltv: *const u8, table: *mut FrameTable, sequence: u32) {
    // Safety: see above; the table is 256 aligned dwords.
    unsafe {
        if *is_hltv == 0 {
            analysis::server_frames::repoint_old_names(&mut *table, sequence);
        }
    }
}

/// The stub, hand-assembled; see the module doc for the listing.
fn stub(build: &Build, callback: usize, resume_slot: usize) -> Vec<u8> {
    /// `lea eax, [esi+disp32]; push eax`.
    fn push_server_field(code: &mut Vec<u8>, offset: u32) {
        code.extend_from_slice(&[0x8d, 0x86]);
        code.extend_from_slice(&offset.to_le_bytes());
        code.push(0x50);
    }
    let mut code = build.stolen.to_vec();
    code.extend_from_slice(&[0x9c, 0x60]); // pushfd; pushad
    code.push(0x50 | build.sequence as u8); // push <sequence>
    push_server_field(&mut code, build.table);
    push_server_field(&mut code, build.is_hltv);
    code.push(0xb8); // mov eax, imm32
    code.extend_from_slice(&(callback as u32).to_le_bytes());
    code.extend_from_slice(&[0xff, 0xd0]); // call eax
    code.extend_from_slice(&[0x83, 0xc4, 0x0c]); // add esp, 12
    code.extend_from_slice(&[0x61, 0x9d]); // popad; popfd
    code.extend_from_slice(&[0xff, 0x25]); // jmp dword ptr [abs32]
    code.extend_from_slice(&(resume_slot as u32).to_le_bytes());
    code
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
        RESUME.store(target + STOLEN_LEN, Ordering::Release);
        let code = stub(
            build,
            before_packet as BeforePacket as usize,
            RESUME.as_ptr() as usize,
        );
        // Safety: the span was checked byte for byte above, and nothing
        // branches into it -- checked by
        // tools/verify_demo_old_updates_offsets.py.
        let detour = unsafe { crate::detour::install(target, STOLEN_LEN, &code) }?;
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
    Some(format!(
        "demo old updates: on ({build} Core.dll), viewdemo plays through a recorder's connection stall"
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
        assert_eq!(stub(&BUILDS[0], 0x1122_3344, 0x5566_7788), pre);
        let post = stub(&BUILDS[1], 0x1122_3344, 0x5566_7788);
        assert_eq!(post.len(), pre.len());
        assert_eq!(post[..STOLEN_LEN], BUILDS[1].stolen);
        assert_eq!(post[8], 0x53, "push ebx");
        assert_eq!(post[11..15], 0x57934_u32.to_le_bytes());
        assert_eq!(post[18..22], 0x569d8_u32.to_le_bytes());
        assert_eq!(post[22..], pre[22..]);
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
            let mut table = read;
            // Safety: both are ours for the whole call.
            unsafe { before_packet(&is_hltv, &mut table, 81) };
            table
        };
        assert_eq!(after(1), read);
        assert_eq!(after(0)[15], 79);
        assert_eq!(after(0)[18..=80], read[18..=80]);
    }
}
