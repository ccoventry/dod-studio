// Presses a list's ⋯ button, for the specs whose menu closes when a scroll moves its row (context_menu.js).
import { expect } from './fixtures.js';

/** How long each step may look for the button, and the button stay covered, before the next try. */
const TRY = { timeout: 2000 };

/** Where in the list each try after the first puts the button, for one that nothing covers. */
const PLACES = ['center', 'start', 'end'];

/** After two frames the page has heard of a scroll made before them. */
const twoFrames = () => new Promise((done) => { requestAnimationFrame(() => requestAnimationFrame(done)); });

/**
 * Brings `button` into view and presses it with no scroll left to come. When a message at
 * the bottom of the window covers the button, a plain click() scrolls the list another way
 * and presses at once: on a slow machine the page can hear of that scroll after the press,
 * and it closes the menu the press opened. Here a covered button is waited for, then moved.
 * A try that pressed nothing is made again; so is one whose time ran out just after the
 * press, which opens the same menu anew. Once a press has gone through, a menu that
 * closes is not opened again.
 */
export async function pressMenuButton(button) {
  let tries = 0;
  await expect(async () => {
    const block = PLACES[(tries - 1) % PLACES.length];
    if (tries === 0) await button.scrollIntoViewIfNeeded(TRY);
    else await button.evaluate((node, at) => node.scrollIntoView({ block: at }), block, TRY);
    tries += 1;
    await button.evaluate(twoFrames, undefined, TRY);
    await button.click({ ...TRY, scroll: 'none' });
  }).toPass();
}
