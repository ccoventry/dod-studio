// hlae_update.js
// "A newer HLAE is out" on the Setup page (#1492): when to look, whether the
// user wants it, and the note itself. The backend decides what is newer and
// asks GitHub once a day at most (native/src/hlae_release.rs), so asking it
// more often here costs nothing.

import { lookForNewerHlae, newerHlae } from './ipc_bridge.js';
import { escapeHtml } from './html.js';
import { STRINGS } from './strings.js';
import { RECHECK_MS } from './update_chip.js';

const SETTING = '#config-auto-check-hlae';

// The box starts unticked in index.html and the saved settings tick it, so
// settings that could not be read never send a look the user turned off.
const isOn = () => document.querySelector(SETTING)?.checked === true;

/** The newer HLAE the last look found for the one at `hlaePath`:
 *  `{ latest, installed, tested, untested, url }`, or null when there is none
 *  or the setting is off. */
export async function newerHlaeFor(hlaePath) {
  return isOn() ? newerHlae(hlaePath) : null;
}

/** The HLAE step's note about `newer` (newerHlaeFor's answer), '' for null.
 *  Its button is `#setup-hlae-newer-open`. */
export function newerHlaeHtml(newer) {
  if (!newer) return '';
  const S = STRINGS.SETUP;
  const text = `${S.hlaeNewer(newer.latest, newer.installed)} ${newer.untested ? S.hlaeUntested(newer.tested) : S.hlaeTested(newer.tested)}`;
  return `<div class="setup-note info" id="setup-hlae-newer">${escapeHtml(text)}
      <div class="setup-btn-row setup-note-actions"><button type="button" id="setup-hlae-newer-open">${escapeHtml(S.hlaeNewerOpen(newer.latest))}</button></div></div>`;
}

/** Looks at start, every few hours while Studio stays open, and when the
 *  setting is turned on. `persist` saves the settings; `onChange` runs when
 *  a look found a version or the setting changed. */
export function startHlaeChecks({ persist, onChange }) {
  const look = async () => {
    if (isOn() && await lookForNewerHlae()) onChange();
  };
  document.querySelector(SETTING)?.addEventListener('change', async () => {
    await persist();
    onChange();
    await look();
  });
  setInterval(look, RECHECK_MS);
  return look();
}
