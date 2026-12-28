//! `ds_map_allow_shaders`: let the 25th Anniversary engine draw the world
//! through its own GLSL shaders while a demo plays.
//!
//! ## What the engine does
//!
//! The 25th Anniversary `hw.dll` can draw world surfaces (the map's brushes;
//! not models, sprites or the HUD) through a GLSL program it compiles from
//! `platform/gl_shaders/vs_world.vert` and `fs_world.frag`. `gl_reloadshaders`
//! recompiles them in place. The pre-Anniversary engine has none of this.
//!
//! Every world-drawing site checks the same three things before using the
//! program (for example at `hw.dll+0x246f8b`): the shaders compiled, the
//! archived client cvar `gl_use_shaders` is non-zero, and `sv_allow_shaders`
//! is non-zero. Only the last one is the problem during a demo:
//!
//! - `sv_allow_shaders` defaults to `"0"` and carries `FCVAR_SPONLY`, so the
//!   console refuses it while connected to anything multiplayer -- which a
//!   playing demo counts as ("Can't set sv_allow_shaders in multiplayer").
//! - The only thing that sets it in a client is the `svc_stufftext` handler
//!   (`hw.dll+0x1aa3e0`): a server built for the 25th Anniversary sends
//!   `allow_shaders <0|1>` on connect, and the handler writes the cvar
//!   directly. Demos recorded on older servers never carry that line.
//! - The disconnect path (`hw.dll+0x1a2ce3`) writes `"0"` back whenever this
//!   process is not hosting a server, and every `playdemo`/`viewdemo` begins
//!   with a disconnect -- so a value set at the menu is gone before the
//!   demo's first frame.
//!
//! ## What this does
//!
//! With `ds_map_allow_shaders 1`, `poll` writes `1.0` into
//! `sv_allow_shaders`' `value` whenever a demo is playing and it reads 0,
//! which catches the reset after every demo load. It finds the cvar through
//! `pfnGetCvarPointer` by name, so no engine address is involved and nothing
//! here is per build; on the pre-Anniversary engine the cvar does not exist
//! and this does nothing.
//!
//! Only `value` is written, because that is the only field the draw code
//! reads. The engine owns the `string` field and frees it on the next real
//! set, so it is left alone -- which means typing `sv_allow_shaders` in the
//! console still prints `"0"` while shaders are on. `ds_debug_status`
//! reports the value that counts.
//!
//! It acts only while `pDemoAPI->IsPlayingback()` is true, so it never
//! overrides a live server's own `allow_shaders 0`. `gl_use_shaders` is not
//! touched: it is archived, so writing it would end up in the user's
//! `config.cfg`. If it is 0, turning this on says so in the console; on the
//! pre-Anniversary engine it says instead that the engine has no world
//! shaders.
//!
//! Default 0, like every other `ds_` switch: nothing changes until it
//! is asked for.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::engine::{self, ClEngineFuncsPartial, CvarSPartial};
use crate::names::console_name;
use crate::plural::counted;
use crate::setting::Cvar;

pub const NAME: &str = console_name!("map_allow_shaders");

/// The engine's own gate. See the module docs.
const ENGINE_CVAR: &std::ffi::CStr = c"sv_allow_shaders";
/// The client-side switch, reported but never written.
const USE_SHADERS_CVAR: &std::ffi::CStr = c"gl_use_shaders";

pub static CVAR: Cvar = Cvar::new();
/// `sv_allow_shaders`, once looked up. Engine cvars live for the whole
/// process, so one lookup is enough.
static TARGET: Cvar = Cvar::new();
static LOOKED_UP: AtomicBool = AtomicBool::new(false);
/// Set when the lookup got a cvar back under another name, so the console
/// does not blame the engine build for it.
static WRONG_NAME: AtomicBool = AtomicBool::new(false);
/// This switch's value as last seen, so a change is logged once.
static WANTED: AtomicBool = AtomicBool::new(false);
/// Set when the engine's 1 is one this module wrote, so turning the switch
/// off puts back only what it changed.
static OURS: AtomicBool = AtomicBool::new(false);
/// How many times the engine's 0 was raised -- roughly once per demo load.
static RAISES: AtomicU32 = AtomicU32::new(0);

