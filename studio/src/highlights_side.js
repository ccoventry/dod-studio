// highlights_side.js
// The new look's highlights, the right side of the Demos page, which is only for choosing
// them: the open demo's whole name with what can be done with it on top, a line per
// highlight (highlight_line.js), and at the bottom the way to the Clips page, where the
// chosen ones are captured. The list and the header's buttons are Highlight Details' own
// (detail_pane.js); its header stays in the page, hidden, where the ⋯ and the sidebar's
// Open the game press them.

import { noHighlightsText } from './after_damage_logic.js';
import { button, el, find, retext } from './shell_nodes.js';
import { collectClips } from './clips_page_logic.js';
import { createContextMenu } from './context_menu.js';
import { lengthSecs, recorderText } from './demos_page_logic.js';
import { wrapAtUnderscores } from './wrap_file_name.js';
import { setDetailLook, tickShownForCapture, untickAgain } from './detail_pane.js';
import { refreshLaunchGuard } from './capture_pane.js';
import { createBetterCopyNotice } from './better_copy_notice.js';
import { follow } from './follow.js';
import { createHighlightLines } from './highlight_line.js';
import { createHighlightsFoot } from './highlights_foot.js';
import { sayInstead } from './instead_words.js';
import { logFrontendEvent } from './ipc_bridge.js';
import { queueRecorderOf } from './master_pane.js';
import { clockLong } from './time_format.js';
import { createOpenHint } from './open_hint.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';

const S = STRINGS.HIGHLIGHTS_SIDE;
const TICKED_TOAST_MS = 8000;

/** Who recorded `demos` (one demo, or one half's parts), their map, how long they play
 *  (not said of a half with a part that isn't in the queue, as on its card) and how many
 *  highlights they have. */
function factsText(demos, whole) {
  const [demo] = demos;
  const secs = whole ? lengthSecs(demos) : null;
  const highlights = demos.reduce((sum, { streaks }) => sum + (streaks || []).length, 0);
  return [
    recorderText(demo, demos.map(queueRecorderOf).find(Boolean) ?? null),
    String(demo.map_name || '').trim() || STRINGS.WORKSPACE.GROUP_NO_MAP,
    ...(secs === null ? [] : [clockLong(secs)]),
    STRINGS.DEMOS_PAGE.highlights(highlights),
  ].join(' · ');
}

/** Runs `swap`, which changes the catalog's words (instead_words.js), and has what says
 *  them already say the new ones: the Demo Analyzer's hint and the capture warning. The
 *  lines are drawn again after it. */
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
 * @param {object} app  getDemos(), reviewMode (review_mode.js), getTakeIndex(), copies
 *   (queue_covered_demos.js) for a demo with a better copy, addDemos(paths), which scans
 *   them into the project, and the Clips page's
 *   openClips(pick) and what it knows of the capture batch, `batch` (clips_page.js).
 * @returns {{ show: () => void, hide: () => void }}  Each does nothing when the
 *   side is already that way.
 */
