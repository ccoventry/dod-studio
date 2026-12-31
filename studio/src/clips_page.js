// clips_page.js
// The new look's Clips page, in the Render tab's place: every clip of the project with
// what comes next for it, from its capture to its video. A header with the tabs, the
// menus and the one main button; the running batch, or how the last one ended
// (clips_batch_strip.js); search and filters; the list (clips_table.js) under its tick
// bar; and a line that says how the clips are captured. Today's render list stays whole on
// the page, behind "Render list" in the ⋯ menu. The highlights are the project's own and
// the renders the Render tab's, so nothing here is kept twice. Off, everything is back
// where it was.

import { listen } from '@tauri-apps/api/event';
import { BYTES_PER_GB, renderSizeText } from './byte_size.js';
import { borrow, button, el, find } from './shell_nodes.js';
import { createCaptureHistory } from './capture_history.js';
import { createClipDetails } from './clip_details.js';
import { createFoldedTakes } from './clip_takes_folded.js';
import { createTakesTable } from './clip_takes_table.js';
import { cancelRenders, createClipMenu } from './clip_menu.js';
import { CLIP_ACTION } from './clip_view.js';
import { refreshClipNamePreview } from './clip_name_ui.js';
import { createClipsBatch } from './clips_batch.js';
import { buildBatchStrip } from './clips_batch_strip.js';
import { buildCaptureLine } from './clips_capture_line.js';
import { buildClipsFilters, buildTabs } from './clips_filters.js';
import { buildClipsMenus, buildWorkStrip } from './clips_menus.js';
import { askForMissing } from './capture_needs.js';
import { CLIP_TABS, isMaybe, isUnderTab, MAYBE_TAB, passesFilters, RUN, sortClips, takeFolderOf } from './clips_page_logic.js';
import { buildClipsRun } from './clips_run.js';
import { createClipsSource } from './clips_source.js';
import { createClipsTable } from './clips_table.js';
import { buildClipsTickBar } from './clips_tick_bar.js';
import { refreshLaunchGuard } from './capture_pane.js';
import { locateRenderedVideos, revealInExplorer, takeCaptureStates, takeFolderSizes } from './ipc_bridge.js';
import { areAllForBlender, deleteNotes, stayingNotes, takesToDelete } from './clip_takes.js';
import { deleteTakes, renderJobs, renderTakes } from './render_pane.js';
import { createOpenHint } from './open_hint.js';
import { watchRenderStarts } from './render_queue.js';
import { isSkipped } from './take_index.js';
import { captureOf } from './take_record.js';
import { TRY_BUSY_EVENT } from './watch_in_game_logic.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CLIPS_PAGE;

/** page_shell.js's name for this page, on the root while it is open. */
const PAGE = 'clips';

/** On the root while the render list is shown in the clips' place, while it has rows,
 *  and while no clip is ticked (clips_page.css). */
const RENDER_LIST = 'clips-render-list';
const HAS_RENDERS = 'clips-has-renders';
const NONE_TICKED = 'clips-none-ticked';

const openDemos = () => find('.capture-detail-subtab-btn[data-capture-subtab="highlights"]').click();

/** The table: its tick bar, the list that scrolls under it, and what an empty one says,
 *  with the way out of it. `buildBar(table)` puts the tick bar in, `hint` is the line over
 *  the first clip. */
function buildTable(parent, { buildBar, hint, clearFilters }) {
  const table = el('div', 'clips-table');
  const bar = buildBar(table);
  const scroller = el('div', 'clips-scroll');
  const list = el('div', 'clips-list');
  const empty = el('div', 'clips-empty');
  const words = el('p');
  const clear = button('clips-text-btn', S.CLEAR_FILTERS, { onClick: clearFilters });
  const add = button('clips-text-btn', S.ADD_CLIPS, { title: S.ADD_CLIPS_TITLE, onClick: openDemos });
  empty.append(words, clear, add);
  scroller.append(hint, list, empty);
  table.append(scroller);
  parent.append(table);
  return {
    list, bar,
    /** `why` nothing is listed, or null; `filtered`: a search or a filter leaves clips out;
     *  `none`: the project has no clip at all. */
    sayEmpty(why, { filtered, none }) {
      empty.hidden = !why;
      words.textContent = why ?? '';
      clear.hidden = !filtered;
      add.hidden = !none;
    },
  };
}

