//! Stops DoD 1.3's client crashing on a map model that isn't loaded (issue
//! #1495).
//!
//! ## The bug
//!
//! DoD draws a map's own models (`env_model`s: sandbags, barrels, banisters)
//! itself, in a loop inside `CStudioModelRenderer::StudioDrawModel`
//! (`client.dll+0x4a3e0`; `env_models` has how they get there). Which models
//! are placed comes from the player's copy of the map; which are loaded comes
//! from the demo, whose server named every model it used. When one of the
//! map's isn't loaded, the engine's `Mod_Extradata` returns NULL for it, and
//! the loop reads the model's header without a check:
//!
//! ```text
//! CRASH: access violation (0xc0000005) at client.dll+0x4a3f0 -- reading 0xa8
//! ```
//!
//! Two HLTV demos of early 2004 do that at load on both engine builds: today's
//! `dod_donner` places `models/mapmodels/wood_barrel1.mdl` twice, and neither
//! demo names it: their server ran another build of the map. With the file
//! of a model the demo does name missing, the pre-Anniversary engine
//! refused the demo itself under `playdemo` ("Cannot continue without model"),
//! so the loop was never reached; no other way was tried.
//!
//! ## The fix: leave that model out
//!
//! A detour right after the call. A model with a header is drawn as before.
//! Without one, the stub goes on with the next, by the way the loop itself
//! takes for a model out of sight, once the call's one argument is off the
//! stack. The renderer keeps the last header it had, not the NULL.
//!
//! It is on by default, like `tempent_fix`: it only acts where the game would
//! otherwise end. `GOLDSRC_HOOKS_MAP_MODEL_GUARD=0` turns it off for a session.
//!
//! `client.dll` is byte-identical in both movie installs, so one pattern covers
//! both; `tools/verify_map_model_guard.py` checks it.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use crate::{detour, scan};

/// Whether to install at all -- `GOLDSRC_HOOKS_MAP_MODEL_GUARD=0` turns it off.
pub static ENABLED: AtomicBool = AtomicBool::new(true);

/// The top of the loop, up to the read that crashes:
/// `mov eax, [esi+0x24]; push eax; call [Mod_Extradata];
/// mov [ebp+0x4c], eax; mov ecx, [esi+0x1c]; mov edi, [eax+0xa8]`.
const PATTERN: &str = "8B 46 24 50 FF 15 ?? ?? ?? ?? 89 45 4C 8B 4E 1C 8B B8 A8 00 00 00";
/// The instruction after the call, where the jump goes.
const DETOUR_AT: usize = 0xa;
/// The two `mov`s the jump overwrites: neither is relative nor reads the flags.
const STOLEN: [u8; 6] = [0x89, 0x45, 0x4c, 0x8b, 0x4e, 0x1c];
/// Where the loop goes on with the next model.
const NEXT_AT: usize = 0x110;
/// `add esi, 0xb0; dec ebx; jne <the top>`, at [`NEXT_AT`].
const NEXT: [u8; 13] = [
    0x81, 0xc6, 0xb0, 0x00, 0x00, 0x00, 0x4b, 0x0f, 0x85, 0xe3, 0xfe, 0xff, 0xff,
];
/// `esi` in the loop points this far into a stored model, whose first
/// [`NAME_LEN`] bytes are the model's name.
const NAME_BACK: usize = 0x88;
const NAME_LEN: usize = 64;

/// Where the stub goes for a model with a header, and for one without.
static RESUME: AtomicUsize = AtomicUsize::new(0);
static SKIP_TO: AtomicUsize = AtomicUsize::new(0);
/// How many draws were skipped, and how many [`poll`] has looked at.
static SKIPPED: AtomicU32 = AtomicU32::new(0);
static LOOKED_AT: AtomicU32 = AtomicU32::new(0);
/// `esi` at each skipped model since [`poll`] last looked, by the loop's own
/// count of models left in `ebx`: 1 to 192, where `AddEnvModel` stops.
static MISSING: [AtomicUsize; MAX_MODELS + 1] = [const { AtomicUsize::new(0) }; MAX_MODELS + 1];
const MAX_MODELS: usize = crate::env_models::MAX_MODELS as usize;
/// The `client.dll` base the jump was written into, or 0.
static INSTALLED_BASE: AtomicUsize = AtomicUsize::new(0);
/// See [`detour::Detour`] on why it is never undone.
static DETOUR: Mutex<Option<detour::Detour>> = Mutex::new(None);
/// The models [`poll`] has named since the last level load, and which load
/// that was ([`crate::hud_sprites::hud_generation`]).
static NAMED: Mutex<Vec<String>> = Mutex::new(Vec::new());
static LOAD: AtomicU32 = AtomicU32::new(0);

