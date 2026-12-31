// place_names.js
// Today's messages say where a setting is by Configuration's tabs ("Configuration →
// Paths", "the Pipeline tab"), which the new look doesn't have: there the same message
// names the Settings page's section, and its Clips page for the Render tab. Today's look
// shows it as written.
// Text already on the page when the look changes is put right by renamePlaces().

import { STRINGS } from './strings.js';

const { SECTIONS, ROWS } = STRINGS.SETTINGS_PAGE;
const { CLIPS } = STRINGS.NEW_UI.PAGES;
const { RENDER_LIST } = STRINGS.CLIPS_PAGE;
/** Paths' row for the hook DLL, as the messages name it. */
const HOOKS_DLL = 'GoldSrc Hooks DLL';

/** Each tab as the messages name it, and the section (or page) its setting is in now.
 *  Three tabs' settings went to more than one section, so the message itself tells which. */
const PLACES = {
  // The hook DLL's row is in Advanced; the others that the messages name are in Game.
  Paths: (text) => (text.includes(HOOKS_DLL) ? SECTIONS.advanced : SECTIONS.game).title,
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

/** Each text shown with its places renamed, and as it was written, newest last. */
const renamed = new Map();
/** Enough for what one page shows; a batch's live lines would pile up for ever. */
const RENAMED_KEPT = 500;

/** `text` with its settings' places named as the look that shows names them. */
export function placesNow(text) {
  if (!isNewLook() || typeof text !== 'string') return text;
  const shown = inNewLook(text);
  if (shown !== text) {
    renamed.delete(shown);
    renamed.set(shown, text);
    if (renamed.size > RENAMED_KEPT) renamed.delete(renamed.keys().next().value);
  }
  return shown;
}

/** `text`, which may hold a renamed message, as today's look words it. */
function asWritten(text) {
  // The longest first: one message can hold another, reworded by itself elsewhere.
  const longestFirst = [...renamed].sort(([a], [b]) => b.length - a.length);
  return longestFirst.reduce((out, [shown, written]) => out.replace(shown, () => written), text);
}

/** Names the places in every text and tooltip under `root` as the look now on does.
 *  For when the look has just changed: a line is otherwise redrawn only when what it
 *  tells of changes, and would name a page that this look doesn't have. */
export function renamePlaces(root = document.body) {
  if (!root) return;
  const words = isNewLook() ? placesNow : asWritten;
  const nodes = document.createTreeWalker(root, NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT);
  while (nodes.nextNode()) {
    const node = nodes.currentNode;
    if (node.nodeType === Node.TEXT_NODE) {
      if (node.parentElement?.closest('textarea, script, style')) continue;
      const text = words(node.data);
      if (text !== node.data) node.data = text;
    } else if (node.title) {
      const title = words(node.title);
      if (title !== node.title) node.title = title;
    }
  }
}

function inNewLook(text) {
  const placed = (_, before, tab) => {
    const section = PLACES[tab](text);
    const lead = before ? `${before === 'from ' ? 'from' : 'in'} ` : '';
    return section ? `${lead}Settings, under ${section}` : `${lead}${STRINGS.NEW_UI.PAGES.PLAYERS}`;
  };
  return NAMED.reduce((out, pattern) => out.replace(pattern, placed), text)
    .replace(SETTING, (_, tab) => `Settings, ${PLACES[tab](text)} → `)
    .replace(/\bon the Configuration page\b|\bin Configuration\b/g, 'in Settings')
    .replace(/\b(the ones|copied from) Configuration\b/g, '$1 Settings')
    .replace('(Configuration)', '(Settings)')
    .replace(`> ${HOOKS_DLL}`, `> ${ROWS.hookDll.label}`)
    .replace("Output Format's own", `${SECTIONS.picture.title}'s own`)
    .replace(/\bin Render tab\b/g, `in ${CLIPS}`)
    // What is in it (its rows, Retry, Start Render Batch) is behind that page's own link.
    .replace(/\bin the Render tab(?:'s list)?\b/g, `in the ${CLIPS} page's ${RENDER_LIST}`)
    .replace(/\bthe Render tab\b/g, `the ${CLIPS} page`);
}
