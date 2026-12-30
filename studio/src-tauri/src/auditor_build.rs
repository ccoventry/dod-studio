//! The Demo Auditor is switched off in an installed build, stable or
//! experimental, while it is being tested: its tools delete, rename and
//! convert the player's own demos. A build made on this PC has it. The page
//! can't be opened there (`auditor_page.js`), and the commands only the page
//! calls are refused here, so nothing else reaches them either.
//!
//! Two things stay in every build. Repair and Split outside the Auditor (the
//! Demos page, the Demo Analyzer) write new demos beside the original. A
//! protocol-47 convert an earlier version left half done is still put right at
//! start-up (`protocol47_convert_manager::put_right_at_start`), or the demo
//! would stay without its name.

use std::sync::OnceLock;

use tauri::Runtime;
use tauri::ipc::Invoke;

use crate::messages::auditor_build as msg;

/// Every command only the Demo Auditor's page calls
/// (`auditor_commands.test.js` keeps this list equal to what the page uses).
const PAGE_COMMANDS: &[&str] = &[
    // Duplicates
    "run_demo_audit",
    "cancel_audit",
    "delete_audit_files",
    "list_fixed_drives",
    "open_recycle_bin",
    // Backups
    "demo_backup_folders",
    "scan_demo_backups",
    "compare_demo_backups",
    "copy_demo_backups",
    "cancel_demo_backup",
    // Split Maps
    "find_multi_map_demos_cmd",
    "cancel_multi_map_scan",
    "demo_map_segments",
    "split_demo_maps",
    "cancel_demo_split",
    // Rename Demos
    "demo_rename_list",
    "demo_rename_cancel",
    "demo_rename_apply",
    "demo_rename_undo",
    "demo_rename_undoable",
    // Damaged Demos, with its old protocol-47 demos
    "find_damaged_demos_cmd",
    "cancel_damaged_scan",
    "find_protocol47_demos_cmd",
    "cancel_protocol47_scan",
    "convert_protocol47_demos_cmd",
    "cancel_protocol47_run",
    "undo_protocol47_convert_cmd",
    "protocol47_undoable_cmd",
    "forget_protocol47_convert_cmd",
    "take_protocol47_recovery_cmd",
];

/// Whether this build has the Demo Auditor: one made on this PC
/// ([`crate::updater_manager::is_local_build`]). That reads the disk, so the
/// answer is kept: the page and each command go by the same one.
#[tauri::command(async)]
pub fn demo_auditor_allowed() -> bool {
    static ALLOWED: OnceLock<bool> = OnceLock::new();
    *ALLOWED.get_or_init(crate::updater_manager::is_local_build)
}

/// Whether `command` is refused in a build that has the Auditor or not. The
/// build is asked about only for the page's own commands.
fn is_refused(command: &str, has_auditor: impl FnOnce() -> bool) -> bool {
    PAGE_COMMANDS.contains(&command) && !has_auditor()
}

/// `commands` (what `tauri::generate_handler!` makes), with the Auditor's own
/// refused where the build doesn't have it.
pub fn without_auditor<R: Runtime>(
    commands: impl Fn(Invoke<R>) -> bool + Send + Sync + 'static,
) -> impl Fn(Invoke<R>) -> bool + Send + Sync + 'static {
    move |invoke| {
        let command = invoke.message.command();
        if is_refused(command, demo_auditor_allowed) {
            native::log_markdown(&msg::refused_log(command));
            invoke.resolver.reject(msg::SWITCHED_OFF);
            return true;
        }
        commands(invoke)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every command that can move, rename, delete or write a demo, and
    /// whether an installed build runs it.
    const DEMO_WRITERS: &[(&str, bool)] = &[
        // Deletes the ticked copies, to the Recycle Bin or for good.
        ("delete_audit_files", false),
        // Copies demos to a backup folder.
        ("copy_demo_backups", false),
        // Rename the player's demos.
        ("demo_rename_apply", false),
        ("demo_rename_undo", false),
        // Rename the original and write the converted demo under its name. Find
        // first puts right a convert left half done, and removes part files.
        ("convert_protocol47_demos_cmd", false),
        ("undo_protocol47_convert_cmd", false),
        ("find_protocol47_demos_cmd", false),
        // Writes the ticked maps beside the demo.
        ("split_demo_maps", false),
        // Repair and Split on the Demos page and in the Demo Analyzer: new demos
        // beside the original. Split also sends an unfinished piece an earlier
        // split left under the same name to the Recycle Bin.
        ("repair_demo_cmd", true),
        ("split_demo_auto", true),
        // Copy demos: from Google Drive to this PC, and into a movie copy.
        ("start_local_copies", true),
        ("start_movie_copy", true),
        // Write, and later clear, Studio's own working copies.
        ("start_capture_batch", true),
        ("launch_demo_preview", true),
        ("send_preview_to_running_game", true),
        ("start_highlight_review", true),
        ("watch_in_game", true),
        ("obs_test_clip", true),
    ];

    /// The commands of the Auditor's own files that installed builds keep.
    const KEPT: &[&str] = &[
        "split_demo_auto",
        "demo_split_status",
        "repair_demo_cmd",
        "cancel_demo_repair",
        "demo_repairable",
        "demos_without_directory",
        "reveal_in_explorer",
    ];

    const AUDITOR_FILES: &[&str] = &[
        "audit_cmd",
        "demo_backup_manager",
        "demo_split_manager",
        "demo_rename_manager",
        "demo_repair_manager",
        "protocol47_convert_manager",
    ];

    /// `(file, command)` for each command lib.rs registers.
    fn registered() -> Vec<(&'static str, &'static str)> {
        let lib = include_str!("lib.rs");
        let list = lib
            .split_once("generate_handler![")
            .and_then(|(_, rest)| rest.split_once("])"))
            .expect("lib.rs hands its commands to generate_handler!")
            .0;
        list.lines()
            .map(|line| line.trim().trim_end_matches(','))
            .filter(|line| !line.is_empty() && !line.starts_with("//"))
            .map(|line| line.rsplit_once("::").unwrap_or(("", line)))
            .collect()
    }

    #[test]
    fn an_installed_build_refuses_each_auditor_command_that_changes_a_demo() {
        let registered = registered();
        for (command, installed) in DEMO_WRITERS {
            assert!(
                registered.iter().any(|(_, name)| name == command),
                "{command} is not a command any more"
            );
            assert_eq!(!is_refused(command, || false), *installed, "{command}");
            assert!(!is_refused(command, || true), "{command} in a local build");
        }
    }

    #[test]
    fn every_command_of_the_auditors_files_is_refused_or_kept_on_purpose() {
        let registered = registered();
        assert!(registered.len() > 100, "read {}", registered.len());
        for command in PAGE_COMMANDS {
            assert!(
                registered.iter().any(|(_, name)| name == command),
                "{command} is not a command any more"
            );
        }
        let undecided: Vec<_> = registered
            .iter()
            .filter(|(file, name)| {
                AUDITOR_FILES.contains(file) && PAGE_COMMANDS.contains(name) == KEPT.contains(name)
            })
            .collect();
        assert!(
            undecided.is_empty(),
            "refused in an installed build (PAGE_COMMANDS) or kept (KEPT)? {undecided:?}"
        );
    }

    #[test]
    fn other_commands_never_ask_which_build_this_is() {
        assert!(!is_refused("save_settings", || unreachable!()));
    }
}
