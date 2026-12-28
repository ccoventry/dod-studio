// better_copy_notice.js
// The new look's one line over an open demo's highlights when the project has a better
// copy of it (better_copy.js, #1584): that this copy is damaged or shorter, which the
// other one is and where, "Switch to it" and "Keep this one". Not there otherwise.

import { button, el } from './shell_nodes.js';
import { lengthSecs } from './demos_page_logic.js';
import { fileNameOf, folderOf, shortFolder } from './path_display.js';
import { clockFloor, clockLong } from './time_format.js';
import { STRINGS } from './strings.js';

const S = STRINGS.BETTER_COPY;

/** What the notice says of `demo`, `found` being betterCopyOf's answer: `{ what, which }`.
 *  `part` is its file's name when it is one of several listed. */
export function noticeWords(demo, { better, worse, repaired }, part = null) {
  const secs = lengthSecs([better]);
  return {
    what: S.what[worse]({ part, clock: clockFloor(demo.damage?.read_up_to_secs || 0) }),
    which: S.which({ name: fileNameOf(better.path), length: secs === null ? null : clockLong(secs), folder: shortFolder(folderOf(better.path)), repaired }),
  };
}

/**
 * @param {object} copies  queue_covered_demos.js's betterOf(demo), switchCopy(demo) and keepCopy(demo).
 * @returns {(area: HTMLElement, demos: object[]) => boolean}  Fills `area` with a notice for
 *   each of `demos`, the open ones, that has a better copy, and hides it when none has.
 *   Answers whether what it says stands in for the open demo's own damage warning.
 */
export function createBetterCopyNotice(copies) {
  let shown = '';

  function notice(demo, words) {
    const box = el('div', 'highlights-better');
    box.setAttribute('role', 'status');
    const text = el('div', 'highlights-better-words');
    const which = el('p', 'highlights-better-which', words.which);
    text.append(el('p', 'highlights-better-what', words.what), which);
    const swap = button('highlights-control highlights-better-switch', S.SWITCH, {
      title: S.SWITCH_TITLE,
      onClick: async () => {
        swap.disabled = true;
        await copies.switchCopy(demo);
        swap.disabled = false;
      },
    });
    const keep = button('highlights-better-keep', S.KEEP, { title: S.KEEP_TITLE, onClick: () => copies.keepCopy(demo) });
    box.append(text, swap, keep);
    return box;
  }

  return (area, demos) => {
    const found = demos.map((demo) => ({ demo, found: copies.betterOf(demo) })).filter((one) => one.found);
    const entries = found.map((one) => ({ demo: one.demo, words: noticeWords(one.demo, one.found, demos.length > 1 ? fileNameOf(one.demo.path) : null) }));
    // The same notices stay: the open demo is drawn again at each mark, which would take
    // the focus off a button here and have the words read out again.
    const now = JSON.stringify(entries.map(({ demo, words }) => [demo.path, words]));
    if (now !== shown || area.childElementCount !== entries.length) area.replaceChildren(...entries.map(({ demo, words }) => notice(demo, words)));
    shown = now;
    area.hidden = entries.length === 0;
    return demos.length === 1 && entries.length === 1 && !!demos[0].damage;
  };
}
