//! One-time changes to a saved settings file, and the console-name move that
//! runs at every load. `AppSettings::load_or_default` runs both.

use crate::settings_manager::AppSettings;
use std::sync::atomic::{AtomicBool, Ordering};

/// Set by migration 5 when a list held `ds_hud_hide_hints`, so the activity
/// log says the user's own lines were renamed (#1819). This session only, so
/// not in the settings file.
pub static HINTS_LISTS_HELD_OLD_NAME: AtomicBool = AtomicBool::new(false);

/// The name #1819 renamed, as Initial and Scheduled Commands may hold it.
const OLD_HINTS_NAME: &str = "ds_hud_hide_hints";

/// How many one-time changes to saved values exist; `migrate` runs the ones
/// past a file's `settings_migrations`. The frontend saves settings without
/// this field, so `save_settings` keeps the loaded value.
pub const MIGRATIONS: u32 = 5;

impl AppSettings {
    /// Moves every renamed hook console name (#555's `dodstudio_*` and the
    /// `ds_` renames since) in
    /// Initial Commands, Scheduled Commands and the command profiles to the
    /// name that replaced it (`native::game_config::console_prefix::migrated`, from
    /// the hook's own old -> new table). The game has no
    /// aliases for the `dodstudio_` names, so a list left as it was would do
    /// nothing, and the renamed `ds_` names only still work as deprecated
    /// names (#1877).
    /// True when anything changed.
    pub fn migrate_console_names(&mut self) -> bool {
        fn fix(command: &mut String, changed: &mut bool) {
            if let Some(new) = native::game_config::console_prefix::migrated(command) {
                *command = new;
                *changed = true;
            }
        }
        let mut changed = false;
        let lists = std::iter::once((&mut self.init_commands, &mut self.custom_commands)).chain(
            self.command_profiles
                .iter_mut()
                .map(|p| (&mut p.init_commands, &mut p.custom_commands)),
        );
        for (init, scheduled) in lists {
            for command in init.iter_mut() {
                fix(command, &mut changed);
            }
            for payload in scheduled.iter_mut() {
                fix(&mut payload.command, &mut changed);
            }
        }
        changed
    }

    /// Whether Initial or Scheduled Commands, or a profile, hold
    /// `ds_hud_hide_hints` (before `migrate_console_names` moves it).
    pub fn lists_hold_old_hints_name(&self) -> bool {
        let holds = |c: &str| {
            native::game_config::console_prefix::old_names_in(c)
                .iter()
                .any(|(old, _)| old.eq_ignore_ascii_case(OLD_HINTS_NAME))
        };
        std::iter::once((&self.init_commands, &self.custom_commands))
            .chain(
                self.command_profiles
                    .iter()
                    .map(|p| (&p.init_commands, &p.custom_commands)),
            )
            .any(|(init, scheduled)| {
                init.iter().any(|c| holds(c)) || scheduled.iter().any(|p| holds(&p.command))
            })
    }

    /// Runs `migrate` and `migrate_console_names` for a load, hands each
    /// line `migrate` returns to `log` (the activity log; the only word a user
    /// gets that a list of theirs changed), and says whether the file needs
    /// saving.
    pub fn migrate_and_log(&mut self, mut log: impl FnMut(&str)) -> bool {
        let migrated = self.settings_migrations < MIGRATIONS;
        for line in self.migrate() {
            log(&line);
        }
        self.migrate_console_names() || migrated
    }

    /// Applies the one-time changes this file hasn't had, and returns the
    /// activity-log lines for what they changed.
    #[must_use = "the lines are the activity log's word on what changed"]
    pub fn migrate(&mut self) -> Vec<String> {
        // No one-time change writes a log line today; the list stays for the
        // next one that does.
        let notes = Vec::new();
        if self.settings_migrations < 1 {
            // Seek Between Clips was off by default while experimental; a
            // file saved then has the old default and gets the new one once
            // (#434). Turning it off again after this sticks.
            self.hook_runs_batch = true;
        }
        // Migration 2 added Clean clips as an editable profile (#898). It is
        // built in now (#911), so 2 has nothing left to do, and the copies it
        // made are sorted out below with every other profile that has a
        // built-in's name. That runs at every load rather than once, so a
        // built-in added later takes its name the same way.
        let kept = crate::builtin_profiles::separate_builtin_copies(
            &mut self.command_profiles,
            &mut self.command_profile_active,
        );
        for name in kept {
            if !self.builtin_profile_notice.contains(&name) {
                self.builtin_profile_notice.push(name);
            }
        }
        if self.settings_migrations < 3 {
            // "Their own spray" left the POV fallback (#1322).
            self.pov_own_spray_notice = self.players.retire_own_fallback();
        }
        // Migration 4 added `ds_hud_hide_hints 1` to old Clean clips lists
        // (#1770); it never reached a release, and #1819 renamed that cvar
        // to the MG prompt's alone, so it does nothing now. No list gains
        // `ds_hud_hints_follow_ah` or `_ah`.
        if self.settings_migrations < 5 {
            // #1819: `ds_hud_hide_hints` is `ds_hud_hide_mg_hint`, and a
            // demo's hint box follows `_ah` only with
            // `ds_hud_hints_follow_ah 1`: Studio says so once, at start,
            // for every file from before this migration, whether or not a
            // list held the old name: hints that were hidden before show
            // now (`settings_cmd::take_hints_follow_ah_notice`).
            self.hints_follow_ah_notice = true;
            if self.lists_hold_old_hints_name() {
                HINTS_LISTS_HELD_OLD_NAME.store(true, Ordering::Relaxed);
            }
        }
        // `max`: a file a newer build saved has run more of them, and
        // lowering the count would run that build's again after an upgrade
        // (#1580).
        self.settings_migrations = self.settings_migrations.max(MIGRATIONS);
        notes
    }
}