/// The stub, hand-assembled.
///
/// ```asm
/// test eax, eax
/// jnz  .game
/// mov  [ebx*4 + MISSING], esi
/// lock inc dword ptr [SKIPPED]
/// add  esp, 4                      ; Mod_Extradata's argument
/// jmp  dword ptr [SKIP_TO]
/// .game:
/// <the stolen instructions>
/// jmp  dword ptr [RESUME]
/// ```
fn stub(missing: usize, skipped: usize, skip_to: usize, resume: usize) -> Vec<u8> {
    let absolute = |address: usize| (address as u32).to_le_bytes();
    let mut skip = vec![0x89, 0x34, 0x9d]; // mov [ebx*4 + abs32], esi
    skip.extend_from_slice(&absolute(missing));
    skip.extend_from_slice(&[0xf0, 0xff, 0x05]); // lock inc dword ptr [abs32]
    skip.extend_from_slice(&absolute(skipped));
    skip.extend_from_slice(&[0x83, 0xc4, 0x04]); // add esp, 4
    skip.extend_from_slice(&[0xff, 0x25]); // jmp dword ptr [abs32]
    skip.extend_from_slice(&absolute(skip_to));

    let mut code = vec![0x85, 0xc0, 0x75, skip.len() as u8]; // test eax, eax; jnz
    code.extend_from_slice(&skip);
    code.extend_from_slice(&STOLEN);
    code.extend_from_slice(&[0xff, 0x25]);
    code.extend_from_slice(&absolute(resume));
    code
}

/// Writes the jump into the loop at `top`, once its end is what it should be.
///
/// # Safety
///
/// [`PATTERN`] matched at `top`, in mapped code that [`NEXT_AT`] and the bytes
/// after it are part of.
unsafe fn install_at(top: usize) -> Result<detour::Detour, String> {
    // Safety: as the caller says.
    let end = unsafe { std::slice::from_raw_parts((top + NEXT_AT) as *const u8, NEXT.len()) };
    if end != NEXT {
        return Err(format!(
            "the loop's end is not at +{NEXT_AT:#x} from its top"
        ));
    }
    let target = top + DETOUR_AT;
    RESUME.store(target + STOLEN.len(), Ordering::Release);
    SKIP_TO.store(top + NEXT_AT, Ordering::Release);
    let code = stub(
        MISSING.as_ptr() as usize,
        SKIPPED.as_ptr() as usize,
        SKIP_TO.as_ptr() as usize,
        RESUME.as_ptr() as usize,
    );
    // Safety: the pattern covers the stolen bytes, and nothing branches into
    // them -- checked by tools/verify_map_model_guard.py.
    unsafe { detour::install(target, STOLEN.len(), &code) }
}

/// Finds and patches the loop in the `client.dll` at `base`.
fn install_in(base: usize) -> Result<detour::Detour, String> {
    // Safety: `base` is a module handle the loader gave us.
    let top = unsafe { scan::find_unique(base, PATTERN) }
        .map_err(|why| format!("could not find the loop that draws them -- {why}"))?;
    let size = unsafe { crate::pe::image_size(base as *mut u8) }
        .ok_or("client.dll has no readable PE header")?;
    if top + NEXT_AT + NEXT.len() > base + size {
        return Err("the loop runs past client.dll's end".to_string());
    }
    // Safety: the pattern matched there, and the end was just checked.
    unsafe { install_at(top) }
}

