// engine_build_warning.js
// Warns when the Half-Life Executable's install is an engine build the hook
// DLL wasn't checked against: a line under the field in Configuration ›
// Paths, and one toast the first time this session a capture batch, preview
// or Launch Game uses that install. Warns only, never blocks: the game still
// runs, with the hook's build-specific parts off (native::sys::engine_build).

import { checkEngineBuild } from './ipc_bridge.js';
import { showToast } from './toast.js';
import { createOncePerInstall, installKey, unsupportedBuildText } from './engine_build_warning_logic.js';

/** Long enough to read the fix in it. */
const TOAST_MS = 20000;

const readHlPath = () => document.querySelector('#hl-path-input')?.value?.trim() || '';

/** The last check per install, so a launch doesn't read the DLLs again. */
const checks = new Map();
const toasted = createOncePerInstall();

function checkOf(gamePath) {
  const key = installKey(gamePath);
  if (!checks.has(key)) checks.set(key, checkEngineBuild(gamePath));
  return checks.get(key);
}

/** Re-reads the build of `gamePath`'s install (the DLLs may have changed
 *  since) and shows or clears the line under the Half-Life Executable. */
export async function refreshEngineBuildWarning(gamePath) {
  const box = document.querySelector('#hl-build-warning');
  if (!box) return;
  checks.delete(installKey(gamePath));
  const text = gamePath ? unsupportedBuildText(await checkOf(gamePath)) : null;
  // A path changed again while this one was read: its own refresh shows it.
  if (gamePath !== readHlPath()) return;
  box.textContent = text || '';
  box.style.display = text ? '' : 'none';
}

/** Toasts the warning once per install per session, as a launch starts.
 *  Doesn't wait on the launch or hold it up. */
export async function warnUnsupportedEngineBuild() {
  const gamePath = readHlPath();
  const text = gamePath ? unsupportedBuildText(await checkOf(gamePath)) : null;
  if (text && toasted.first(gamePath)) showToast(text, 'warning', TOAST_MS);
}
