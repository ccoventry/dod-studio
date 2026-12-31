// hook_dll_check.js — the hook DLL check that Start Capture Batch, Test
// Capture, the OBS capture test, Watch in Game, Launch Preview and Review make
// first (#2409's review). Without dodstudio_goldsrc_hooks.dll the batch, the watch
// or the preview is refused, so the refusal comes before the steps that can
// take minutes or close the user's game: copying demos from Google Drive,
// Repair first, Force Relaunch, starting OBS or Steam. The backend's guards in
// start_capture_batch (capture_guards.rs), the watch's plan (watch_in_game.rs)
// and the preview commands (demo_preview.rs) stay the authority; this asks
// the same lookup sooner. Review has no guard behind it: with no hook DLL the
// game it starts takes no commands, and it waits two minutes to say so (#2273).
import { hookDllMissing, watchHookDllMissing, previewHookDllMissing, reviewHookDllMissing } from './ipc_bridge.js';

/** The two paths of `batchSettingsPayload` (capture_pane.js) that the lookup
 *  uses, read from Configuration the same way. */
function hookDllPathsOnPage() {
  return {
    hlae_path: document.querySelector('#hlae-path-input')?.value?.trim() || '',
    goldsrc_hooks_dll_path: document.querySelector('#goldsrc-hooks-dll-path-input')?.value?.trim() || null,
  };
}

/** The refusal text when a batch with `settings`' paths (a batch payload, or
 *  Configuration's when none is built yet) would find no hook DLL, else null. */
export async function hookDllRefusal(settings = hookDllPathsOnPage()) {
  return (await hookDllMissing(settings.hlae_path || '', settings.goldsrc_hooks_dll_path || null)) || null;
}

/** Watch in Game's refusal text, worded for a watch, when Configuration's
 *  paths would find no hook DLL, else null. */
export async function watchHookDllRefusal(settings = hookDllPathsOnPage()) {
  return (await watchHookDllMissing(settings.hlae_path || '', settings.goldsrc_hooks_dll_path || null)) || null;
}

/** Launch Preview's refusal text, worded for a preview, when Configuration's
 *  paths would find no hook DLL, else null. */
export async function previewHookDllRefusal(settings = hookDllPathsOnPage()) {
  return (await previewHookDllMissing(settings.hlae_path || '', settings.goldsrc_hooks_dll_path || null)) || null;
}

/** Review's refusal text, worded for a review, when Configuration's paths
 *  would find no hook DLL for the game it is about to start, else null. */
export async function reviewHookDllRefusal(settings = hookDllPathsOnPage()) {
  return (await reviewHookDllMissing(settings.hlae_path || '', settings.goldsrc_hooks_dll_path || null)) || null;
}