/// Whether the copy of `client.dll` at `base` still has the jump: one loaded
/// again at the same base starts without it.
fn installed(base: usize) -> bool {
    let resume = RESUME.load(Ordering::Acquire);
    // Safety: RESUME was computed against this base, so it is mapped code.
    INSTALLED_BASE.load(Ordering::Acquire) == base
        && unsafe { *((resume - STOLEN.len()) as *const u8) } == 0xe9
}

/// Patches the loaded `client.dll`. Called on the engine thread once it has
/// initialised; a second call against the same copy does nothing.
pub fn install() {
    if !ENABLED.load(Ordering::Relaxed) {
        unsafe {
            crate::debug::report(
                "map_model_guard: off (GOLDSRC_HOOKS_MAP_MODEL_GUARD=0) -- a demo that lacks one of the map's models can crash the game (#1495)",
            )
        };
        return;
    }
    let Some(base) = crate::engine::client_module_base() else {
        unsafe {
            crate::debug::report("map_model_guard: client.dll is not loaded yet; not installed")
        };
        return;
    };
    if installed(base) {
        return;
    }
    // The status line and `poll` must not speak for an earlier copy.
    INSTALLED_BASE.store(0, Ordering::Release);
    forget_map();
    let report = match install_in(base) {
        Ok(detour) => {
            *lock_recover::lock_or_recover(&DETOUR) = Some(detour);
            INSTALLED_BASE.store(base, Ordering::Release);
            "map_model_guard: a map model that isn't loaded is left out instead of crashing the game (#1495)"
                .to_string()
        }
        Err(why) => format!(
            "map_model_guard: not installed -- {why}; a demo that lacks one of the map's models can crash the game (#1495)"
        ),
    };
    unsafe { crate::debug::report(&report) };
}

/// The model's name out of a stored model's first bytes.
fn name_of(stored: &[u8]) -> String {
    let end = stored.iter().position(|b| *b == 0).unwrap_or(stored.len());
    let printable = |b: &u8| (0x20..0x7f).contains(b);
    if end == 0 || !stored[..end].iter().all(printable) {
        return "a model without a readable name".to_string();
    }
    String::from_utf8_lossy(&stored[..end]).into_owned()
}

/// Starts over, so the next demo's models are named again.
fn forget_map() {
    for slot in &MISSING {
        slot.store(0, Ordering::Release);
    }
    lock_recover::lock_or_recover(&NAMED).clear();
}

/// Logs each model that was left out, once for each level load. Runs every
/// frame from `commands::poll`, on the engine's thread as the draws do; a few
/// atomic loads while none is.
pub fn poll() {
    look(crate::hud_sprites::hud_generation());
}

/// [`poll`], during the level load numbered `load`.
fn look(load: u32) {
    if LOAD.load(Ordering::Relaxed) != load {
        LOAD.store(load, Ordering::Relaxed);
        forget_map();
    }
    let skipped = SKIPPED.load(Ordering::Acquire);
    if LOOKED_AT.load(Ordering::Relaxed) == skipped {
        return;
    }
    LOOKED_AT.store(skipped, Ordering::Relaxed);
    let mut named = lock_recover::lock_or_recover(&NAMED);
    for slot in &MISSING {
        let stored = slot.swap(0, Ordering::AcqRel);
        if stored < NAME_BACK {
            continue;
        }
        // Safety: `esi` from a draw since the last frame: it points into the
        // table in client.dll's own data, past the name it steps back to.
        let name = name_of(unsafe {
            std::slice::from_raw_parts((stored - NAME_BACK) as *const u8, NAME_LEN)
        });
        if named.contains(&name) {
            continue;
        }
        unsafe {
            crate::debug::report(&format!(
                "map_model_guard: the map places {name}, but it isn't loaded, as when the demo doesn't name it -- left out instead of crashing the game (#1495)"
            ))
        };
        named.push(name);
    }
}

/// The `ds_debug_status` line, or `None` when it was never installed.
pub fn status_line() -> Option<String> {
    if INSTALLED_BASE.load(Ordering::Relaxed) == 0 {
        return None;
    }
    Some(status_text(
        SKIPPED.load(Ordering::Relaxed),
        &lock_recover::lock_or_recover(&NAMED),
    ))
}