export function createHighlightsSide({ getDemos, reviewMode, getTakeIndex, copies, addDemos, batch, openClips }) {
  // What hide() undoes, last first; null while hidden.
  let undo = null;
  // The demos listed and what their list is called.
  let shown = { demos: [], name: '' };
  // streak -> its clip, per demo, for those the Clips page lists; read again before
  // each draw and after each change, as a take or a mark may have come since.
  let clips = new Map();
  const hint = createOpenHint('highlight', 'highlights-open-hint', S.OPEN_HINT);
  const foot = createHighlightsFoot({ getDemos, batch, openClips: showClips, addDemos });

  const clipsOf = (demo) => {
    if (!clips.has(demo)) clips.set(demo, new Map(collectClips([demo], getTakeIndex()).map((clip) => [clip.streak, clip])));
    return clips.get(demo);
  };
  const clipCount = () => shown.demos.reduce((sum, demo) => sum + [...clipsOf(demo).values()].filter((clip) => clip.counted || clip.waits).length, 0);
  /** Opens the Clips page on these demos' clips, with `streak`'s open; on all of them for
   *  a demo with none, and for a batch, whose clips can be of any demo. */
  function showClips(streak = null) {
    const justThese = streak || (clipCount() && !foot.saysBatch());
    openClips({ paths: justThese ? shown.demos.map((demo) => demo.path) : [], name: shown.name, streak });
  }

  /** Ticks every highlight shown for the next capture, as Select All does today, and says
   *  where the ticks are: they are drawn on the Clips page. */
  function tickAll() {
    const ticked = tickShownForCapture();
    logFrontendEvent(S.tickAllLog(ticked.length));
    const undoTicks = {
      label: STRINGS.HIGHLIGHTS.UNDO,
      onClick: () => logFrontendEvent(S.tickAllUndoneLog(untickAgain(ticked))),
    };
    const open = { label: S.OPEN_CLIPS, onClick: () => showClips() };
    showToast(S.tickedAll(ticked.length), 'info', TICKED_TOAST_MS, { actions: ticked.length ? [undoTicks, open] : [open] });
  }

  function openMenu(toggle, { menu, byKey }) {
    const pressed = (id, label) => {
      const target = find(id);
      return { label, title: target.title, disabled: target.disabled, onSelect: () => target.click() };
    };
    const at = toggle.getBoundingClientRect();
    menu.open({
      at: { x: at.left, y: at.bottom + 4 },
      label: toggle.title,
      focusFirst: byKey,
      items: [
        pressed('#btn-launch-preview', STRINGS.HIGHLIGHTS.LAUNCH_PREVIEW_BUTTON),
        pressed('#view-telemetry-btn', STRINGS.CONTEXT_MENU.OPEN_IN_ANALYZER),
        { separator: true },
        { label: S.TICK_ALL, title: S.TICK_ALL_TITLE, disabled: !shown.demos.some((demo) => demo.streaks?.length) && noHighlightsText(shown.demos), onSelect: tickAll },
      ],
    });
  }

  /** Builds the header into `pane`; the answer fills it with what setDetailLook's `drawn` is told. */
  function buildHeader(pane) {
    const header = el('section', 'highlights-header');
    header.setAttribute('aria-label', S.LABEL);
    const title = el('h2', 'highlights-title');
    const facts = el('p', 'highlights-facts');
    const words = el('div', 'highlights-heading');
    words.append(title, facts);
    // As the row menu's own does, of every part when the demo is a half in parts.
    const review = button('highlights-control highlights-review', STRINGS.CONTEXT_MENU.REVIEW, {
      title: S.REVIEW_TITLE,
      onClick: () => reviewMode.startReview(shown.demos.map((demo) => demo.path), { covers: find('#review-covers-select')?.value }),
    });
    const menu = createContextMenu();
    const more = button('highlights-control highlights-more', '⋯', { onClick: (e) => openMenu(more, { menu, byKey: e.detail === 0 }) });
    more.setAttribute('aria-haspopup', 'menu');
    header.append(words, review, more);
    const better = createBetterCopyNotice(copies, {
      focusAfter: () => review.focus({ preventScroll: true }),
      onFilled: (saysDamage) => pane.classList.toggle('highlights-says-damage', saysDamage),
    });
    pane.prepend(header, better.node);
    undo.push(better.stop, () => [header, better.node].forEach((node) => node.remove()), () => pane.classList.remove('highlights-says-damage'), greyWhileSending(review));
    return ({ demos, name, whole }) => {
      header.hidden = demos.length === 0;
      better.fill(demos);
      if (!demos.length) return;
      title.textContent = name;
      wrapAtUnderscores(title);
      facts.textContent = factsText(demos, whole);
      more.title = STRINGS.DEMOS_PAGE.moreFor(name);
      more.setAttribute('aria-label', more.title);
    };
  }

  function show() {
    if (undo) return;
    undo = [];
    const pane = find('#detail-pane');
    const list = find('#detail-streaks-container');
    const fillHeader = buildHeader(pane);
    const drawFoot = foot.show(pane, undo);
    list.before(hint.node);
    undo.push(() => hint.node.remove());
    const refreshFoot = () => drawFoot({ demos: shown.demos, clips: clipCount });
    // Another demo starts at its top, and not where the last one was read to. Clips can
    // open one too, in the same scrolling pane, so then it waits for this page to show.
    let startAtTop = false;
    const goToTop = () => {
      if (!startAtTop || document.documentElement.dataset.page !== 'demos') return;
      startAtTop = false;
      pane.parentElement.scrollTop = 0;
    };
    undo.push(follow([document.documentElement], { attributeFilter: ['data-page'] }, goToTop));
    let sayToday;
    reword(() => { sayToday = sayInstead(S.INSTEAD); });
    undo.push(retext(find('#review-covers-select option[value="ticked"]'), S.COVERS_TICKED));
    // A Yes in the game is a Keep that arrives on the Clips page ticked.
    reviewMode.setAnswersLook({
      ended: (kept) => (kept.keeps + kept.maybes ? { more: S.answersInClips(kept), action: { label: S.OPEN_CLIPS, onClick: () => openClips({ paths: [] }) } } : {}),
    });
    const lines = createHighlightLines({
      clipOf: (demo, streak) => clipsOf(demo).get(streak) ?? null,
      openInClips: showClips,
      onOpen: hint.opened,
      onChange() {
        clips = new Map();
        refreshFoot();
      },
    });
    setDetailLook({
      list(rows) {
        // Before the lines are drawn: they say what is on the Clips page.
        clips = new Map();
        return lines.list(rows);
      },
      drawn(view) {
        const paths = ({ demos }) => demos.map((demo) => demo.path).join('\n');
        startAtTop ||= paths(view) !== paths(shown);
        shown = view;
        fillHeader(view);
        refreshFoot();
        hint.refresh(view.demos.reduce((sum, demo) => sum + (demo.streaks?.length ?? 0), 0));
        goToTop();
        if (!view.demos.length) list.querySelector('p').textContent = S.EMPTY;
      },
    });
    undo.push(() => {
      reviewMode.setAnswersLook(null);
      reword(sayToday);
      setDetailLook(null);
      if (!shown.demos.length) list.querySelector('p').textContent = STRINGS.HIGHLIGHTS.EMPTY_SELECT_DEMO;
    });
  }

  function hide() {
    if (!undo) return;
    undo.reverse().forEach((step) => step());
    undo = null;
  }

  return { show, hide };
}
