// place_names.js
// Today's messages say where a setting is by Configuration's tabs ("Configuration →
// Paths"), which the new look doesn't have: there the same message names the Settings
// page's section. Today's look shows it as written.

import { STRINGS } from './strings.js';
import { sectionOfTab } from './settings_page_rows.js';

/** The tabs as the messages name them. Output Format's settings went to more than one
 *  section, so it is only "Settings". */
const TABS = {
  Paths: 'tab-path-routing',
  Destinations: 'tab-drive-overrides',
  'Render Settings': 'tab-render-output',
  'Render Output': 'tab-render-output',
};
const PLACES = {
  'Output Format': 'Settings',
  Players: STRINGS.NEW_UI.PAGES.PLAYERS,
  ...Object.fromEntries(Object.entries(TABS).map(([name, tab]) => [name, `Settings → ${STRINGS.SETTINGS_PAGE.SECTIONS[sectionOfTab(tab)].title}`])),
};
const NAMED = new RegExp(`Configuration(?:'s| →| >) (${Object.keys(PLACES).join('|')})(?: tab)?`, 'g');

const isNewLook = () => !!globalThis.document?.documentElement?.classList?.contains('new-ui');

/** `text` with its settings' places named as the look that shows names them. */
export function placesNow(text) {
  return isNewLook() ? String(text).replace(NAMED, (_, name) => PLACES[name]) : text;
}
