// preview_error.js
// Reads the error Launch Preview rejects with (`PreviewError`,
// demo_preview.rs, #2269): its text, and whether the demo was refused (no
// hook DLL, a path the game can't open). A refusal offers no relaunch, since
// starting the game again would be refused the same way.

/** True when Launch Preview refused the demo rather than a step failing. */
export function isRefusedPreview(err) {
  return Boolean(err && typeof err === 'object' && err.refused === true);
}

/** The text to show for a preview that didn't start: the error's message, or
 *  the rejection itself when it is plain text (an IPC failure), or its JSON
 *  when it is an object without a message. */
export function previewErrorText(err) {
  if (err && typeof err === 'object' && typeof err.message === 'string') return err.message;
  if (err && typeof err === 'object') return JSON.stringify(err);
  return String(err);
}
