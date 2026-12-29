// help_links.js
// Help's entries that open a page of the online wiki in the browser (#1014). The new
// look's Help page presses these same items (help_page.js).

import { openUrl } from '@tauri-apps/plugin-opener';
import { STRINGS } from './strings.js';
import { logFrontendEvent } from './ipc_bridge.js';
import { showToast } from './toast.js';

const WIKI = 'https://github.com/ccoventry/dod-studio/wiki';

/** Each menu item and the wiki page it opens. */
export const HELP_LINKS = [
  { item: '#guide-menu-btn', url: `${WIKI}/Guide` },
  { item: '#commands-menu-btn', url: `${WIKI}/Commands` },
];

/** Has each item open its page. */
export function startHelpLinks() {
  const S = STRINGS.HELP_LINKS;
  HELP_LINKS.forEach(({ item, url }) => {
    document.querySelector(item)?.addEventListener('click', async () => {
      try {
        await openUrl(url);
        logFrontendEvent(S.openedLog(url));
      } catch (err) {
        // Stays up, so there is time to copy its address by hand.
        showToast(S.openFailed(url, err), 'error', 0, { sticky: true });
      }
    });
  });
}
