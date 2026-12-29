// setup_line.js
// The new look's line on Demos while Setup isn't finished: what is missing, of the steps
// this person's answer needs (setup_use.js), and a way there. It stands above the demos,
// where today's look has a checklist in their place (setup_card.js).

import { STRINGS } from './strings.js';
import { button, el } from './shell_nodes.js';

/** What the line names: the needed steps that aren't done, in order. */
const missingSteps = (checklist) => checklist.steps.filter((s) => s.required && !s.done && s.key !== 'use').map((s) => s.key);

/**
 * Draws the line into `container` (#setup-card), or hides it when nothing is missing.
 * A redraw that says the same leaves the button, and the keyboard on it, alone.
 * @param {() => void} open  opens Setup
 */
export function renderSetupLine(container, checklist, open) {
  const S = STRINGS.SETUP_PAGE;
  const missing = missingSteps(checklist);
  container.hidden = !missing.length;
  if (!missing.length) {
    container.replaceChildren();
    return;
  }
  const text = S.unfinished(missing.map((key) => S.MISSING[key]));
  if (container.querySelector('.setup-line-text')?.textContent === text) return;
  container.replaceChildren(
    el('span', 'setup-line-text', text),
    button('page-link setup-line-open', STRINGS.SETUP.OPEN_SETUP, { onClick: open }),
  );
}
