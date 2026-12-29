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
  const at = Math.floor(demo.damage?.read_up_to_secs || 0);
  return {
    what: S.what[worse]({ part, clock: at > 0 ? clockFloor(at) : null }),
    which: S.which({ name: fileNameOf(better.path), length: secs === null ? null : clockLong(secs), folder: shortFolder(folderOf(better.path)), repaired }),
  };
}

/**
 * @param {object} copies  queue_covered_demos.js's betterOf(demo), switchCopy(demo) and keepCopy(demo).
 * @param {object} page
 *   focusAfter(): takes the focus once the notice that had it is gone.
 *   onFilled(saysDamage): told, each time the notices are drawn, whether what they say
 *     stands in for the open demo's own damage warning.
 * @returns {{ node: HTMLElement, fill: (demos: object[]) => void }}  fill() has a notice
 *   for each of `demos`, the open ones, that has a better copy.
 */
export function createBetterCopyNotice(copies, { focusAfter, onFilled }) {
  const node = el('div', 'highlights-better-area');
  // Always there, so that what it comes to say is read out.
  const spoken = el('p', 'highlights-unseen');
  spoken.setAttribute('role', 'status');
  const boxes = el('div');
  node.append(spoken, boxes);
  let shown = '';
  let open = [];

  /** Runs `act`, then gives the focus on if the notice it was in went. */
  async function press(act) {
    const hadFocus = node.contains(document.activeElement);
    await act();
    if (hadFocus && [null, document.body].includes(document.activeElement)) focusAfter();
  }

  function notice(demo, words) {
    const box = el('div', 'highlights-better');
    const text = el('div', 'highlights-better-words');
    text.append(el('p', 'highlights-better-what', words.what), el('p', 'highlights-better-which', words.which));
    const swap = button('highlights-control highlights-better-switch', S.SWITCH, { title: S.SWITCH_TITLE });
    const keep = button('highlights-better-keep', S.KEEP, { title: S.KEEP_TITLE });
    // The other copy's file is looked at first, which takes a while on a drive that is
    // asleep. Not `disabled`, which would drop the focus.
    const setBusy = (busy) => {
      swap.textContent = busy ? S.SWITCHING : S.SWITCH;
      [swap, keep].forEach((b) => b.setAttribute('aria-disabled', String(busy)));
    };
    const whenFree = (act) => () => { if (swap.getAttribute('aria-disabled') !== 'true') press(act); };
    swap.addEventListener('click', whenFree(async () => {
      setBusy(true);
      try {
        await copies.switchCopy(demo);
      } finally {
        setBusy(false);
        // Refused, the other copy may be gone, and the notice with it.
        // The new look can have been turned off meanwhile, which took the notice out.
        if (node.isConnected) fill(open);
      }
    }));
    keep.addEventListener('click', whenFree(() => copies.keepCopy(demo)));
    box.append(text, swap, keep);
    return box;
  }

  function fill(demos) {
    open = demos;
    const entries = demos.map((demo) => ({ demo, found: copies.betterOf(demo) })).filter((one) => one.found)
      .map(({ demo, found }) => ({ demo, words: noticeWords(demo, found, demos.length > 1 ? fileNameOf(demo.path) : null) }));
    // The same notices stay: the open demo is drawn again at each mark, which would take
    // the focus off a button here and have the words read out again.
    const now = JSON.stringify(entries.map(({ demo, words }) => [demo.path, words]));
    if (now !== shown) {
      shown = now;
      boxes.replaceChildren(...entries.map(({ demo, words }) => notice(demo, words)));
      spoken.textContent = entries.map(({ words }) => `${words.what} ${words.which}`).join(' ');
    }
    onFilled(demos.length === 1 && entries.length === 1 && !!demos[0].damage);
  }

  return { node, fill };
}
