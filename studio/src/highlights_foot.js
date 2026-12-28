// highlights_foot.js
// The line at the bottom of the new look's Demos page (highlights_side.js), which is the
// way from it to the Clips page: where a Keep goes and how many went, that a capture batch
// runs, and how one ended that nobody has looked at on Clips yet.

import { button, el, find } from './shell_nodes.js';
import { lastBatch, onLastBatch } from './batch_results.js';
import { endWords } from './clips_batch_words.js';
import { STRINGS } from './strings.js';

const S = STRINGS.HIGHLIGHTS_SIDE;

/**
 * @param {object} app  getDemos() the project's, and openClips() for its button.
 * @returns {{ show: (pane, undo) => Function, saysBatch: () => boolean }}  show() puts the
 *   line at the end of `pane` and answers with what draws it: refresh({ demos, clips }) with
 *   the demos listed and a function that counts their clips. saysBatch(): whether the line
 *   is about a batch, running or ended.
 */
export function createHighlightsFoot({ getDemos, openClips }) {
  // When the batch ended whose end was there to see on the Clips page.
  let seen = null;
  let refresh = null;
  onLastBatch(() => refresh?.());

  const isRunning = () => !find('#cancel-batch-btn').disabled;

  /** The last batch, until Clips was opened after it. One with no highlight of this
   *  project is another project's. */
  function news() {
    const batch = lastBatch();
    if (document.documentElement.dataset.page === 'clips') seen = batch?.ended ?? seen;
    if (!batch || batch.ended === seen) return null;
    const uids = (batch.rows ?? []).flatMap((row) => row.uids);
    const isOurs = !uids.length || getDemos().some(({ path }) => uids.some((uid) => uid.startsWith(`${path}#`)));
    return isOurs ? batch : null;
  }

  function batchText() {
    if (isRunning()) return S.CAPTURING;
    const batch = news();
    return batch ? S.batchEnded(endWords({ batch, renders: null })) : '';
  }

  function show(pane, undo) {
    let shown = { demos: [], clips: () => 0 };
    const foot = el('div', 'highlights-foot');
    const words = el('p');
    words.setAttribute('aria-live', 'polite');
    foot.append(words, button('highlights-control', S.OPEN_CLIPS, { title: S.OPEN_CLIPS_TITLE, onClick: () => openClips() }));
    pane.append(foot);
    refresh = (now = shown) => {
      shown = now;
      const ofBatch = batchText();
      foot.hidden = !ofBatch && !shown.demos.some((demo) => demo.streaks?.length);
      const text = ofBatch || S.clipsFromHere(shown.clips(), shown.demos.length > 1);
      // The same words again would be read out again.
      if (!foot.hidden && words.textContent !== text) words.textContent = text;
    };
    const observer = new MutationObserver(() => refresh?.());
    observer.observe(find('#cancel-batch-btn'), { attributeFilter: ['disabled'] });
    observer.observe(document.documentElement, { attributeFilter: ['data-page'] });
    undo.push(() => { refresh = null; }, () => foot.remove(), () => observer.disconnect());
    return refresh;
  }

  return { show, saysBatch: () => !!batchText() };
}
