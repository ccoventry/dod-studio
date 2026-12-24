// render_clear_refusals.js
// The backend's refusals that Clear Queue causes (#1881, #1885): a scan,
// Retry or Reset refused while Clear Queue stops the render batch, and a
// Start whose list Clear Queue emptied while it got ready. Nothing is wrong
// then, so the Render tab shows them as warnings in their own words. Pure.

/**
 * The first words of `RENDER_QUEUE_CLEARING` and `RENDER_START_EMPTIED_BY_CLEAR`
 * (studio/src-tauri/src/messages.rs): tests there read these lines and check
 * the two sides agree, so keep each one line.
 */
const CLEAR_QUEUE_WORDS = /^clear queue is stopping the render batch/i;
const START_EMPTIED_WORDS = /^clear queue emptied the list before the batch started/i;

function textOf(err) {
  return String(err?.message || err || '');
}

/** Whether `err` is the refusal for Clear Queue stopping the render batch. */
export function queueIsClearing(err) {
  return CLEAR_QUEUE_WORDS.test(textOf(err));
}

/** Whether `err` is either refusal Clear Queue causes: the batch stopping,
 *  or the list emptied before a Start. */
export function isClearRefusal(err) {
  const text = textOf(err);
  return CLEAR_QUEUE_WORDS.test(text) || START_EMPTIED_WORDS.test(text);
}

/**
 * `{ toast, level }` for a failed render action. A Clear Queue refusal is a
 * warning in its own words; anything else is an error worded by
 * `errorText(err)`.
 */
export function clearRefusalToast(err, errorText) {
  if (isClearRefusal(err)) {
    return { toast: textOf(err), level: 'warning' };
  }
  return { toast: errorText(err), level: 'error' };
}

/** Shows `clearRefusalToast(err, errorText)` with `show(text, level)`. */
export function toastRenderFailure(show, err, errorText) {
  const { toast, level } = clearRefusalToast(err, errorText);
  show(toast, level);
}
