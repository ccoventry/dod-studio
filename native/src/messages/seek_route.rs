// messages/seek_route.rs
// Why a batch can't jump to its clips and plays patched copies instead
// (`patch/seek_route.rs`). Each reads after a colon or inside brackets, in
// the activity log and in what the user is shown as the batch starts.

pub const NO_HOOK_DLL: &str = "DoD Studio's hook DLL isn't installed";

pub const UNKNOWN_DEMO_PLAYER: &str =
    "this game's DemoPlayer.dll is missing or not a build DoD Studio knows";
