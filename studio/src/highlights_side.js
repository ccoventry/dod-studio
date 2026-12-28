// highlights_side.js
// The new look's highlights, the right side of the Demos page, which is only for choosing
// them: the open demo's whole name with what can be done with it on top, a line per
// highlight (highlight_line.js), and at the bottom the way to the Clips page, where the
// chosen ones are captured. The list and the header's buttons are Highlight Details' own
// (detail_pane.js); its header stays in the page, hidden, where the ⋯ and the sidebar's
// Open the game press them.

import { button, el, find, retext } from './shell_nodes.js';
import { collectClips } from './clips_page_logic.js';
import { createContextMenu } from './context_menu.js';
import { lengthSecs, recorderText } from './demos_page_logic.js';
import { wrapAtUnderscores } from './demo_card.js';
import { setDetailLook, tickShownForCapture } from './detail_pane.js';
import { refreshLaunchGuard } from './capture_pane.js';
import { createHighlightLines } from './highlight_line.js';
import { sayInstead } from './instead_words.js';
import { logFrontendEvent } from './ipc_bridge.js';
import { queueRecorderOf } from './master_pane.js';
import { clockLong } from './time_format.js';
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
 * @param {object} app  reviewMode (review_mode.js), getTakeIndex(), and openClips(pick) of
 *   the Clips page (clips_page.js).
 * @returns {{ show: () => void, hide: () => void }}  Each does nothing when the
 *   side is already that way.
 */
export function createHighlightsSide({ reviewMode, getTakeIndex, openClips }) {
  // What hide() undoes, last first; null while hidden.
  let undo = null;
  // The demos listed and what their list is called.
  let shown = { demos: [], name: '' };
  // streak -> its clip, per demo, for those the Clips page lists; read again after a
  // draw and after each change, as a take or a mark may have come since.
  let clips = new Map();

  const clipsOf = (demo) => {
    if (!clips.has(demo)) clips.set(demo, new Map(collectClips([demo], getTakeIndex()).map((clip) => [clip.streak, clip])));
    return clips.get(demo);
  };
  const clipCount = () => shown.demos.reduce((sum, demo) => sum + [...clipsOf(demo).values()].filter((clip) => clip.counted).length, 0);
  const isCapturing = () => !find('#cancel-batch-btn').disabled;
  /** Opens the Clips page on these demos' clips, with `streak`'s open; on all of them for
   *  a demo with none, and while a batch runs, whose clips can be of any demo. */
  function showClips(streak = null) {
    const justThese = streak || (clipCount() && !isCapturing());
    openClips({ paths: justThese ? shown.demos.map((demo) => demo.path) : [], name: shown.name, streak });
  }

  /** Ticks every highlight shown for the next capture, as Select All does today, and says
   *  where the ticks are: they are drawn on the Clips page. */
  function tickAll() {
    const ticked = tickShownForCapture();
    logFrontendEvent(S.tickAllLog(ticked));
    showToast(S.tickedAll(ticked), 'info', TICKED_TOAST_MS, { action: { label: S.OPEN_CLIPS, onClick: () => showClips() } });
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
        { label: S.TICK_ALL, title: S.TICK_ALL_TITLE, disabled: !shown.demos.some((demo) => demo.streaks?.length) && STRINGS.HIGHLIGHTS.EMPTY_NO_STREAKS, onSelect: tickAll },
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
    pane.prepend(header);
    undo.push(() => header.remove(), greyWhileSending(review));
    return ({ demos, name, whole }) => {
      header.hidden = demos.length === 0;
      if (!demos.length) return;
      title.textContent = name;
      wrapAtUnderscores(title);
      facts.textContent = factsText(demos, whole);
      more.title = STRINGS.DEMOS_PAGE.moreFor(name);
      more.setAttribute('aria-label', more.title);
    };
  }

  /** The line at the bottom: where a Keep goes and how many went, or that a batch runs. */
  function buildFoot(pane) {
    const foot = el('div', 'highlights-foot');
    const words = el('p');
    words.setAttribute('aria-live', 'polite');
    foot.append(words, button('highlights-control', S.OPEN_CLIPS, { title: S.OPEN_CLIPS_TITLE, onClick: () => showClips() }));
    pane.append(foot);
    const refresh = () => {
      foot.hidden = !isCapturing() && !shown.demos.some((demo) => demo.streaks?.length);
      words.textContent = isCapturing() ? S.CAPTURING : S.clipsFromHere(clipCount(), shown.demos.length > 1);
    };
    const observer = new MutationObserver(refresh);
    observer.observe(find('#cancel-batch-btn'), { attributeFilter: ['disabled'] });
    undo.push(() => foot.remove(), () => observer.disconnect());
    return refresh;
  }

  function show() {
    if (undo) return;
    undo = [];
    const pane = find('#detail-pane');
    const list = find('#detail-streaks-container');
    const fillHeader = buildHeader(pane);
    const refreshFoot = buildFoot(pane);
    let sayToday;
    reword(() => { sayToday = sayInstead(S.INSTEAD); });
    undo.push(retext(find('#review-covers-select option[value="ticked"]'), S.COVERS_TICKED));
    // A Yes in the game is a Keep that arrives on the Clips page ticked.
    reviewMode.setAnswersLook({
      ended: (keeps) => (keeps ? { more: S.keepsInClips(keeps), action: { label: S.OPEN_CLIPS, onClick: () => openClips({ paths: [] }) } } : {}),
    });
    const lines = createHighlightLines({
      clipOf: (demo, streak) => clipsOf(demo).get(streak) ?? null,
      openInClips: showClips,
      onChange() {
        clips = new Map();
        refreshFoot();
      },
    });
    setDetailLook({
      line: lines.line,
      drawn(view) {
        shown = view;
        clips = new Map();
        fillHeader(view);
        refreshFoot();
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