/// `sv_allow_shaders`, or `None` on an engine without it. Looks it up once,
/// and checks the name it got back before trusting the pointer.
///
/// Caching a miss is safe however early the first call comes: the engine
/// registers `sv_allow_shaders` in its server init with the other `sv_`
/// cvars (`hw.dll+0x20b4f0` on the 25th Anniversary build), before any frame
/// runs and before a cfg, the launch line or the console can turn
/// `ds_map_allow_shaders` on, and only that turns this lookup on.
fn target(engfuncs: &ClEngineFuncsPartial) -> Option<*mut CvarSPartial> {
    if !LOOKED_UP.swap(true, Ordering::AcqRel) {
        let found = unsafe { (engfuncs.pfn_get_cvar_pointer)(ENGINE_CVAR.as_ptr()) };
        let name_matches = !found.is_null()
            && unsafe { (*found).name_str() }.is_some_and(|n| n == "sv_allow_shaders");
        let report = if name_matches {
            TARGET.set(found);
            "world_shaders: found sv_allow_shaders (25th Anniversary engine)".to_string()
        } else if found.is_null() {
            "world_shaders: this engine has no sv_allow_shaders -- the pre-Anniversary build has no world shaders, so ds_map_allow_shaders does nothing".to_string()
        } else {
            WRONG_NAME.store(true, Ordering::Relaxed);
            "world_shaders: pfnGetCvarPointer returned a cvar with the wrong name -- not touching it".to_string()
        };
        unsafe { crate::debug::report(&report) };
    }
    let ptr = TARGET.ptr();
    (!ptr.is_null()).then_some(ptr)
}

fn use_shaders(engfuncs: &ClEngineFuncsPartial) -> f32 {
    unsafe { (engfuncs.pfn_get_cvar_float)(USE_SHADERS_CVAR.as_ptr()) }
}

/// What the lookup of `sv_allow_shaders` found.
#[derive(Clone, Copy, Debug, PartialEq)]
enum EngineSwitch {
    Found,
    /// No such cvar: the pre-Anniversary engine.
    Absent,
    /// A cvar came back under another name and is left alone.
    WrongName,
}

fn engine_switch(engfuncs: &ClEngineFuncsPartial) -> EngineSwitch {
    if target(engfuncs).is_some() {
        EngineSwitch::Found
    } else if WRONG_NAME.load(Ordering::Relaxed) {
        EngineSwitch::WrongName
    } else {
        EngineSwitch::Absent
    }
}

/// What turning the switch on says in the console.
#[derive(Debug, PartialEq, Eq)]
enum Note {
    /// The setting does nothing on this engine: a setting the hook couldn't
    /// apply, so a notice, tagged `[DoD Studio]`, even when a cfg set it.
    Notice(String),
    /// The setting's value needs another cvar: a reply to the change.
    Reply(String),
}

/// The console line for turning the switch on, or `None` when nothing stands
/// in the way. The engine check comes first: the pre-Anniversary engine has
/// no world shaders at all, so telling its user to set `gl_use_shaders 1`
/// would send them after a cvar that changes nothing there.
fn turned_on_note(engine: EngineSwitch, use_shaders: f32) -> Option<Note> {
    match engine {
        EngineSwitch::Absent => Some(Note::Notice(format!(
            "{NAME} does nothing on the pre-Anniversary engine, which has no world shaders -- play the demo in the 25th Anniversary version of the game to use them\n"
        ))),
        EngineSwitch::WrongName => Some(Note::Notice(format!(
            "{NAME} does nothing: could not find the engine's shader switch\n"
        ))),
        EngineSwitch::Found if use_shaders == 0.0 => Some(Note::Reply(format!(
            "{NAME}: gl_use_shaders is 0, so the world still won't use shaders -- set gl_use_shaders 1 as well\n"
        ))),
        EngineSwitch::Found => None,
    }
}

