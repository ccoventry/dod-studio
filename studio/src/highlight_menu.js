// highlight_menu.js
// The right-click menu on a highlight's line on the new look's Demos page (#1111): what
// is otherwise under its arrow or in its demo's own menu. highlight_menu_items.js picks
// the items; the line (highlight_line.js) and demo_menu_actions.js do the work.

import { createContextMenu } from './context_menu.js';
import { copyOfDemo, createDemoFileActions } from './demo_menu_actions.js';
import { tickOffer } from './highlight_line_logic.js';
import { highlightMenuItems } from './highlight_menu_items.js';
import { highlightStartSeconds } from './highlight_time.js';
import { handTickTitle } from './same_highlight_rows.js';
import { clockFloor } from './time_format.js';
import { STRINGS } from './strings.js';

const S = STRINGS.HIGHLIGHTS_SIDE;

/**
 * @param {(demos) => Promise<boolean>} ensureDemoFiles  demo_file_recheck.js's ensurePresent
 * @returns {{ open: (row, opts) => void, close: () => void, closeIfLineGone: () => void }}
 *   open() is on detail_pane.js's `row`. `opts` has its clip (or null); node, the line it
 *   is on, outlined meanwhile; at and byKey, as onMenuAsked tells them; and `on`, what the
 *   line itself does: openInClips(), setTick(on), openNote() and openRange(). closeIfLineGone() after
 *   the list was drawn: on a line that left the page its items would do nothing.
 */
export function createHighlightMenu(ensureDemoFiles) {
  const menu = createContextMenu();
  const file = createDemoFileActions(ensureDemoFiles);
  let line = null;

  function open({ part, streak, rowNum, same }, { clip, node, at, byKey, on }) {
    const time = clockFloor(highlightStartSeconds(streak, part.tickrate));
    const facts = {
      demo: part, streak, clip, time,
      offer: tickOffer(streak, clip),
      tickTitle: handTickTitle(same, streak) || S.TICK_FOR_CAPTURE_TITLE,
    };
    // First, as it closes the one that is open.
    menu.open({
      at,
      items: highlightMenuItems(facts, {
        ...on,
        openInAnalyzer: () => file.openInAnalyzer(part),
        openFolder: () => file.openFolder(part),
        copyTime: () => copyOfDemo(time, S.WHAT_TIME, part),
      }),
      label: STRINGS.CONTEXT_MENU.label(S.numbered(rowNum)),
      focusFirst: byKey,
      onClose() {
        node.classList.remove('context-target');
        line = null;
      },
    });
    line = node;
    node.classList.add('context-target');
  }

  const close = () => menu.close();
  const closeIfLineGone = () => { if (line && !line.isConnected) close(); };
  return { open, close, closeIfLineGone };
}
