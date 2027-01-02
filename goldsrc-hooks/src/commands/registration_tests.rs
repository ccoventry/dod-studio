//! Runs the real `install` against a fake engine and holds what it
//! registered to the lists a player sees (#1771).
//!
//! The lists (`ui/Commands.txt`, the Settings tab's `AREAS`, the docs) are
//! text: a registration lost in a merge leaves every one of them listing a
//! setting that does nothing, and nothing else fails. This catches that for
//! every setting, new ones included, without a list to edit here: a name
//! that is listed but not registered, a cvar that is registered but whose
//! handle no setting stores, and a registered name that is not listed.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{CStr, c_char, c_void};
use std::sync::Mutex;
use std::sync::atomic::{AtomicPtr, Ordering};

use crate::cmd_list::CmdFunction;
use crate::engine::{self, ClEngineFuncsPartial, ConsoleCommandFn, CvarSPartial};
use crate::names::console_name;
use crate::own_process::in_own_process;
use crate::settings_tab::AREAS;

const COMMANDS_TXT: &str = include_str!("../../ui/Commands.txt");
/// Each cvar's default, which Studio's Show Setting Values compares with.
const CVAR_DEFAULTS: &str = include_str!("../../cvar_defaults.tsv");
/// Registered with a value that depends on the install (on when it has HD
/// textures), so it has no one default to list.
const NO_FIXED_DEFAULT: [&str; 1] = [crate::texture_hires::HD_NAME];

/// Slots in the fake table: the real one is read up to slot 102
/// (`cmd_list::for_each`), past the end of `ClEngineFuncsPartial`.
const FAKE_SLOTS: usize = 128;
const SLOT_REGISTER_VARIABLE: usize = 14;
const SLOT_ADD_COMMAND: usize = 17;
const SLOT_GET_FIRST_CMD_FUNCTION_HANDLE: usize = 102;
/// `ClEngineFuncsPartial`'s slots from `pfnSPR_Load` to `IsSpectateOnly`.
const STRUCT_SLOTS: usize = 89;
/// The slots in it that hold data pointers, not functions (`p_tri_api` to
/// `pVoiceTweak`): left null.
const DATA_SLOTS: std::ops::RangeInclusive<usize> = 82..=87;

/// Each registered cvar: its name, the pointer handed out and its default.
static CVARS: Mutex<Vec<(String, usize, String)>> = Mutex::new(Vec::new());
/// Each registered command: its name and its handler's address.
static COMMANDS: Mutex<Vec<(String, usize)>> = Mutex::new(Vec::new());
/// The fake engine's command list, newest first, as `Cmd_AddCommand` links it.
static COMMAND_LIST: AtomicPtr<CmdFunction> = AtomicPtr::new(std::ptr::null_mut());
/// The flag the real `pfnAddCommand` gives a command: the client's.
const HUD_COMMAND: i32 = 1;
/// One of `client.dll`'s own commands, on the list before the hook's.
const CLIENTS_OWN: &CStr = c"centerview";

unsafe fn text(pointer: *const c_char) -> String {
    unsafe { CStr::from_ptr(pointer) }
        .to_string_lossy()
        .into_owned()
}

/// `pfnRegisterVariable`: notes the name and hands back a distinct cvar that
/// carries it (`register` checks that) and its default's value.
unsafe extern "C" fn fake_register_variable(
    name: *const c_char,
    value: *const c_char,
    flags: i32,
) -> *mut CvarSPartial {
    let default = unsafe { text(value) };
    let cvar = Box::into_raw(Box::new(CvarSPartial {
        name,
        string: value,
        flags,
        value: default.parse().unwrap_or(0.0),
        next: std::ptr::null_mut(),
    }));
    CVARS.lock().unwrap_or_else(|e| e.into_inner()).push((
        unsafe { text(name) },
        cvar as usize,
        default,
    ));
    cvar
}

/// `pfnAddCommand`: notes the name and puts a flagged node on the list.
unsafe extern "C" fn fake_add_command(name: *const c_char, function: ConsoleCommandFn) {
    let node = Box::new(CmdFunction {
        next: COMMAND_LIST.load(Ordering::Relaxed),
        name,
        function: Some(function),
        flags: HUD_COMMAND,
    });
    COMMAND_LIST.store(Box::into_raw(node), Ordering::Relaxed);
    COMMANDS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push((unsafe { text(name) }, function as usize));
}

/// `pfnGetFirstCmdFunctionHandle`.
unsafe extern "C" fn fake_get_first_command() -> *mut CmdFunction {
    COMMAND_LIST.load(Ordering::Relaxed)
}