/// Called every frame from `commands::poll`.
pub fn poll() {
    let Some(wanted) = CVAR.try_on() else {
        return;
    };
    let Some(engfuncs) = engine::engfuncs() else {
        return;
    };

    if wanted != WANTED.swap(wanted, Ordering::Relaxed) {
        unsafe {
            crate::debug::report(&format!(
                "world_shaders: {NAME} = {}",
                if wanted { "1" } else { "0" }
            ))
        };
        if wanted {
            match turned_on_note(engine_switch(engfuncs), use_shaders(engfuncs)) {
                Some(Note::Notice(line)) => crate::commands::console_notice(&line),
                Some(Note::Reply(line)) => crate::commands::console_print(&line),
                None => {}
            }
        }
    }

    if !wanted {
        if OURS.swap(false, Ordering::Relaxed)
            && let Some(t) = target(engfuncs)
            && unsafe { (*t).value } == 1.0
        {
            unsafe { (*t).value = 0.0 };
        }
        return;
    }

    // Never override a live server's own answer.
    if !engine::playing_demo() {
        return;
    }
    let Some(t) = target(engfuncs) else {
        return;
    };
    if unsafe { (*t).value } == 0.0 {
        unsafe { (*t).value = 1.0 };
        OURS.store(true, Ordering::Relaxed);
        let n = RAISES.fetch_add(1, Ordering::Relaxed) + 1;
        unsafe {
            crate::debug::report(&format!(
                "world_shaders: sv_allow_shaders was 0 during playback, set to 1 ({} so far)",
                counted(n, "time", "times")
            ))
        };
    }
}

/// A `ds_debug_status` line, or `None` while off and never used.
pub fn status_line() -> Option<String> {
    let wanted = CVAR.try_on()?;
    let raises = RAISES.load(Ordering::Relaxed);
    if !wanted && raises == 0 {
        return None;
    }
    let engfuncs = engine::engfuncs()?;
    let engine_side = match target(engfuncs) {
        Some(t) => format!(
            "sv_allow_shaders value {} (the console shows the string, which stays \"0\"), raised {}",
            unsafe { (*t).value },
            counted(raises, "time", "times")
        ),
        None => "no sv_allow_shaders on this engine (pre-Anniversary)".to_string(),
    };
    Some(format!(
        "{NAME} = {} -- {engine_side}; gl_use_shaders {}; demo playing: {}",
        if wanted { "1" } else { "0" },
        use_shaders(engfuncs),
        if engine::playing_demo() { "yes" } else { "no" }
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text of a note that must be a notice.
    fn notice(note: Option<Note>) -> String {
        match note {
            Some(Note::Notice(line)) => line,
            other => panic!("not a notice: {other:?}"),
        }
    }

    #[test]
    fn pre_anniversary_names_the_engine_not_gl_use_shaders() {
        for use_shaders in [0.0, 1.0] {
            let note = notice(turned_on_note(EngineSwitch::Absent, use_shaders));
            assert!(note.contains("pre-Anniversary engine, which has no world shaders"));
            assert!(!note.contains("gl_use_shaders"));
        }
    }

    #[test]
    fn wrong_name_does_not_claim_pre_anniversary() {
        for use_shaders in [0.0, 1.0] {
            let note = notice(turned_on_note(EngineSwitch::WrongName, use_shaders));
            assert!(note.contains("could not find the engine's shader switch"));
            assert!(!note.contains("pre-Anniversary"));
        }
    }

    #[test]
    fn a_setting_that_does_nothing_is_a_tagged_notice() {
        for engine in [EngineSwitch::Absent, EngineSwitch::WrongName] {
            let line = crate::commands::notice_line(&notice(turned_on_note(engine, 1.0)));
            assert!(
                line.starts_with("[DoD Studio] ds_map_allow_shaders does nothing"),
                "{line}"
            );
        }
    }

    #[test]
    fn anniversary_with_gl_use_shaders_0_asks_for_it() {
        let Some(Note::Reply(note)) = turned_on_note(EngineSwitch::Found, 0.0) else {
            panic!("no reply when gl_use_shaders is 0");
        };
        assert!(note.starts_with("ds_map_allow_shaders: "), "{note}");
        assert!(note.contains("set gl_use_shaders 1"));
    }

    #[test]
    fn anniversary_with_gl_use_shaders_on_says_nothing() {
        assert_eq!(turned_on_note(EngineSwitch::Found, 1.0), None);
    }
}
