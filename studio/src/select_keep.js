// select_keep.js
// A setting's saved value that its select doesn't offer: one a newer Studio
// wrote (a codec, an OBS quality, ...). Assigning it would blank the select,
// and the next save wrote this build's default over it, which lost the
// newer build's choice on a downgrade (#1580). The select shows `shown`
// instead, on an extra option of its own that says the saved value can't be
// read here, and the saved value is what the save writes back while that
// option is the selected one. Any other pick, by the player or by code (a
// preset, a project's settings), replaces it. The extra option carries
// `shown`'s value, so anything reading the select sees the value in use, and
// it is an option of its own so the player can pick `shown` itself to change
// the setting: a select fires no change when the option already showing is
// picked again, and code setting the select to `shown` no longer brings the
// kept value back (#1623).

import { STRINGS } from './strings.js';

const kept = new WeakMap();
const watched = new WeakSet();

/** Whether `select` has an option with this value. */
function offers(select, value) {
  return [...(select.options ?? [])].some((o) => o.value === value);
}

/** Drops what was kept for `select`, and the option that showed it. When
 *  that option was the selected one, the select goes back to the value it
 *  showed rather than falling to its first option. */
function forget(select) {
  const k = kept.get(select);
  kept.delete(select);
  if (!k?.option) return;
  const wasSelected = select.options?.[select.selectedIndex] === k.option;
  k.option.remove?.();
  if (wasSelected) select.value = k.shown;
}

/** Adds and selects the option standing for `saved`; null when there is no
 *  document to make one in (a test's stand-in), where the value is kept
 *  while the select still shows what it showed. */
function addKeptOption(select, saved) {
  const doc = select.ownerDocument;
  if (!doc?.createElement || !select.add) return null;
  const option = doc.createElement('option');
  const inUse = [...select.options].find((o) => o.value === select.value);
  option.value = select.value;
  option.textContent = STRINGS.SETTINGS_UNREAD.keptOption(inUse?.textContent?.trim() || select.value, saved);
  select.add(option);
  select.selectedIndex = [...select.options].indexOf(option);
  return option;
}

/**
 * Sets `select` from a saved value. Any other value (none saved, or one it
 * doesn't offer) shows `shown`, or leaves the select as it is when `shown`
 * is undefined; one it doesn't offer is remembered, and shown as an extra
 * option.
 */
export function setSelectKeeping(select, value, shown) {
  if (!select) return;
  forget(select);
  const saved = typeof value === 'string' && value !== '';
  if (saved && offers(select, value)) {
    select.value = value;
  } else {
    if (shown !== undefined) select.value = shown;
    if (saved) {
      kept.set(select, { saved: value, shown: select.value, option: addKeptOption(select, value) });
    }
  }
  if (!watched.has(select)) {
    watched.add(select);
    // The user's pick replaces the newer build's value; picking the extra
    // option itself means keeping it.
    select.addEventListener?.('change', () => {
      const k = kept.get(select);
      if (k && showsKept(select, k)) return;
      forget(select);
    });
  }
}

/** Whether the select still shows what stands for its kept value. */
function showsKept(select, k) {
  if (k.option) return select.options?.[select.selectedIndex] === k.option;
  return select.value === k.shown;
}

/** What the save writes for `select`: the remembered value while the select
 *  shows what stands for it and the user hasn't picked, else its own value,
 *  else `fallback`. */
export function selectValueKeeping(select, fallback) {
  if (!select) return fallback;
  const k = kept.get(select);
  if (k && showsKept(select, k)) return k.saved;
  return select.value || fallback;
}