/// Each listed command's name and flags.
fn listed_command_flags() -> Vec<(String, i32)> {
    let mut flags = Vec::new();
    let mut node = COMMAND_LIST.load(Ordering::Relaxed);
    // Safety: every node was leaked by `fake_add_command` and stays valid.
    while let Some(entry) = unsafe { node.as_ref() } {
        flags.push((unsafe { text(entry.name) }, entry.flags));
        node = entry.next;
    }
    flags
}

/// Stands in for every engine function `install` is not expected to call, so
/// one that starts to says which slot instead of jumping to address 0.
/// Test-only. It never returns and reads no arguments, so being called
/// through a slot typed with another signature does no harm.
unsafe extern "C" fn trap<const SLOT: usize>() {
    eprintln!(
        "the fake engine has no function in slot {SLOT}: `install` called one it does not provide"
    );
    std::process::abort();
}

/// The trap for each function slot, in slot order.
macro_rules! traps {
    ($($slot:literal)*) => { [$(trap::<$slot> as *const () as usize),*] };
}

fn trap_table() -> [usize; STRUCT_SLOTS] {
    traps!(0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29
        30 31 32 33 34 35 36 37 38 39 40 41 42 43 44 45 46 47 48 49 50 51 52 53 54 55 56 57
        58 59 60 61 62 63 64 65 66 67 68 69 70 71 72 73 74 75 76 77 78 79 80 81 82 83 84 85
        86 87 88)
}

/// What `install` registered through the fake.
struct Registered {
    /// Each cvar's name to the pointer the fake handed out.
    cvars: BTreeMap<String, usize>,
    /// Each cvar's name to the default it was registered with.
    defaults: BTreeMap<String, String>,
    commands: BTreeSet<String>,
    /// Every registration in order, repeats kept: each cvar's name, and
    /// each command's name with its handler's address.
    cvar_calls: Vec<String>,
    command_calls: Vec<(String, usize)>,
    /// The pointers a `Cvar::set` was given.
    stored: BTreeSet<usize>,
}

/// Runs `install` once against the fake. The engine table is put back to
/// none afterwards. Only one test per process may call it (see
/// [`in_own_process`]): the statics it fills never reset.
fn registered_by_install() -> Registered {
    let mut slots = vec![0usize; FAKE_SLOTS].into_boxed_slice();
    for (slot, trap) in trap_table().into_iter().enumerate() {
        if !DATA_SLOTS.contains(&slot) {
            slots[slot] = trap;
        }
    }
    slots[SLOT_REGISTER_VARIABLE] = fake_register_variable as *const () as usize;
    slots[SLOT_ADD_COMMAND] = fake_add_command as *const () as usize;
    slots[SLOT_GET_FIRST_CMD_FUNCTION_HANDLE] = fake_get_first_command as *const () as usize;
    let table = Box::leak(slots).as_mut_ptr().cast::<c_void>();
    engine::set_engfuncs_for_test(table.cast::<ClEngineFuncsPartial>());
    super::install::install();
    engine::set_engfuncs_for_test(std::ptr::null_mut());
    let cvars = CVARS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let commands = COMMANDS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    Registered {
        cvar_calls: cvars.iter().map(|(name, ..)| name.clone()).collect(),
        defaults: cvars
            .iter()
            .map(|(name, _, default)| (name.clone(), default.clone()))
            .collect(),
        cvars: cvars
            .into_iter()
            .map(|(name, pointer, _)| (name, pointer))
            .collect(),
        commands: commands.iter().map(|(name, _)| name.clone()).collect(),
        command_calls: commands,
        stored: crate::setting::stored_pointers().into_iter().collect(),
    }
}

/// Defines a `#[test]` that runs `$check` in its own process. The test's
/// name the child is asked for comes from where the macro is used, so the
/// function, the name and the check cannot disagree.
macro_rules! own_process_test {
    ($name:ident, $check:path) => {
        #[test]
        fn $name() {
            let module = module_path!().split_once("::").map_or("", |(_, rest)| rest);
            in_own_process(&format!("{module}::{}", stringify!($name)), $check);
        }
    };
}

/// The argument hints of `ui/Commands.txt`'s commands (words, subcommands or
/// a player), as opposed to a cvar's single value.
const COMMAND_HINTS: [&str; 15] = [
    "<name>...",
    "<player>",
    "<seconds: 1-120>",
    "<time>",
    "[1|0|reset|<tab>]",
    "[<name>|players]",
    "add id <slot|SteamID|self> [in <demo>,...] to <name>",
    "ask start|here",
    "faster|slower",
    "form",
    "list|add|del|clear <model|hud.txt name>...",
    "load \"<file>\"|clear",
    "next demo|back demo",
    "start \"<file>\"|away|hold|go|recording|stop",
    "yes|maybe|no|replay|next|back|stop",
];

