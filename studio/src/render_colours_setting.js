// render_colours_setting.js
// Configuration > Render's "Colours" (#2128): BT.709, which VEGAS and players
// read HD video as, or what older Studios wrote. A fresh install starts on
// BT.709; an install from before the setting stays on the old output until the
// user switches (`AppSettings::render_colours`). The backend reads the saved
// value as each render starts (render_live_colours.rs) and native's renderer
// does the conversion; this is the list, saved with the rest of the settings.

const LIST = '#render-colours-select';

/** A render's colours, as `RenderColours`' ids. */
export const COLOURS = { BT709: 'bt709', OLD: 'untagged' };

/** The last value loaded or picked, for when the list isn't on the page. */
let saved = COLOURS.OLD;

/** The choice `value` from the settings file names: the old output unless it says BT.709. */
export function coloursFrom(value) {
  return value === COLOURS.BT709 ? COLOURS.BT709 : COLOURS.OLD;
}

/** What settings_sync.js saves (`render_colours`): the list, else the last value loaded. */
export function readRenderColours() {
  return document.querySelector(LIST)?.value || saved;
}

/** What settings_sync.js loads into the list. */
export function applyRenderColours(value) {
  saved = coloursFrom(value);
  const list = document.querySelector(LIST);
  if (list) list.value = saved;
}

/** Saves a pick: `persist()` saves the settings file. */
export function startRenderColours({ persist }) {
  const list = document.querySelector(LIST);
  list?.addEventListener('change', () => {
    saved = list.value;
    persist();
  });
}
