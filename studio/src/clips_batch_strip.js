// clips_batch_strip.js
// The strip over the new look's clip list while a batch captures or renders, and the line
// it becomes when one ends: what is being done, how far it is, how to stop it, then what
// came of it and the way to do the rest. What Studio's own lines and warnings say of a
// batch in the bottom bar is moved in here while the page is open, and shown where the
// strip doesn't say it already.

import { finishAfterBatchInEffect } from './capture_in_effect.js';
import { askForMissing } from './capture_needs.js';
import { captureJust, isCaptureBusy } from './capture_pane.js';
import { againLabel, captureWords, endWords, renderCounts, renderWords } from './clips_batch_words.js';
import { cancelQueuedRenderJobs, cancelRenderJobs, logFrontendEvent } from './ipc_bridge.js';
import { batchProgress, JOB_STATUS } from './render_jobs.js';
import { RUN } from './clips_page_logic.js';
import { isRenderBatchRunning, renderBatchNow } from './render_pane.js';
import { borrow, button, el, find, panelOf } from './shell_nodes.js';
import { isSaidElsewhere } from './status_line.js';
import { isSkipped } from './take_index.js';
import { showToast } from './toast.js';
import { isTryBusy } from './watch_in_game_logic.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CLIPS_BATCH;

const LINES = ['#batch-status', '#obs-drop-rate', '#killfeed-layout-warning', '#game-freeze-warning', '#skipped-demos-warning'];

/** Sets a node's text and hides it while there is none. */
function say(node, text) {
  if (node.textContent !== text) node.textContent = text;
  node.hidden = !text;
}

/** A button's text, tooltip and whether it is there and can be pressed. */
function offer(node, { label, title = '', off = false } = {}) {
  if (label) node.textContent = label;
  node.hidden = !label;
  node.title = title;
  node.disabled = off;
}

/** The clips whose newest take is one of the render list's rows `jobs`. */
function clipsWith(jobs, all) {
  const takes = new Set(jobs.map((job) => job.take_key));
  return all.filter((clip) => takes.has(clip.keys[0]));
}

/**
 * @param {HTMLElement} parent
 * @param {object} app  news (clips_batch.js), source (clips_source.js), render(takes),
 *   finish(takes), which renders them as "When a batch finishes" would have,
 *   only: `{ get(), set({ uids, first }) }`, the clips the list is cut down to and those
 *   of them that come first, or null for all.
 * @returns {{ refresh: () => void, borrowLines: () => () => void }}  borrowLines() moves
 *   today's bar, lines and Last Batch in here and returns what gives them back.
 */
