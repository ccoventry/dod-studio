// clip_capture_again.js
// Beside "Takes and renders" in an open clip on the new look's Clips page
// (clip_details.js): Capture again for that clip, with the settings it will use and Change
// for them. The button is the clip's ⋯ menu's own item (clip_menu.js), so both make the same
// checks and are off for the same reasons.

import { captureSetup } from './capture_summary_ui.js';
import { openCaptureSettings } from './clips_capture_line.js';
import { captureLine, captureWith } from './clips_capture_words.js';
import { button, el } from './shell_nodes.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CLIPS_PAGE;

/** `itemOf()` is the menu's item as it is now: `{ label, title, disabled, onSelect }`. Each
 *  button's data-key keeps its focus when the takes beside it are drawn anew. */
export function buildCaptureAgain(itemOf) {
  const node = el('div', 'clip-takes-capture');
  const words = el('span', 'clip-takes-with');
  const change = button('clips-text-btn', S.CHANGE, { title: S.CHANGE_CAPTURE_TITLE, onClick: openCaptureSettings });
  change.dataset.key = '|change';
  const capture = button('clips-control', undefined, {
    onClick() {
      const item = itemOf();
      if (item.disabled) refresh();
      else item.onSelect();
    },
  });
  capture.dataset.key = '|capture';
  node.append(words, change, capture);

  function refresh() {
    const { label, title, disabled } = itemOf();
    if (capture.textContent !== label) capture.textContent = label;
    capture.title = disabled || title;
    // Greyed but still there for the keyboard and its tooltip, which says why.
    capture.setAttribute('aria-disabled', String(!!disabled));
    const setup = captureSetup();
    if (!setup) return;
    words.textContent = captureWith(setup);
    words.title = captureLine(setup).title;
  }

  return { node, refresh };
}
