//! What an installed build says while the Demo Auditor is switched off in it
//! (`auditor_build.rs`).

/// The answer to one of the Auditor's own commands.
pub const SWITCHED_OFF: &str = "The Demo Auditor is temporarily disabled while it's being tested";

/// The activity log's line for one that was refused.
pub fn refused_log(command: &str) -> String {
    format!("[audit] refused {command}: this version has the Demo Auditor switched off")
}
