// hook_dll_check.js — the hook DLL check that Start Capture Batch, Test
// Capture, the OBS capture test and Watch in Game make first (#2409's
// review). Without dodstudio_goldsrc_hooks.dll the batch or the watch is
// refused, so the refusal comes before the steps that can take minutes or
// close the user's game: copying demos from Google Drive, Repair first, Force
// Relaunch, starting OBS or Steam. The backend's guards in
// start_capture_batch (capture_guards.rs) and the watch's plan
// (watch_in_game.rs) stay the authority; this asks the same lookup sooner.
import { hookDllMissing, watchHookDllMissing } from './ipc_bridge.js';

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