/** The line under the list: how many clips and how they are captured, or in the render
 *  list's place the way back and Scan for Takes. */
function buildFoot(parent, { undo, onBack }) {
  const foot = el('div', 'clips-foot');
  parent.append(foot);
  const total = el('span', 'clips-total');
  foot.append(total, button('clips-text-btn clips-back', S.BACK_TO_CLIPS, { onClick: onBack }));
  undo.push(() => foot.remove(), borrow(find('#scan-render-btn'), foot));
  buildCaptureLine(foot, undo);
  return (words) => { total.textContent = words; };
}

/** `work` once per frame, however often it is asked for: a render's news comes several
 *  times a second, and one change to the project can be heard of twice. */
function oncePerFrame(work) {
  let waiting = false;
  return () => {
    if (waiting) return;
    waiting = true;
    requestAnimationFrame(() => { waiting = false; work(); });
  };
}

/** Runs `work` at each change of the element `selector` names, until undone. */
function follow(selector, options, { work, undo }) {
  const observer = new MutationObserver(work);
  observer.observe(find(selector), options);
  undo.push(() => observer.disconnect());
}

/**
 * @param {object} app  getDemos(), getTakeIndex(), getProjectTeams(), markDirty() for a
 *   change to the project, queue (queue_state.js) and sameHighlights
 *   (queue_same_highlights.js), whose drawings show the changes made here.
 * @returns {{ show: () => void, hide: () => void, openOn: Function, batch: object }}  The
 *   first two do nothing when the page is already that way. openOn({ paths, name, streak }) opens it
 *   with only those demos' clips, all for no paths, and with `streak`'s details open.
 *   batch is the capture batch for the other pages, the look on or off: isRunning(), no
 *   test's; last(), clips_batch.js's result(); and onNews(listener).
 */
