// steam_wait.js
// The polling half of steam_guard.js, kept free of Tauri and the DOM so it
// can be unit-tested.

/** How long Steam has to be gone before the wait ends. Steam restarts itself
 *  after an update, and is gone for a moment then. */
const GONE_MS = 10000;

/**
 * Asks `getState` every `pollMs` until it says "ready", `isCancelled()` turns
 * true, Steam was running and has been gone for `goneMs`, or `timeoutMs`
 * passes. Resolves "ready", "cancelled", "closed" or "timeout".
 *
 * `running` says whether Steam is running as the wait begins. One that was only
 * just started takes a while to show up, so until it has, "not_running" ends
 * nothing.
 */
export async function waitForSteam(getState, {
  timeoutMs, pollMs = 1000, goneMs = GONE_MS, running = false, isCancelled = () => false, sleep = defaultSleep,
}) {
  let seen = running;
  let gone = 0;
  for (let waited = 0; waited < timeoutMs; waited += pollMs) {
    await sleep(pollMs);
    if (isCancelled()) return 'cancelled';
    const state = await getState();
    if (state === 'ready') return 'ready';
    if (state !== 'not_running') {
      seen = true;
      gone = 0;
    } else if (seen) {
      gone += pollMs;
      if (gone >= goneMs) return 'closed';
    }
  }
  return 'timeout';
}

function defaultSleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}