/// Every `ds_` name `ui/Commands.txt` lists, with whether its argument hint
/// is a cvar's (a value) rather than a command's (words, or none).
fn listed_names() -> Vec<(&'static str, bool)> {
    COMMANDS_TXT
        .lines()
        .filter_map(|l| l.strip_prefix("  "))
        .filter(|l| !l.starts_with(' '))
        .filter(|l| l.starts_with(console_name!("")))
        .map(|l| {
            let (name, hint) = l.split_once(' ').unwrap_or((l, ""));
            let value = matches!(
                hint,
                "0/1"
                    | "0/1/<ms>"
                    | "0/1/2/<name>/#<player>"
                    | "<ms>"
                    | "<n>"
                    | "<px>"
                    | "<name>"
                    | "<seconds>"
                    | "\"R G B\""
                    | "\"<x> <y>\"|0"
            ) || hint
                .strip_prefix("0-")
                .is_some_and(|n| n.parse::<u8>().is_ok());
            // A hint in neither list is new: fail, so the kind check never
            // quietly skips a line it cannot read.
            assert!(
                value || hint.is_empty() || COMMAND_HINTS.contains(&hint),
                "ui/Commands.txt line {l:?}: its argument hint is in neither the value hints nor COMMAND_HINTS; add it to the right one"
            );
            (name, value)
        })
        .collect()
}

fn settings_tab_rows_are_registered() {
    let registered = registered_by_install();
    let missing: Vec<&str> = AREAS
        .iter()
        .flat_map(|area| area.rows)
        .map(|row| row.cvar)
        // Rows for the game's own cvars (`hud_draw`) are not ours to register.
        .filter(|name| name.starts_with(console_name!("")))
        .filter(|name| !registered.cvars.contains_key(*name))
        .collect();
    assert!(
        missing.is_empty(),
        "the Settings tab lists these but install never registers them as cvars: {missing:?}"
    );
}

fn commands_txt_names_are_registered() {
    let registered = registered_by_install();
    let missing: Vec<&str> = listed_names()
        .into_iter()
        .filter(|(name, is_cvar)| {
            if *is_cvar {
                !registered.cvars.contains_key(*name)
            } else {
                !registered.cvars.contains_key(*name) && !registered.commands.contains(*name)
            }
        })
        .map(|(name, _)| name)
        .collect();
    assert!(
        missing.is_empty(),
        "ui/Commands.txt lists these but install does not register them as the kind its argument shows (a value is a cvar): {missing:?}"
    );
}

/// "Stored" means some `Cvar::set` was given the pointer, which is what a
/// lost `.set`/`.set_cvar` line breaks; it does not tell which setting got it.
fn registered_cvars_are_stored_by_a_setting() {
    let registered = registered_by_install();
    let unstored: Vec<&String> = registered
        .cvars
        .iter()
        .filter(|(_, pointer)| !registered.stored.contains(pointer))
        .map(|(name, _)| name)
        .collect();
    assert!(
        unstored.is_empty(),
        "install registers these cvars but no setting stores the handle, so nothing reads them: {unstored:?}"
    );
}

fn registered_names_are_listed_in_commands_txt() {
    let registered = registered_by_install();
    let listed: BTreeSet<&str> = listed_names().into_iter().map(|(name, _)| name).collect();
    // The renamed names are deprecated (#1877) and stay unlisted.
    let old = crate::old_name_notice::old_ds_names();
    let unlisted: Vec<&String> = registered
        .cvars
        .keys()
        .chain(registered.commands.iter())
        .filter(|name| name.starts_with(console_name!("")) && !listed.contains(name.as_str()))
        .filter(|name| !old.contains(&name.as_str()))
        .collect();
    assert!(
        unlisted.is_empty(),
        "install registers these but ui/Commands.txt does not list them: {unlisted:?}"
    );
}

/// Each renamed `ds_` name is a command, never a cvar (a cvar would take
/// the value and pass nothing on, silently, #1857, #1877), and none is the whole start
/// of another registered name or has one as its start: the console's
/// autocomplete would swap it on space.
fn old_names_are_notice_commands_only() {
    let registered = registered_by_install();
    let all: Vec<&String> = registered
        .cvars
        .keys()
        .chain(registered.commands.iter())
        .collect();
    // The engine refuses a second registration of a name, as a command or a
    // cvar and in any case, and keeps the first: a repeat could leave an old
    // name running another command's handler.
    let mut seen = BTreeSet::new();
    for name in registered
        .cvar_calls
        .iter()
        .chain(registered.command_calls.iter().map(|(name, _)| name))
    {
        assert!(
            seen.insert(name.to_ascii_lowercase()),
            "{name} is registered more than once"
        );
    }
    let notice = crate::old_name_notice::HANDLER as usize;
    for old in crate::old_name_notice::old_ds_names() {
        let handlers: Vec<usize> = registered
            .command_calls
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case(old))
            .map(|(_, handler)| *handler)
            .collect();
        assert_eq!(
            handlers,
            [notice],
            "{old} is not registered once, with the notice handler"
        );
        assert!(
            !registered.cvars.contains_key(old),
            "{old} is registered as a cvar"
        );
        for name in &all {
            assert!(
                name.as_str() == old || (!name.starts_with(old) && !old.starts_with(name.as_str())),
                "{old} and {name}: one is the whole start of the other"
            );
        }
    }
}

