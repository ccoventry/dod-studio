// analyzer_copy_menu.js
// The right-click menus in the Demo Analyzer's report (#1111): a chat line's
// text, and a scoreboard player's name and SteamID. Apart from
// analyzer_report.js, which the web analyzer shares and which has neither
// Studio's menu nor its toasts.

import { copyText } from './copy_text.js';
import { startRowMenu } from './row_menu.js';
import { steamIdForms } from './steam_ids.js';
import { STRINGS } from './strings.js';

const S = STRINGS.ANALYZER_COPY_MENU;

const copy = (text, what) => copyText(text, what, S.copiedLog(what));

/** The items for the player `name` whose id in the report is `id`: one the
 *  demo carries no SteamID for (a bot, or anyone in some old demos) has it dimmed. */
export function playerMenuItems({ name, id }, run = copy) {
  const steamId = steamIdForms(id)?.classic;
  return [
    { label: S.COPY_NAME, onSelect: () => run(name, S.WHAT_NAME) },
    { label: S.COPY_STEAM_ID, title: steamId, disabled: !steamId && S.NO_STEAM_ID, onSelect: () => run(steamId, S.WHAT_STEAM_ID) },
  ];
}

/** Gives the report in `container` its menus. */
export function startAnalyzerCopyMenu(container) {
  startRowMenu(container, '.scoreboard-player-row', ({ dataset }) => ({
    label: STRINGS.CONTEXT_MENU.label(dataset.playerName),
    items: playerMenuItems({ name: dataset.playerName, id: dataset.playerId }),
  }));
  startRowMenu(container, '.analyzer-chat-row', (row) => ({
    label: S.CHAT_LABEL,
    items: [{ label: S.COPY_LINE, onSelect: () => copy(row.textContent.trim(), S.WHAT_LINE) }],
  }));
}
