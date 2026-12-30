// page_off.js
// A page this version has switched off: its button in the top bar, and its line in
// the new look's sidebar, stay where they are, grey, and say why. `aria-disabled`
// and not `disabled`, which would take no keyboard focus and show no tooltip;
// nav.js (`isPageOff`) opens no page whose top tab has it.

import { addTooltip } from './info_tooltip.js';
import { STRINGS } from './strings.js';

/** Draws `button` as switched off, with `reason` on hover, on keyboard focus and
 *  for a screen reader. `wordClass` styles the small word after its name. */
export function drawPageOff(button, reason, wordClass = 'page-off-word') {
  button.classList.add('page-off');
  button.setAttribute('aria-disabled', 'true');
  button.setAttribute('aria-description', reason);
  // The tooltip takes the place of the browser's own, which the keyboard never shows.
  button.removeAttribute('title');
  const word = document.createElement('span');
  word.className = wordClass;
  word.textContent = STRINGS.NAV.PAGE_OFF_WORD;
  button.append(' ', word);
  addTooltip(button, reason);
}

/** A top tab's name, without the word `drawPageOff` added after it. */
export function nameOfTab(button) {
  const word = button.querySelector('.page-off-word')?.textContent ?? '';
  return button.textContent.slice(0, button.textContent.length - word.length).trim();
}