export function buildBatchStrip(parent, { news, source, render, finish, only }) {
  const strip = el('section', 'clips-strip');
  strip.setAttribute('aria-label', S.LABEL);

  const work = el('div', 'clips-strip-row');
  const title = el('b', 'clips-strip-title');
  title.setAttribute('role', 'status');
  const detail = el('span', 'clips-strip-detail');
  const stopAfter = button('clips-control', undefined, { onClick: () => pressed.stopAfter() });
  const stopNow = button('clips-text-btn', S.STOP_NOW, { onClick: () => pressed.stopNow() });
  const bar = el('div', 'progress-bar-container');
  const fill = el('div', 'progress-bar-fill');
  bar.append(fill);
  const words = el('div', 'clips-strip-words');
  words.append(title, detail);
  const doing = el('div', 'clips-strip-doing');
  doing.append(words, bar);
  work.append(doing, stopAfter, stopNow);

  const lines = el('div', 'clips-strip-lines');

  const end = el('div', 'clips-strip-row');
  const endTitle = el('b', 'clips-strip-title');
  endTitle.setAttribute('role', 'status');
  const endDetail = el('span', 'clips-strip-detail');
  const endNote = el('span', 'clips-strip-note');
  const showOnly = button('clips-text-btn', undefined, { onClick: () => pressed.showOnly() });
  const renderBtn = button('clips-control', undefined, { onClick: () => pressed.render() });
  const again = button('clips-strip-again', undefined, { onClick: () => pressed.again() });
  const close = button('clips-text-btn clips-strip-close', '×', { title: S.CLOSE_TITLE, onClick: () => pressed.close() });
  close.setAttribute('aria-label', S.CLOSE);
  const endWord = el('div', 'clips-strip-words');
  endWord.append(endTitle, endDetail);
  // Today's Last Batch, for what the rows don't say: each take's size and OBS's frames.
  const takes = el('div', 'clips-strip-takes');
  const showTakes = button('clips-text-btn', S.SHOW_TAKES, { title: S.SHOW_TAKES_TITLE });
  const openTakes = panelOf(showTakes, takes);
  end.append(endWord, showTakes, showOnly, renderBtn, again, close, endNote);

  strip.append(work, lines, end, takes);
  parent.append(strip);

  // What each button does now, set as the strip is drawn.
  let pressed = {};
  // What the lines said when the strip was closed.
  let closedLines = '';

  const cancelBatch = () => find('#cancel-batch-btn');

  function fail(err) {
    logFrontendEvent(S.stopFailedLog(err));
    showToast(S.stopFailed(err), 'error');
  }

  function drawCapture(rendering, byUid) {
    const run = news.run();
    const words = captureWords({
      run, position: run && news.position(), held: news.isHeld(), rendering, now: Date.now(), nameOf: (uid) => byUid.get(uid)?.name ?? '',
    });
    const held = news.isHeld();
    // Asked for on the way to a clip the batch then waits for: it can still be left out.
    const stopping = !!run?.stopping && run.stage !== 'checking' && (run.stopsHere || !held);
    const here = stopping ? run.stopsHere : held;
    const label = stopping ? S.STOPPING : S.stopAfter(1);
    const hereLabel = stopping ? S.STOPPING_NOW : S.STOP_HERE;
    // Not once Stop now was pressed: the batch is ending.
    offer(stopAfter, !cancelBatch().disabled && (stopping || news.canStopAfter())
      ? { label: here ? hereLabel : label, title: here ? S.STOP_HERE_TITLE : S.STOP_AFTER_CAPTURE_TITLE } : {});
    // Greyed but still there for the keyboard, which would lose its place.
    stopAfter.setAttribute('aria-disabled', String(stopping));
    offer(stopNow, cancelBatch().disabled ? {} : { label: S.STOP_NOW, title: here ? S.STOP_HELD_TITLE : S.STOP_CAPTURE_TITLE });
    pressed.stopAfter = () => {
      if (stopping) return;
      logFrontendEvent(S.stopAfterLog('capture'));
      news.stopAfterClip();
    };
    pressed.stopNow = () => { logFrontendEvent(S.stopNowLog('capture')); cancelBatch().click(); };
    return words;
  }

  /** A batch from before Studio closed: nothing is known of its clips, and it is the
   *  game's own to end. */
  function drawUnwatched() {
    offer(stopAfter);
    offer(stopNow);
    return { title: S.UNWATCHED, detail: S.UNWATCHED_DETAIL };
  }

  function drawRender({ rows, left: seconds }, all) {
    const rendering = new Set(rows.filter(({ status }) => status === JOB_STATUS.RENDERING).map((job) => job.take_key));
    const names = all.filter((clip) => rendering.has(clip.keys[0])).map((clip) => clip.name);
    const { now, queued } = renderCounts(rows);
    offer(stopAfter, queued && now ? { label: S.stopAfter(now), title: S.STOP_AFTER_RENDER_TITLE } : {});
    stopAfter.removeAttribute('aria-disabled');
    offer(stopNow, rows.length ? { label: S.STOP_NOW, title: S.STOP_RENDER_TITLE } : {});
    pressed.stopAfter = () => { logFrontendEvent(S.stopAfterLog('render')); cancelQueuedRenderJobs().catch(fail); };
    pressed.stopNow = () => { logFrontendEvent(S.stopNowLog('render')); cancelRenderJobs(rows.map(({ id }) => id)).catch(fail); };
    fill.style.width = `${batchProgress(rows) ?? 0}%`;
    return renderWords({ rows, seconds, names, unwatched: news.isUnwatched() });
  }

  /** The strip's own lines, but for what it says itself. */
  function linesText(run) {
    const status = find('#batch-status');
    // As a wait begins, the line is about the clip before it until the drive was looked at.
    const early = news.isHeld() && run.room !== 'held';
    const said = isSaidElsewhere(status) || (run?.stage === 'capturing' && !run.test && (!run.room || run.stopsHere || early));
    status.classList.toggle('clips-said', said);
    return [...lines.children]
      .filter((line) => !line.hidden && !line.matches('.clips-said, .clips-idle'))
      .map((line) => line.textContent.trim()).filter(Boolean).join('\n');
  }

  /** The buttons for what the last batch left undone. */
  function drawRest({ batch, renders, busy, byUid, all }) {
    const clipsOf = (rows) => rows.flatMap(({ uids }) => uids.map((uid) => byUid.get(uid)).filter(Boolean));
    const canCapture = (row) => clipsOf([row]).some(({ streak }) => !isSkipped(streak));
    const rows = (batch?.rows ?? []).filter((row) => !row.captured && canCapture(row));
    const failed = clipsWith((renders?.rows ?? []).filter(({ status }) => status === JOB_STATUS.ERROR), all).filter((clip) => source.viewOf(clip).failed);
    const its = batch ? clipsOf(batch.rows ?? []) : clipsWith(renders?.rows ?? [], all);
    const uids = (clips) => new Set(clips.map(({ uid }) => uid));
    offer(showOnly, (only.get() || (its.length && its.length < all.length)) && { label: only.get() ? S.SHOW_ALL : S.showThese(!batch || its.length === batch.rows?.length ? its.length : 0) });
    pressed.showOnly = () => only.set(only.get() ? null : { uids: uids(its), first: uids([...clipsOf(rows), ...failed]) });
    offer(again, rows.length && { label: againLabel(rows), title: S.CAPTURE_AGAIN_TITLE, off: isTryBusy() });
    pressed.again = () => {
      logFrontendEvent(S.againLog(rows.length));
      const streaks = clipsOf(rows).map(({ streak }) => streak).filter((streak) => !isSkipped(streak));
      askForMissing({ mode: RUN.CAPTURE, label: againLabel(rows), run: () => captureJust(streaks) });
    };
    // A batch that ended early is not rendered by itself, whatever is set (finish_clips.js).
    const waiting = batch?.kind && batch.kind !== 'completed' && finishAfterBatchInEffect()
      ? clipsOf(batch.rows?.filter((row) => row.captured) ?? []).filter((clip) => source.viewOf(clip).renderable) : [];
    const takes = new Map((waiting.length ? waiting : failed).map(source.viewOf).map(({ take }) => [take?.key, take]));
    takes.delete(undefined);
    offer(renderBtn, takes.size && !busy ? { label: (waiting.length ? S.renderCaptured : S.renderAgain)(takes.size) } : {});
    pressed.render = () => (waiting.length ? finish : render)([...takes.values()]);
  }

  /** Moves the focus on when the button that had it went, as × does with all of them.
   *  Never to Stop now: a key still held down would press it. */
  function keepFocus(had) {
    if (!had || had.getClientRects().length) return;
    const next = [...strip.querySelectorAll('button')].find((node) => node !== stopNow && node.getClientRects().length && !node.disabled);
    (next ?? find('.clips-search')).focus({ preventScroll: true });
  }

  function refresh() {
    const had = strip.contains(document.activeElement) ? document.activeElement : null;
    const run = news.run();
    const all = source.all();
    const byUid = new Map(all.map((clip) => [clip.uid, clip]));
    const capturing = !!run || isCaptureBusy();
    const rendering = isRenderBatchRunning();
    const now = renderBatchNow();
    const mode = (capturing && 'capture') || (rendering && 'render') || (news.isUnwatched() && 'unwatched') || '';
    pressed = {};
    strip.dataset.work = mode;
    work.hidden = !mode;
    bar.hidden = mode !== 'render';
    if (mode) {
      const said = { capture: () => drawCapture(rendering ? now.rows : [], byUid), render: () => drawRender(now, all), unwatched: drawUnwatched }[mode]();
      say(title, said.title);
      say(detail, said.detail);
    }
    const said = linesText(run);
    if (said !== closedLines) closedLines = '';
    lines.hidden = !said || said === closedLines;

    // Another project may be open since: a batch with no clip in this one is not its news.
    const ended = capturing ? null : news.result();
    const batch = ended && (!ended.uids.length || ended.uids.some((uid) => byUid.has(uid))) ? ended : null;
    const since = capturing || rendering ? null : news.renders();
    const renders = since && (batch || clipsWith(since.rows, all).length) ? since : null;
    const came = endWords({ batch, renders });
    end.hidden = !came && (!!mode || lines.hidden);
    say(endTitle, came?.title ?? '');
    say(endDetail, came?.detail ?? '');
    say(endNote, came?.note ?? '');
    showTakes.hidden = !came || !batch?.rows?.length;
    if (showTakes.hidden) openTakes(false);
    drawRest({ batch: came && batch, renders: came && renders, busy: rendering, byUid, all });
    pressed.close = () => { closedLines = said; news.close(); };
    strip.hidden = !mode && end.hidden;
    // What it was cut down to is over.
    if (only.get() && !came) only.set(null);
    keepFocus(had);
  }

  function borrowLines() {
    const back = [borrow(find('#capture-progress-container'), doing), ...LINES.map((id) => borrow(find(id), lines)), borrow(find('#batch-results'), takes)];
    return () => {
      find('#batch-status').classList.remove('clips-said');
      back.forEach((giveBack) => giveBack());
    };
  }

  return { refresh, borrowLines };
}
