//! Runs the real `install` against a fake engine and holds what it
//! registered to the lists a player sees (#1771).
//!
//! The lists (`ui/Commands.txt`, the Settings tab's `AREAS`, the docs) are
//! text: a registration lost in a merge leaves every one of them listing a
//! setting that does nothing, and nothing else fails. This catches that for
//! every setting, new ones included, without a list to edit here.

use std::collections::BTreeSet;
use std::ffi::{CStr, c_char, c_void};
use std::sync::Mutex;

use crate::engine::{self, ClEngineFuncsPartial, ConsoleCommandFn, CvarSPartial};
use crate::names::console_name;
use crate::settings_tab::AREAS;

const COMMANDS_TXT: &str = include_str!("../../ui/Commands.txt");

/// Slots in the fake table: the real one is read up to slot 102
/// (`cmd_list::for_each`), past the end of `ClEngineFuncsPartial`.
const FAKE_SLOTS: usize = 128;
const SLOT_REGISTER_VARIABLE: usize = 14;
const SLOT_ADD_COMMAND: usize = 17;

static CVARS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static COMMANDS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Serialises the tests below: they share the one engine table pointer.
static FAKE_ENGINE: Mutex<()> = Mutex::new(());

unsafe fn text(pointer: *const c_char) -> String {
    unsafe { CStr::from_ptr(pointer) }
        .to_string_lossy()
        .into_owned()
}

/// `pfnRegisterVariable`: notes the name and hands back a cvar that carries
/// it (`register` checks that) and its default's value.
unsafe extern "C" fn fake_register_variable(
    name: *const c_char,
    value: *const c_char,
    flags: i32,
) -> *mut CvarSPartial {
    CVARS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(unsafe { text(name) });
    let default = unsafe { text(value) }.parse().unwrap_or(0.0);
    Box::into_raw(Box::new(CvarSPartial {
        name,
        string: value,
        flags,
        value: default,
        next: std::ptr::null_mut(),
    }))
}

unsafe extern "C" fn fake_add_command(name: *const c_char, _function: ConsoleCommandFn) {
    COMMANDS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(unsafe { text(name) });
}

/// Runs `install` once against the fake and returns the (cvar, command)
/// names it registered. The engine table is put back to none afterwards.
fn registered_by_install() -> (BTreeSet<String>, BTreeSet<String>) {
    let _only_one = FAKE_ENGINE.lock().unwrap_or_else(|e| e.into_inner());
    CVARS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    COMMANDS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    let mut slots = vec![0usize; FAKE_SLOTS].into_boxed_slice();
    slots[SLOT_REGISTER_VARIABLE] = fake_register_variable as *const () as usize;
    slots[SLOT_ADD_COMMAND] = fake_add_command as *const () as usize;
    let table = Box::leak(slots).as_mut_ptr().cast::<c_void>();
    engine::set_engfuncs_for_test(table.cast::<ClEngineFuncsPartial>());
    super::install::install();
    engine::set_engfuncs_for_test(std::ptr::null_mut());
    let take = |list: &Mutex<Vec<String>>| {
        list.lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect()
    };
    (take(&CVARS), take(&COMMANDS))
}

/// Runs `check` in a copy of this test binary that runs only the named test.
///
/// `install` stores the fake engine's cvars in the crate's statics, which
/// never reset; in the shared test process they would leak into every other
/// test that reads a setting. A child process takes them with it.
fn in_own_process(test: &str, check: fn()) {
    const CHILD: &str = "DS_REGISTRATION_TESTS_CHILD";
    if std::env::var_os(CHILD).is_some() {
        check();
        return;
    }
    let exe = std::env::current_exe().expect("the test binary's own path");
    let out = std::process::Command::new(exe)
        .args([test, "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, "1")
        .output()
        .expect("start the test binary again");
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Every `ds_` name `ui/Commands.txt` lists, cvar or command.
fn listed_names() -> Vec<&'static str> {
    COMMANDS_TXT
        .lines()
        .filter_map(|l| l.strip_prefix("  "))
        .filter(|l| !l.starts_with(' '))
        .filter_map(|l| l.split(' ').next())
        .filter(|name| name.starts_with(console_name!("")))
        .collect()
}

#[test]
fn every_setting_on_the_settings_tab_is_registered_as_a_cvar() {
    in_own_process(
        "commands::registration_tests::every_setting_on_the_settings_tab_is_registered_as_a_cvar",
        settings_tab_rows_are_registered,
    );
}

fn settings_tab_rows_are_registered() {
    let (cvars, _) = registered_by_install();
    let missing: Vec<&str> = AREAS
        .iter()
        .flat_map(|area| area.rows)
        .map(|row| row.cvar)
        // Rows for the game's own cvars (`hud_draw`) are not ours to register.
        .filter(|name| name.starts_with(console_name!("")))
        .filter(|name| !cvars.contains(*name))
        .collect();
    assert!(
        missing.is_empty(),
        "the Settings tab lists these but install never registers them as cvars: {missing:?}"
    );
}

#[test]
fn every_name_in_commands_txt_is_registered_as_a_cvar_or_a_command() {
    in_own_process(
        "commands::registration_tests::every_name_in_commands_txt_is_registered_as_a_cvar_or_a_command",
        commands_txt_names_are_registered,
    );
}

fn commands_txt_names_are_registered() {
    let (cvars, commands) = registered_by_install();
    let missing: Vec<&str> = listed_names()
        .into_iter()
        .filter(|name| !cvars.contains(*name) && !commands.contains(*name))
        .collect();
    assert!(
        missing.is_empty(),
        "ui/Commands.txt lists these but install registers neither a cvar nor a command by the name: {missing:?}"
    );
}