export function createClipsPage({ getDemos, getTakeIndex, getProjectTeams, markDirty, queue, sameHighlights }) {
  const root = document.documentElement;
  const drawSoon = oncePerFrame(draw);
  const stripSoon = oncePerFrame(() => { if (open) parts.batch.refresh(); });
  const listeners = []; // batch.onNews()'s
  const batch = createClipsBatch({
    onNews({ rows }) {
      (rows ? drawSoon : stripSoon)();
      listeners.forEach((listener) => listener());
    },
  });
  const source = createClipsSource({ getDemos, getTakeIndex, getProjectTeams, batch });
  // A take has two at once with Separate HUD.
  const runningOf = (key) => renderJobs().filter((job) => job.take_key === key && job.current_attempt != null).map((job) => job.current_attempt);
  // How often Studio deleted takes: a take's rows go before its folder does, so an open
  // clip looks at the disk again after that too.
  let deletes = 0;
  const lookAgain = () => {
    deletes += 1;
    foldedTakes.forgetSizes();
    drawSoon();
  };
  listen('takes_deleted', lookAgain).catch((err) => console.error('Failed to register takes_deleted listener (Clips page):', err));
  const listState = (key) => [source.byTake().get(key)?.length ?? 0, runningOf(key), deletes];
  const foldedTakes = createFoldedTakes({ sizesOf: takeFolderSizes, formatSize: (bytes) => renderSizeText(bytes, bytes < 10 * BYTES_PER_GB ? 1 : 0), deleteOf });
  const takesTable = createTakesTable({ reveal: revealInExplorer, runningOf, workOf: source.workOf, onAction: takeAction, foldedTakes });
  const history = createCaptureHistory({
    getTakeIndex, getDemos, fetchStates: takeCaptureStates, locateVideos: locateRenderedVideos, reveal: revealInExplorer,
    drawLines: takesTable.draw,
  });
  const hint = createOpenHint('clip', 'clips-open-hint', S.OPEN_HINT);
  // What hide() undoes, last first; null while hidden.
  let undo = null;
  // The page's parts, each made by show().
  let parts = null;
  let tab = '';
  // What Show just these cut the list down to, `{ uids, first }`, or null. Those of
  // `first` are at the top: they are what is left to do.
  let only = null;
  let shown = [];
  // Whether it is the page in the window, and not only there to open.
  let open = false;
  // Today's drawings of the highlights are behind what was changed here: drawn again once
  // the page is left, not at every tick.
  let behind = false;
  // What openOn() asked for, until the window is here.
  let wanted = null;
  let drawing = false;
  let drawAgain = false;

  /** The clips the filters and the tab let through, with the open one: an edit that no
   *  longer matches must not take it away. */
  function inList(all, passing) {
    const kept = parts.rows.openStreak();
    const listed = new Set(passing.filter(isListed));
    return all.filter((clip) => listed.has(clip) || clip.streak === kept);
  }

  /** Whether the tab lists `clip`. What a batch left is all of it in sight. */
  const isListed = (clip) => (only && !tab) || isUnderTab(clip, tab);

  const passes = (clip) => (!only || only.uids.has(clip.uid)) && passesFilters(clip, parts.filters.value());

  /** Cuts the list down to a batch's clips, all of them in sight; null: no longer. */
  function showOnly(wanted) {
    only = wanted;
    if (only) {
      tab = '';
      parts.filters.empty();
    }
    filtered();
  }

  /** Draws what is known now: after a tick or a render's news. A box taken out of the
   *  page as it is typed in says so at once, and that change asks for a draw inside this
   *  one: it is drawn after it. */
  function draw() {
    if (drawing) drawAgain = true;
    if (!open || drawing) return;
    drawing = true;
    try {
      do {
        drawAgain = false;
        drawOnce();
      } while (drawAgain);
    } finally {
      drawing = false;
    }
  }

  function drawOnce() {
    source.readRenders();
    const all = source.all();
    parts.filters.refresh(all);
    const passing = all.filter(passes);
    parts.drawTabs(passing, tab, all.some((clip) => isUnderTab(clip, MAYBE_TAB)));
    shown = sortClips(inList(all, passing), parts.filters.sort(), getTakeIndex());
    if (only) shown = [...shown.filter(({ uid }) => only.first.has(uid)), ...shown.filter(({ uid }) => !only.first.has(uid))];
    parts.rows.draw(shown, source.viewOf);
    hint.refresh(shown.length);
    const filtered = !!only || parts.filters.isOn();
    parts.table.sayEmpty(shown.length ? null : whyEmpty(all, passing, filtered), { filtered: filtered && all.length > 0, none: !all.length });
    parts.table.bar.refresh();
    parts.run.refresh();
    parts.batch.refresh();
    parts.drawFoot(footWords(all));
    root.classList.toggle(HAS_RENDERS, renderJobs().length > 0);
    root.classList.toggle(NONE_TICKED, source.ticked().length === 0);
  }

  /** Why the list is empty, in words. */
  function whyEmpty(all, passing, filtered) {
    if (!all.length) return S.EMPTY;
    if (!tab && passing.length) return filtered ? S.MATCH_MAYBES : S.ONLY_MAYBES;
    return filtered ? S.NONE_MATCH : S.noneUnder(CLIP_TABS.find(({ id }) => id === tab).label);
  }

  /** How many clips there are, and how many of them are shown. */
  function footWords(all) {
    if (tab === MAYBE_TAB) return S.maybesShown(shown.filter(isMaybe).length);
    const counted = (clips) => clips.filter((clip) => clip.counted).length;
    const waiting = all.filter((clip) => clip.waits && isMaybe(clip)).length;
    const uncounted = all.filter((clip) => !clip.counted && !clip.waits);
    const skipped = uncounted.filter(({ streak, keys }) => isSkipped(streak) && keys.length).length;
    return S.clipsShown(counted(shown), counted(all), { skipped, left: uncounted.length - skipped, waiting });
  }

  /** After another tab or filter was picked: an open clip it leaves out closes. */
  function filtered() {
    const streak = parts.rows.openStreak();
    const clip = source.all().find((one) => one.streak === streak);
    if (clip && !(passes(clip) && isListed(clip))) parts.rows.close();
    draw();
  }

  /** Reads the project again, then draws. */
  function collect() {
    if (!open) return;
    source.collect();
    draw();
  }

  /** Today's drawings of the highlights, after what was changed here. */
  function redrawToday() {
    behind = false;
    queue.renderQueue();
    queue.redrawSelected();
  }

  /** A tick or an edit made here, or its Undo, whose toast can outlast the page. */
  function changed() {
    markDirty();
    refreshLaunchGuard();
    refreshClipNamePreview();
    if (!open) {
      redrawToday();
      return;
    }
    source.keepAll();
    behind = true;
    collect();
  }

  /** `run()` renders `n` takes, after asking for the clip folder where there is none. */
  const toRender = (n, run) => askForMissing({ mode: RUN.RENDER, label: STRINGS.CAPTURE_NEEDS.render(n), run });
  const render = (takes) => toRender(takes.length, () => renderTakes(takes, draw));
  const finish = (takes) => toRender(takes.length, () => renderTakes(takes, draw, captureOf(getTakeIndex(), takes[0].key)));

  /** What a take's own button in an open clip does. */
  function takeAction(key, id) {
    const jobs = source.byTake();
    if (id === CLIP_ACTION.CANCEL) cancelRenders(jobs.get(key) ?? []);
    else render([takeFolderOf(getTakeIndex(), [key], jobs)]);
  }

  /** Delete for some takes of the open clip, as the tick bar's: why it can't start, or '',
   *  and the start of it. */
  function deleteOf(keys) {
    const jobs = renderJobs();
    const byTake = source.byTake();
    const { folders, rendering } = takesToDelete([{ keys }], { byTake, jobs });
    // Looked at again however it ended: one that failed part way says no take is deleted.
    const run = async () => {
      const clip = source.all().filter(({ streak }) => streak === parts.rows.openStreak());
      const takeIndex = getTakeIndex();
      await deleteTakes(folders, [...deleteNotes(clip, folders, { jobs, takeIndex, all: source.all() }), ...stayingNotes(keys, folders, { byTake, takeIndex })]);
      lookAgain();
    };
    const never = areAllForBlender(keys, getTakeIndex()) ? S.BLENDER_NOT_DELETED : S.NEEDS_SCAN;
    return { off: folders.length ? '' : (rendering ? S.TAKE_IN_RENDER : never), run };
  }

  function showInDemos({ demo }) {
    const at = getDemos().indexOf(demo);
    if (at >= 0) queue.select(demo, at);
    behind = true;
    openDemos();
  }

  /** Shows what openOn() asked for: whatever the page was cut down to before is over. */
  function showWanted() {
    if (!open || !wanted) return;
    const { paths, name, streak } = wanted;
    wanted = null;
    only = null;
    tab = '';
    root.classList.remove(RENDER_LIST);
    const all = source.all();
    parts.filters.pickDemos({ paths, name }, all);
    // Its own tab, or the one all of the demo's clips are under.
    const asked = all.filter((clip) => (streak ? clip.streak === streak : passes(clip)));
    if (asked.length && asked.every((clip) => clip.waits)) tab = MAYBE_TAB;
    if (streak) parts.rows.openOn(streak);
    else parts.rows.close();
    draw();
  }

  function openOn(pick) {
    // Pressed in a toast from before the look was off, it opens today's page.
    wanted = undo && pick;
    // As the sidebar opens it (page_shell.js): today's buttons, the outer one first.
    ['.nav-tab-btn[data-nav="workspace"]', '.capture-detail-subtab-btn[data-capture-subtab="render"]'].forEach((bar) => find(bar).click());
    showWanted();
  }

  function build() {
    const panel = find('#render-studio-panel');
    const page = el('div', 'clips-page');
    panel.prepend(page);
    undo.push(() => page.remove());
    const header = el('div', 'clips-header');
    page.append(header);
    header.append(el('h1', 'clips-title', STRINGS.NEW_UI.PAGES.CLIPS));
    const drawTabs = buildTabs(header, (id) => { tab = id; filtered(); });
    const switchList = () => { root.classList.toggle(RENDER_LIST); draw(); };
    const more = buildClipsMenus(header, () => (root.classList.contains(RENDER_LIST)
      ? { label: S.BACK_TO_CLIPS, onSelect: switchList }
      : { label: S.renderList(renderJobs().length), title: S.RENDER_LIST_TITLE, onSelect: switchList }));
    const run = buildClipsRun(header, { getTicked: source.ticked, viewOf: source.viewOf, render, undo });
    const batchStrip = buildBatchStrip(page, { news: batch, source, render, finish, only: { get: () => only, set: showOnly } });
    const filters = buildClipsFilters(page, filtered);
    const strip = buildWorkStrip(page, undo);
    const table = buildTable(page, {
      buildBar: (parent) => buildClipsTickBar(parent, {
        source, getShown: () => shown, getTakeIndex, same: sameHighlights, onTick: changed, renderJobs, deleteTakes, undo,
      }),
      hint: hint.node,
      // Its button is gone with that.
      clearFilters: () => { only = null; filters.clear(); filters.focus(); },
    });
    const notesFor = (clip, folder) => deleteNotes([clip], [folder], { jobs: renderJobs(), takeIndex: getTakeIndex(), all: source.all() });
    const menu = createClipMenu({ jobsOf: source.jobsOf, render, notesFor, showInDemos });
    const rows = createClipsTable(table.list, {
      details: createClipDetails({ same: sameHighlights, getTakeIndex, getProjectTeams, history, takesTable, listState, thumbOf: source.thumbOf, showInDemos,
        captureItem: (clip) => menu.captureItem(clip, source.viewOf(clip)), onEdit: changed }),
      onOpen: hint.opened,
      same: sameHighlights,
      onTick: changed,
      onAction: (clip, id) => menu.run(clip, source.viewOf(clip), id),
      onMenu: (clip, where) => menu.open(clip, source.viewOf(clip), where),
    });
    const drawFoot = buildFoot(panel, { undo, onBack: () => { switchList(); more.focus(); } });
    return { drawTabs, run, batch: batchStrip, filters, strip, table, rows, drawFoot };
  }

  /** The window came to the page, or left it. */
  function turn(now) {
    if (now === open) return;
    open = now;
    if (open) {
      // A watch in the game shows its steps in Highlight Details, or here while this is
      // open; a batch, its bar and lines in the bottom bar.
      const back = [borrow(find('#watch-progress'), parts.strip), parts.batch.borrowLines()];
      parts.giveBack = () => back.forEach((giveBack) => giveBack());
      collect();
      showWanted();
      return;
    }
    parts.giveBack();
    parts.rows.close();
    only = null;
    source.letGo();
    root.classList.remove(RENDER_LIST, HAS_RENDERS, NONE_TICKED);
    if (behind) redrawToday();
  }

  function show() {
    if (undo) return;
    undo = [];
    parts = build();
    // As the sidebar's card (page_shell.js): these are written at every change to the project.
    const project = { work: oncePerFrame(collect), undo };
    follow('#session-file-indicator', { childList: true }, project);
    follow('#demo-list-footer', { childList: true }, project);
    // Drawn again with the queue, so also when a look at the demos' files found one gone or
    // back, which is no change to the project.
    follow('#master-demo-table-body', { childList: true }, project);
    // The Render tab draws its rows at each word from the renders, their pictures and checks.
    const renders = oncePerFrame(draw);
    follow('#render-jobs-tbody', { childList: true, subtree: true }, { work: renders, undo });
    undo.push(watchRenderStarts(renders));
    // Its clock redraws it every second, and the time left in the strip with it.
    follow('#batch-status', { childList: true }, { work: stripSoon, undo });
    // These change as a batch is checked, runs and ends, which an open clip's Capture again
    // follows; the strip has its settings.
    ['#start-capture-btn', '#cancel-batch-btn'].forEach((id) => follow(id, { attributeFilter: ['disabled'] }, { work: drawSoon, undo }));
    follow('#capture-summary-strip', { childList: true }, { work: drawSoon, undo });
    document.addEventListener(TRY_BUSY_EVENT, drawSoon);
    undo.push(() => document.removeEventListener(TRY_BUSY_EVENT, drawSoon));
    const look = () => turn(root.dataset.page === PAGE);
    follow(':root', { attributeFilter: ['data-page'] }, { work: look, undo });
    // The arrow keys open the next demo from anywhere on the Studio tab (master_pane.js);
    // here they scroll, or move in the box they are in.
    const keepArrows = (e) => { if (open && ['ArrowUp', 'ArrowDown'].includes(e.key)) e.stopPropagation(); };
    document.addEventListener('keydown', keepArrows);
    undo.push(() => document.removeEventListener('keydown', keepArrows), () => turn(false));
    look();
  }

  function hide() {
    if (!undo) return;
    const steps = undo.reverse();
    undo = null;
    wanted = null;
    steps.forEach((step) => step());
  }

  return {
    show, hide, openOn,
    batch: {
      isRunning: () => !!batch.run() && !batch.run().test,
      last: batch.result,
      onNews: (listener) => listeners.push(listener),
    },
  };
}
