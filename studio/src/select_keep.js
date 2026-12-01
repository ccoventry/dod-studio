// select_keep.js
// A setting's saved value that its select doesn't offer: one a newer Studio
// wrote (a codec, an OBS quality, ...). Assigning it would blank the select,
// and the next save wrote this build's default over it, which lost the
// newer build's choice on a downgrade (#1580). The select shows `shown`
// instead, and the saved value is what the save writes back until the user
// picks an option.

const kept = new WeakMap();
const watched = new WeakSet();

/** Whether `select` has an option with this value. */
function offers(select, value) {
  return [...(select.options ?? [])].some((o) => o.value === value);
}

/**
 * Sets `select` from a saved value. Any other value (none saved, or one it
 * doesn't offer) shows `shown`, or leaves the select as it is when `shown`
 * is undefined; one it doesn't offer is remembered.
 */
export function setSelectKeeping(select, value, shown) {
  if (!select) return;
  kept.delete(select);
  const saved = typeof value === 'string' && value !== '';
  if (saved && offers(select, value)) {
    select.value = value;
  } else {
    if (saved) kept.set(select, value);
    if (shown !== undefined) select.value = shown;
  }
  if (!watched.has(select)) {
    watched.add(select);
    // The user's pick replaces the newer build's value.
    select.addEventListener?.('change', () => kept.delete(select));
  }
}

/** What the save writes for `select`: the remembered value while the user
 *  hasn't changed it, else its own value, else `fallback`. */
export function selectValueKeeping(select, fallback) {
  if (!select) return fallback;
  return kept.get(select) ?? (select.value || fallback);
}
