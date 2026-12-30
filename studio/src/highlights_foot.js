// highlights_foot.js
// The line at the bottom of the new look's Demos page (highlights_side.js), which is the
// way from it to the Clips page: where a Keep goes and how many went, that a capture batch
// runs, and how one ended that nobody has looked at on Clips yet. Under it, when there is
// one, the match's other demo on this PC (match_line.js).

import { button, el } from './shell_nodes.js';
import { endWords } from './clips_batch_words.js';
import { createMatchLine } from './match_line.js';
import { STRINGS } from './strings.js';

const S = STRINGS.HIGHLIGHTS_SIDE;

/** Whether a `batch` that ended is still to be said: `seen` is when the last one ended that
 *  the Clips page showed, and `paths` are the project's demos. One with highlights of none
 *  of them is another project's. One that ended before it had any (cancelled while the demos
 *  were made ready) said so in a message, and nobody could tell whose it was later. */
export function isNews(batch, { seen, paths }) {
  if (!batch || batch.ended === seen) return false;
  return paths.some((path) => batch.uids.some((uid) => uid.startsWith(`${path}#`)));
}

/**
 * @param {object} app  getDemos() the project's, batch what the Clips page knows of the
 *   capture batch (clips_page.js), openClips() for the button, and addDemos(paths) for the
 *   match's other demos.
 * @returns {{ show: (pane, undo) => Function, saysBatch: () => boolean }}  show() puts the
 *   line at the end of `pane` and answers with what draws it: refresh({ demos, clips }) with
 *   the demos listed and a function that counts their clips. saysBatch(): whether the line
 *   is about a batch, running or ended.
 */
export function createHighlightsFoot({ getDemos, batch, openClips, addDemos }) {
  // When the batch ended whose end was there to see on the Clips page.
  let seen = null;
  let refresh = null;
  batch.onNews(() => refresh?.());

  function batchText() {
    if (batch.isRunning()) return S.CAPTURING;
    const last = batch.last();
    if (document.documentElement.dataset.page === 'clips') seen = last?.ended ?? seen;
    return isNews(last, { seen, paths: getDemos().map(({ path }) => path) }) ? S.batchEnded(endWords({ batch: last, renders: null })) : '';
  }

  function show(pane, undo) {
    let shown = { demos: [], clips: () => 0 };
    const foot = el('div', 'highlights-foot');
    const words = el('p');
    words.setAttribute('aria-live', 'polite');
    const toClips = button('highlights-control', S.OPEN_CLIPS, { title: S.OPEN_CLIPS_TITLE, onClick: () => openClips() });
    const match = createMatchLine({ getDemos, addDemos }, {
      onChange: () => refresh?.(),
      // Open Clips isn't there for a demo with no highlights.
      focusAfter: () => (toClips.hidden ? pane.querySelector('.highlights-review') : toClips)?.focus({ preventScroll: true }),
    });
    foot.append(words, toClips, match.node);
    pane.append(foot);
    refresh = (now = shown) => {
      shown = now;
      const ofBatch = batchText();
      const hasClips = !!ofBatch || shown.demos.some((demo) => demo.streaks?.length);
      const hasMatch = match.fill(shown.demos);
      foot.hidden = !hasClips && !hasMatch;
      [words, toClips].forEach((node) => { node.hidden = !hasClips; });
      const text = ofBatch || S.clipsFromHere(shown.clips(), shown.demos.length > 1);
      // The same words again would be read out again.
      if (hasClips && words.textContent !== text) words.textContent = text;
    };
    const observer = new MutationObserver(() => refresh?.());
    observer.observe(document.documentElement, { attributeFilter: ['data-page'] });
    // It lies over the page's end, so what takes the focus is scrolled clear of it.
    const scroller = pane.parentElement;
    const height = new ResizeObserver(() => scroller.style.setProperty('--highlights-foot', `${foot.offsetHeight}px`));
    height.observe(foot, { box: 'border-box' });
    undo.push(() => { refresh = null; }, () => foot.remove(), () => observer.disconnect(), () => {
      height.disconnect();
      scroller.style.removeProperty('--highlights-foot');
    });
    return refresh;
  }

  return { show, saysBatch: () => !!batchText() };
}