/// Every renamed `ds_` name the hook passes on (#1877) has a cvar as its new
/// name, which `old_name_notice` sets at once with `Cvar_SetValue`, in order
/// with the cfg lines around it. A command as the new name would go through
/// `pfnClientCmd` and run after the lines already queued. When a renamed
/// command arrives, have `old_name_notice` call its handler directly instead
/// (its node on the engine's command list, as `cmd_list::wrap` finds it;
/// `Cmd_Argv` still holds the old line's arguments), then let it through here.
fn passed_on_names_are_cvars() {
    let registered = registered_by_install();
    let passed_on = crate::old_names::OLD_NAMES.iter().filter(|(old, _)| {
        old.starts_with(console_name!(""))
            && !crate::old_names::MEANING_CHANGED
                .iter()
                .any(|changed| changed.eq_ignore_ascii_case(old))
    });
    for (old, new) in passed_on {
        assert!(
            registered.cvars.contains_key(*new),
            "{old} is passed on to {new}, which install does not register as a cvar"
        );
    }
}

/// The engine writes a command with the client's flag into a demo recorded in
/// live play, and every playback with the hook would run it again (#1878).
/// `client.dll`'s own commands keep theirs: recording them is stock behaviour.
fn no_command_of_ours_is_written_into_a_recording() {
    unsafe extern "C" fn clients_own() {}
    unsafe { fake_add_command(CLIENTS_OWN.as_ptr(), clients_own) };
    registered_by_install();
    let flagged: Vec<String> = listed_command_flags()
        .into_iter()
        .filter(|(_, flags)| flags & HUD_COMMAND != 0)
        .map(|(name, _)| name)
        .collect();
    assert_eq!(flagged, [CLIENTS_OWN.to_string_lossy()]);
}

/// `cvar_defaults.tsv` is what `native::game_config::cvar_defaults` shows as
/// each setting's default (#1980): a default changed here and not there would
/// colour an untouched setting as changed.
fn cvar_defaults_tsv_is_what_install_registers() {
    let registered = registered_by_install();
    let lines: Vec<String> = registered
        .defaults
        .iter()
        .filter(|(name, _)| !NO_FIXED_DEFAULT.contains(&name.as_str()))
        .map(|(name, default)| format!("{name}\t={default}"))
        .collect();
    let listed: Vec<&str> = CVAR_DEFAULTS
        .lines()
        .filter(|line| !line.starts_with('#'))
        .collect();
    assert!(
        lines == listed,
        "goldsrc-hooks/cvar_defaults.tsv is not what install registers; its lines should be:\n{}",
        lines.join("\n")
    );
}

/// Commands.txt is the in-game window's list, so an old name there would be
/// shown to the player. (Studio's suggestions come from `console_name!`
/// spellings; `console_renames.test.js` keeps old names out of them.)
#[test]
fn commands_txt_lists_no_renamed_name() {
    let old = crate::old_name_notice::old_ds_names();
    for (name, _) in listed_names() {
        assert!(!old.contains(&name), "ui/Commands.txt lists {name}");
    }
}

own_process_test!(
    renamed_names_are_registered_only_as_notice_commands,
    old_names_are_notice_commands_only
);
own_process_test!(
    a_live_recording_holds_none_of_the_hooks_commands,
    no_command_of_ours_is_written_into_a_recording
);
own_process_test!(
    every_registered_cvars_default_is_the_one_studio_shows,
    cvar_defaults_tsv_is_what_install_registers
);
own_process_test!(
    every_passed_on_renamed_name_sets_a_cvar,
    passed_on_names_are_cvars
);
own_process_test!(
    every_setting_on_the_settings_tab_is_registered_as_a_cvar,
    settings_tab_rows_are_registered
);
own_process_test!(
    every_name_in_commands_txt_is_registered_as_the_kind_it_shows,
    commands_txt_names_are_registered
);
own_process_test!(
    every_registered_cvar_is_stored_by_a_setting_that_reads_it,
    registered_cvars_are_stored_by_a_setting
);
own_process_test!(
    every_registered_name_is_listed_in_commands_txt,
    registered_names_are_listed_in_commands_txt
);

/// A name that matches no test must fail the parent, not pass it.
#[test]
#[should_panic(expected = "did not run")]
fn a_child_run_that_runs_no_test_fails() {
    in_own_process("commands::registration_tests::no_such_test", || {});
}
