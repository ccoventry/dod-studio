//! What an error box of the game or HLAE means, in plain words
//! (`sys/dialogs.rs`): told to the player when Studio reads the box.

/// The game's Steam box: also said for a game that exited for want of Steam
/// before the box was read (#1627).
pub const STEAM_AUTH_FAILURE: &str = "The game closed because Steam isn't running or isn't signed in (\"Failed to initalize authentication interface\"). Start Steam, sign in, and try again.";

pub const ONLY_ONE_GAME: &str = "Day of Defeat is already running, and it only allows one copy at a time. Close it and try again.";

/// HLAE's "AfxHook error" box, with the code on it if it has one.
pub fn afxhook_error(code: Option<&str>) -> String {
    let code = code.map(|c| format!(", code {c}")).unwrap_or_default();
    format!(
        "HLAE couldn't attach to the game (AfxHook error{code}). The game closed while HLAE was starting it, or opened without HLAE. Steam not signed in, the game crashing at startup, antivirus blocking HLAE or a damaged HLAE file can cause this."
    )
}

/// Any other error box of HLAE's, `text` quoted. HLAE lets the game go on
/// before it shows nearly all of them.
pub fn hlae_error(text: &str) -> String {
    format!(
        "HLAE showed an error box while it started the game, which may have opened without HLAE: {text}"
    )
}

/// A box of the HLAE launcher or its injector that nothing here knows, quoted.
pub fn hlae_unknown(title: &str, text: &str) -> String {
    hlae_error(&format!("\"{title}\": {text}"))
}

/// HLAE's "Image injection problem. Continue waiting?".
pub const INJECTION_QUESTION: &str = "HLAE had trouble attaching to the game and asked whether to go on waiting (\"Image injection problem\"). A slow start, or antivirus checking HLAE, can cause this.";

/// Said after it while the box is left for the player to answer.
pub const INJECTION_QUESTION_WAITS: &str =
    "The game waits until you answer that box: Yes goes on with it.";

/// A Visual C++ "Assertion failed!" box, with the failed check if it gives it.
pub fn assertion_failed(expression: &str) -> String {
    if expression.is_empty() {
        return "The game stopped on one of its own internal checks (an \"Assertion failed\" box)."
            .to_string();
    }
    format!(
        "The game stopped on one of its own internal checks (\"Assertion failed\": {expression})."
    )
}

/// A box of the game's that nothing here knows, quoted.
pub fn unknown(title: &str, text: &str) -> String {
    format!("The game showed an error box, \"{title}\": {text}")
}
