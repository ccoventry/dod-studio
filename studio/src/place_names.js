// place_names.js
// Today's messages say where a setting is by Configuration's tabs ("Configuration →
// Paths", "the Pipeline tab"), which the new look doesn't have: there the same message
// names the Settings page's section. Today's look shows it as written.

import { STRINGS } from './strings.js';

const { SECTIONS } = STRINGS.SETTINGS_PAGE;

/** Each tab as the messages name it, and the section (or page) its setting is in now.
 *  Two tabs' settings went to more than one section, so the message itself tells which. */
const PLACES = {
  Paths: () => SECTIONS.game.title,
  Destinations: () => SECTIONS.files.title,
  Pipeline: () => SECTIONS.advanced.title,
  Commands: () => SECTIONS.commands.title,
  Timing: () => SECTIONS.length.title,
  'Output Format': (text) => {
    const { obs, picture } = SECTIONS;
    if (!text.includes('OBS')) return picture.title;
    // OBS's rate and connection are its own section's, the resolution isn't.
    return text.includes('resolution') ? `${obs.title} and ${picture.title}` : obs.title;
  },
  'Render Settings': (text) => (text.includes('export folder') ? SECTIONS.files : SECTIONS.render).title,
  // Only the clip name template is named by this one.
  'Render Output': () => SECTIONS.names.title,
  Players: () => null,
};
const TAB = `(${Object.keys(PLACES).join('|')})`;
const NAMED = [
  // "on Configuration → Paths", "(Configuration > Players", "Configuration's Paths tab".
  new RegExp(`(\\b[io]n )?\\bConfiguration(?:'s| →| >) ${TAB}(?: tab)?`, 'g'),
  // "in the Pipeline tab", "(Pipeline tab)".
  new RegExp(`(\\b(?:in|from) )?(?:\\bthe |(?<=\\())${TAB} tab\\b`, 'g'),
];
/** "Pipeline → Flush Decals Between Clips": the setting is named too. */
const SETTING = /^(Output Format|Pipeline) → /;

const isNewLook = () => !!globalThis.document?.documentElement?.classList?.contains('new-ui');

/** `text` with its settings' places named as the look that shows names them. */
export function placesNow(text) {
  if (!isNewLook() || typeof text !== 'string') return text;
  const placed = (_, before, tab) => {
    const section = PLACES[tab](text);
    const lead = before ? `${before === 'from ' ? 'from' : 'in'} ` : '';
    return section ? `${lead}Settings, under ${section}` : `${lead}${STRINGS.NEW_UI.PAGES.PLAYERS}`;
  };
  return NAMED.reduce((out, pattern) => out.replace(pattern, placed), text)
    .replace(SETTING, (_, tab) => `Settings, ${PLACES[tab](text)} → `)
    .replace(/\bon the Configuration page\b|\bin Configuration\b/g, 'in Settings')
    .replace('(Configuration)', '(Settings)')
    .replace("Output Format's own", `${SECTIONS.picture.title}'s own`);
}
