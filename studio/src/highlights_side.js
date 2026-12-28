// highlights_side.js
// The new look's highlights, the right side of the Demos page: the open demo's whole
// name with what can be done with it on top, then how many highlights are ticked,
// then Highlight Details' cards. The cards, their boxes and the header's buttons are
// today's own (detail_pane.js, highlight_card.js), laid out by highlights_side.css, and
// the Review mark is three words (mark_words.js);
// Launch Game stays in its hidden header, where the sidebar's Open the game presses it.

import { borrow, button, el, find, retext } from './shell_nodes.js';
import { lengthSecs, recorderText } from './demos_page_logic.js';
import { wrapAtUnderscores } from './demo_card.js';
import { setDetailLook } from './detail_pane.js';
import { refreshLaunchGuard } from './capture_pane.js';
import { sayInstead } from './instead_words.js';
import { drawMarkWords } from './mark_words.js';
import { queueRecorderOf } from './master_pane.js';
import { clockLong } from './time_format.js';
import { STRINGS } from './strings.js';

const S = STRINGS.HIGHLIGHTS_SIDE;

/** Who recorded `demos` (one demo, or one half's parts), their map and how long they
 *  play: not said of a half with a part that isn't in the queue, as on its card. */
function factsText(demos, whole) {
  const [demo] = demos;
  const secs = whole ? lengthSecs(demos) : null;
  return [
    recorderText(demo, demos.map(queueRecorderOf).find(Boolean) ?? null),
    String(demo.map_name || '').trim() || STRINGS.WORKSPACE.GROUP_NO_MAP,
    ...(secs === null ? [] : [clockLong(secs)]),
  ].join(' · ');
}

/** The cards' ticks in words: of those shown, and any the Player box hides. */
function tickedText(demos, list) {
  const boxes = [...list.querySelectorAll('.streak-select-cb')];
  const ticked = boxes.filter((box) => box.checked).length;
  const all = demos.flatMap((demo) => demo.streaks || []).filter((streak) => streak.selected).length;
  return S.ticked(ticked, boxes.length, all - ticked);
}

/** Runs `swap`, which changes the catalog's words (instead_words.js), and has what says
 *  them already say the new ones: the Demo Analyzer's hint and the bar's warning. The
 *  cards are drawn again after it. */
function reword(swap) {
  const hint = find('#analyzer-tab-content > .analyzer-empty');
  const key = ['EMPTY_PICK_DEMO', 'EMPTY_PICK_DEMO_JS_FALLBACK'].find((name) => STRINGS.ANALYZER[name] === hint?.textContent);
  swap();
  if (key) hint.textContent = STRINGS.ANALYZER[key];
  refreshLaunchGuard();
}

/** Greys `review` while a review is being sent, as the list's own button is, whichever of
 *  them started it; the answer stops that. */
function greyWhileSending(review) {
  const lists = find('#review-highlights-btn');
  let hadFocus = false;
  const follow = () => {
    if (lists.disabled) hadFocus = document.activeElement === review;
    review.disabled = lists.disabled;
    // Greyed, it lost the focus.
    if (!lists.disabled && hadFocus && document.activeElement === document.body) review.focus({ preventScroll: true });
  };
  const observer = new MutationObserver(follow);
  observer.observe(lists, { attributeFilter: ['disabled'] });
  follow();
  return () => observer.disconnect();
}

/**
 * @param {object} app  startReview(paths, { covers }) is review_mode.js's.
 * @returns {{ show: () => void, hide: () => void }}  Each does nothing when the
 *   side is already that way.
 */
export function createHighlightsSide({ startReview }) {
  // What hide() undoes, last first; null while hidden.
  let undo = null;

  /** Builds the header into `pane`; the answer fills it with what setDetailLook's `drawn` is told. */
  function buildHeader(pane, demosNow) {
    const header = el('section', 'highlights-header');
    header.setAttribute('aria-label', S.LABEL);
    const title = el('h2', 'highlights-title');
    const facts = el('p', 'highlights-facts');
    const actions = el('div', 'highlights-actions');
    header.append(title, facts, actions);
    pane.prepend(header);
    const analyzer = find('#view-telemetry-btn');
    undo.push(() => header.remove(), retext(analyzer, STRINGS.CONTEXT_MENU.OPEN_IN_ANALYZER));
    undo.push(borrow(analyzer, actions), borrow(find('#btn-launch-preview'), actions));
    // As the row menu's own does, of every part when the demo is a half in parts.
    const review = button('highlights-review', STRINGS.CONTEXT_MENU.REVIEW, {
      title: S.REVIEW_TITLE,
      onClick: () => startReview(demosNow().map((demo) => demo.path), { covers: find('#review-covers-select')?.value }),
    });
    actions.append(review);
    undo.push(greyWhileSending(review));
    return ({ demos, name, whole }) => {
      header.hidden = demos.length === 0;
      if (!demos.length) return;
      title.textContent = name;
      wrapAtUnderscores(title);
      facts.textContent = factsText(demos, whole);
    };
  }

  function show() {
    if (undo) return;
    undo = [];
    const list = find('#detail-streaks-container');
    let shown = [];
    const fillHeader = buildHeader(find('#detail-pane'), () => shown);
    const words = el('span', 'highlights-ticked');
    words.title = S.TICKED_TITLE;
    const count = () => { words.textContent = tickedText(shown, list); };
    // After the box's own listener, which sets the tick on the highlight.
    list.addEventListener('change', count);
    undo.push(() => list.removeEventListener('change', count));
    // After its buttons for the Tab key, as it is drawn (highlights_side.css).
    undo.push(borrow(find('#capture-summary-strip'), find('#footer-capture-studio')));
    let sayToday;
    reword(() => { sayToday = sayInstead(S.INSTEAD); });
    setDetailLook({
      drawn(view) {
        const { demos } = view;
        shown = demos;
        fillHeader(view);
        if (!demos.length) list.querySelector('p').textContent = S.EMPTY;
        list.querySelector('.highlight-list-bar > label')?.after(words);
        drawMarkWords(list);
        count();
      },
    });
    undo.push(() => {
      words.remove();
      reword(sayToday);
      setDetailLook(null);
      if (!shown.length) list.querySelector('p').textContent = STRINGS.HIGHLIGHTS.EMPTY_SELECT_DEMO;
    });
  }

  function hide() {
    if (!undo) return;
    undo.reverse().forEach((step) => step());
    undo = null;
  }

  return { show, hide };
}