fn status_text(skipped: u32, named: &[String]) -> String {
    let on_this_map = match named {
        [] => String::new(),
        names => format!("; left out since the map loaded: {}", names.join(", ")),
    };
    format!("map model crash guard: on, draws skipped: {skipped}{on_this_map}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stub_assembles_to_what_the_comment_claims() {
        #[rustfmt::skip]
        assert_eq!(
            stub(0x1111_1111, 0x2222_2222, 0x3333_3333, 0x4444_4444),
            vec![
                0x85, 0xc0,                               // test eax, eax
                0x75, 0x17,                               // jnz  .game
                0x89, 0x34, 0x9d, 0x11, 0x11, 0x11, 0x11, // mov  [ebx*4 + MISSING], esi
                0xf0, 0xff, 0x05, 0x22, 0x22, 0x22, 0x22, // lock inc dword [SKIPPED]
                0x83, 0xc4, 0x04,                         // add  esp, 4
                0xff, 0x25, 0x33, 0x33, 0x33, 0x33,       // jmp  dword [SKIP_TO]
                0x89, 0x45, 0x4c, 0x8b, 0x4e, 0x1c,       // .game: the stolen bytes
                0xff, 0x25, 0x44, 0x44, 0x44, 0x44,       // jmp  dword [RESUME]
            ]
        );
    }

    #[test]
    fn the_pattern_holds_the_stolen_bytes_and_the_read_that_crashes() {
        let bytes: Vec<Option<u8>> = PATTERN
            .split_whitespace()
            .map(|t| u8::from_str_radix(t, 16).ok())
            .collect();
        let stolen: Vec<Option<u8>> = STOLEN.iter().copied().map(Some).collect();
        assert_eq!(bytes[DETOUR_AT..DETOUR_AT + STOLEN.len()], stolen);
        assert_eq!(bytes[DETOUR_AT + STOLEN.len()], Some(0x8b));
        assert!(scan::Pattern::parse(PATTERN).is_ok());
        // The loop's own jump back lands on its top.
        let back = i32::from_le_bytes([NEXT[9], NEXT[10], NEXT[11], NEXT[12]]);
        assert_eq!((NEXT_AT + NEXT.len()) as i32 + back, 0);
    }

    #[test]
    fn a_name_is_read_up_to_its_end() {
        let mut stored = [0u8; NAME_LEN];
        stored[..11].copy_from_slice(b"models/a.md");
        assert_eq!(name_of(&stored), "models/a.md");
        assert_eq!(name_of(&[b'a'; NAME_LEN]).len(), NAME_LEN);
        for bad in [[0u8; 4], [b'a', 0xff, 0, 0]] {
            assert_eq!(name_of(&bad), "a model without a readable name");
        }
    }

    #[test]
    fn the_status_line_names_what_is_left_out() {
        assert_eq!(
            status_text(0, &[]),
            "map model crash guard: on, draws skipped: 0"
        );
        assert_eq!(
            status_text(6, &["models/a.mdl".to_string(), "models/b.mdl".to_string()]),
            "map model crash guard: on, draws skipped: 6; left out since the map loaded: models/a.mdl, models/b.mdl"
        );
    }

    /// The game's loop, byte for byte where the guard reads or writes it, run
    /// over three stored models with a stand-in for `Mod_Extradata`.
    #[cfg(target_arch = "x86")]
    #[test]
    fn every_model_without_a_header_is_left_out_and_named() {
        use windows_sys::Win32::System::Memory::{
            MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc,
        };
        static DRAWN: AtomicU32 = AtomicU32::new(0);
        /// A model is its own header here.
        extern "C" fn extradata(model: usize) -> usize {
            model
        }
        let import = Box::leak(Box::new(extradata as *const () as usize));

        // push ebx, esi, edi, ebp; mov esi, [esp+0x14]; mov ebp, [esp+0x18]
        // mov ebx, 3
        let mut code = vec![0x53, 0x56, 0x57, 0x55, 0x8b, 0x74, 0x24, 0x14];
        code.extend_from_slice(&[0x8b, 0x6c, 0x24, 0x18, 0xbb, 3, 0, 0, 0]);
        let top = code.len();
        code.extend_from_slice(&[0x8b, 0x46, 0x24, 0x50, 0xff, 0x15]);
        code.extend_from_slice(&(import as *const usize as u32).to_le_bytes());
        code.extend_from_slice(&STOLEN);
        code.extend_from_slice(&[0x8b, 0xb8, 0xa8, 0, 0, 0]);
        // The draw: inc dword ptr [DRAWN]; add esp, 4
        code.extend_from_slice(&[0xff, 0x05]);
        code.extend_from_slice(&(DRAWN.as_ptr() as u32).to_le_bytes());
        code.extend_from_slice(&[0x83, 0xc4, 0x04]);
        code.resize(top + NEXT_AT, 0x90);
        let without_its_end = code.clone();
        code.extend_from_slice(&NEXT);
        code.extend_from_slice(&[0x5d, 0x5f, 0x5e, 0x5b, 0xc3]);

        let mapped = |code: &[u8]| unsafe {
            let at = VirtualAlloc(
                std::ptr::null(),
                0x1000,
                MEM_COMMIT | MEM_RESERVE,
                PAGE_EXECUTE_READWRITE,
            ) as usize;
            assert_ne!(at, 0);
            std::ptr::copy_nonoverlapping(code.as_ptr(), at as *mut u8, code.len());
            at
        };
        let refused = mapped(&without_its_end);
        // Safety: the page is mapped well past the loop's end.
        assert!(unsafe { install_at(refused + top) }.is_err());
        let written = unsafe { std::slice::from_raw_parts(refused as *const u8, code.len()) };
        assert_eq!(written[..without_its_end.len()], without_its_end);

        let at = mapped(&code);
        // Safety: the loop above, whole.
        let _detour = unsafe { install_at(at + top) }.expect("the loop is the game's");

        let header = [0u8; 0x100];
        let mut table = [0u8; 3 * 0xb0];
        for (index, model) in [header.as_ptr() as u32, 0, header.as_ptr() as u32]
            .iter()
            .enumerate()
        {
            table[index * 0xb0 + 0xac..][..4].copy_from_slice(&model.to_le_bytes());
        }
        table[0xb0..0xb0 + 12].copy_from_slice(b"models/b.mdl");
        table[2 * 0xb0..2 * 0xb0 + 12].copy_from_slice(b"models/c.mdl");
        let mut renderer = [0u8; 0x80];
        let draw: extern "C" fn(usize, usize) = unsafe { std::mem::transmute(at) };
        let first = table.as_ptr() as usize + NAME_BACK;

        look(1);
        draw(first, renderer.as_mut_ptr() as usize);
        assert_eq!(DRAWN.load(Ordering::Relaxed), 2);
        assert_eq!(SKIPPED.load(Ordering::Relaxed), 1);
        look(1);
        assert_eq!(*NAMED.lock().unwrap(), ["models/b.mdl"]);
        // The next frame names nothing new, nor a frame without a skip.
        draw(first, renderer.as_mut_ptr() as usize);
        look(1);
        look(1);
        assert_eq!(*NAMED.lock().unwrap(), ["models/b.mdl"]);
        assert_eq!(LOOKED_AT.load(Ordering::Relaxed), 2);

        // A load since the last skip: what it left is not this demo's.
        draw(first, renderer.as_mut_ptr() as usize);
        look(2);
        assert!(NAMED.lock().unwrap().is_empty());

        // Now two are missing, the last one among them: both are named, and
        // the renderer keeps the header it had.
        table[2 * 0xb0 + 0xac..][..4].fill(0);
        draw(first, renderer.as_mut_ptr() as usize);
        assert_eq!(DRAWN.load(Ordering::Relaxed), 7);
        assert_eq!(SKIPPED.load(Ordering::Relaxed), 5);
        assert_eq!(renderer[0x4c..0x50], (header.as_ptr() as u32).to_le_bytes());
        look(2);
        assert_eq!(*NAMED.lock().unwrap(), ["models/c.mdl", "models/b.mdl"]);

        // The same model placed twice is named once.
        look(3);
        table.copy_within(0xb0..0xb0 + 12, 2 * 0xb0);
        draw(first, renderer.as_mut_ptr() as usize);
        look(3);
        assert_eq!(*NAMED.lock().unwrap(), ["models/b.mdl"]);
    }
}
