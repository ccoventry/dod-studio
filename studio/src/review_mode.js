// review_mode.js
// Review highlights (#623): the Master Demo Queue's ticked demos (or, with
// none ticked, every demo it shows) go to the game, which plays every highlight in turn (or only those with the Review
// mark the "Review" box picks, #661); each Yes/Maybe/No the user gives there
// comes back over the game's events pipe and lands on that highlight's row
// (review_queue.js says how). In an HLTV demo only the players the "HLTV"
// box picks are played, with the camera on them (#822); by default, the
// players who didn't record that half themselves, or any players picked
// beside it (#828, review_hltv_picker.js).

import { listen } from '@tauri-apps/api/event';
import { startHighlightReview, stopHighlightReview, logFrontendEvent, checkRunningGame } from './ipc_bridge.js';
import { ensureSteamReady } from './steam_guard.js';
import { reviewHookDllRefusal } from './hook_dll_check.js';
import { buildReviewQueue, countForReview, forGame, heldByGame, dropRepeats, applyReviewAnswer, applyReviewEdit, fastForwardGap, reviewDemoPaths, hltvPlayersFor, HLTV_PLAYERS, REVIEW_COVERS, REVIEW_ORDER } from './review_queue.js';
import { keepHeld, readHeld } from './review_held_store.js';
import { likelyTicks } from './review_settings.js';
import { tickedKinds } from './likely_keeps.js';
import { closeGameWithOtherSettings } from './running_game_guard.js';
import { refuseWhileBatchInGame } from './batch_in_game.js';
import { showToast } from './toast.js';
import { watchReviewCopies } from './copy_progress.js';
import { STRINGS } from './strings.js';
import { NO_SAME_HIGHLIGHTS } from './queue_same_highlights.js';
import { leaveOutOfReview } from './missing_wads.js';
import { leaveOutOfReviewNoMap } from './no_map_demos.js';
import { fileNameOf } from './path_display.js';
import { CURATION } from './take_index.js';

// The game's REVIEW_END reason when a demo did not load in three minutes and
// it stopped that load (#1994; native::review_queue::LOAD_TIMEOUT_REASON).
const LOAD_TIMEOUT_REASON = 'load_timeout';

// What settleMissingDemos answers when nothing asks about the demos.
const NOTHING_MISSING = async () => ({ ok: true, touched: false, dropped: new Set() });

/** The review toasts' Stop button: ends the review in the game, and says so
 *  when the stop could not be sent (the review then keeps running). */
function stopFromToast() {
  stopHighlightReview().catch((err) => showToast(STRINGS.REVIEW.stopFailed(err), 'error'));
}

// Whether a game (hl.exe, as the backend decides whether to launch) is
// running, so the review goes to it and no launch needs Steam. A failed
// check (null) counts as no game: the Steam check that follows is harmless
// when Steam is ready.
async function gameRunning() {
  const check = await checkRunningGame();
  return Boolean(check && check.state !== 'none');
}

/**
 * Wires the Master Demo Queue's Review highlights button.
 *  - getDemos(): the queue's demos
 *  - getCheckedPaths(): the ticked rows' paths
 *  - getShownPaths(): the paths the queue shows under its search and filters,
 *    from the top row down, reviewed when nothing is ticked
 *  - inQueueOrder(paths): `paths` in the queue's order, ticked ones the
 *    filters hide last (#1741)
 *  - getRecorders(): every player who recorded a demo in the queue, for the
 *    HLTV box (master_pane.js's getQueueRecorders)
 *  - recorderOf(demo): who recorded a demo, `{ id, name }` or null, to tell
 *    which players an HLTV demo's half is missing
 *  - onChanged(): re-render and mark the project dirty after an answer
 *  - hltvPick: review_hltv_picker.js's picker, which holds the box's choice
 *    and the players "Players I pick" reviews
 *  - settleMissingDemos(demos): review_missing_demos.js's, which asks what to
 *    do about each of a review's demos whose file is gone (Locate, Use found
 *    copy, Remove, Skip, or cancel the review), with local_copies.js's offer
 *    to copy those on Google Drive after it (#1993); `{ fromGame }` tells it
 *    the game asked, so the user is looking at the game and not at Studio
 *  - sameHighlights: queue_same_highlights.js's lookups (#1584): reviewSkips()
 *    (a repeat -> its kept highlight's key, left out when that is in the
 *    review too) and markOf(streak) (a mark shown from another copy counts
 *    for the Review box)
 *  - getGamePath(): the hl.exe path as set in Configuration now.
 *  - leaveOutMissingWads(paths, gamePath): missing_wads.js's, resolving to the paths
 *    whose map is missing a WAD file (#1592), said and logged there
 * Returns `{ startReview, isReviewing, isReviewOf, refusePreview, countNow, fillPlayers, setAnswersLook }`: review_from_game.js starts the
 * game's own requests with the first (#1142); the second says whether the
 * game may still send answers for highlights in the queue, or a review that
 * was clicked is on its way to it (#1963); the third whether one of those
 * names the demo file at a path, whose row then can't move to another (#1993);
 * the fourth whether a review running in the game refuses Launch Preview,
 * which it then says, with Stop. countNow() is how many highlights a click on
 * Review would send now, by the same demos, boxes and rules, before it looks for
 * missing demos and WAD files. fillPlayers() brings the HLTV box's list up to date.
 * setAnswersLook(look) is the new look's way with the answers (highlights_side.js).
 */
export function initReviewMode({ getDemos, getCheckedPaths, getShownPaths, inQueueOrder = (paths) => paths, getRecorders, recorderOf, onChanged, hltvPick = null, settleMissingDemos = NOTHING_MISSING, sameHighlights = NO_SAME_HIGHLIGHTS, leaveOutMissingWads = leaveOutOfReview, getGamePath }) {
  const btn = document.querySelector('#review-highlights-btn');
  if (!btn) return { startReview: async () => STRINGS.REVIEW.NOT_STARTED, isReviewing: () => false, isReviewOf: () => false, refusePreview: () => false, countNow: () => 0, fillPlayers: () => {}, setAnswersLook: () => {} };
  let answers = 0;
  // The highlights answered or edited that are no longer in the queue, by key, until a review's end says so.
  const nowhere = new Set();
  // What the game holds of its review's highlights (heldByGame), and of the last two sent, which
  // count once the game says that one started: answers an earlier review left can come first,
  // and a second review can be asked for while the first is on its way.
  let held = readHeld();
  let sentReviews = [];
  // The highlights that kept what was changed here over what an earlier review left, by key,
  // until a review's end says so. Nothing is an earlier review's once one started in this Studio.
  const stayed = new Set();
  let isCaughtUp = false;
  // The highlights this review's answers landed on.
  const answered = new Set();
  // The new look's way with them, or null (setAnswersLook).
  let answersLook = null;
  let running = false;
  // Reviews being started: their highlights are picked, but the game doesn't have them yet.
  let starting = 0;
  // The demo files the running review names, and those of each review on its
  // way to the game whose list is settled: answers come back under them.
  let reviewedPaths = [];
  const onTheWay = new Set();

  // The HLTV box lists the queue's recorders, checked each time it opens (and
  // on each draw of the new look's list) so it follows the queue, and rebuilt only when that list changed so the
  // open dropdown isn't swapped out under the click; the pick (the
  // picker's, which a loaded project sets) survives a rebuild while that
  // player is still there.
  const hltvSelect = document.querySelector('#review-hltv-select');
  let hltvKey = null;
  const keyOf = (recorders) => recorders.map((p) => `${p.id}\t${p.label}`).join('\n');
  /** The box's choice: what it shows while it lists `recorders`, else what it will
   *  show then, the default for a player no longer among them. */
  const hltvChoice = (recorders) => {
    if (hltvSelect && keyOf(recorders) === hltvKey) return hltvSelect.value;
    const keep = hltvPick?.choice() ?? hltvSelect?.value;
    const known = Object.values(HLTV_PLAYERS).includes(keep) || recorders.some((p) => p.id === keep);
    return known ? keep : HLTV_PLAYERS.MISSING;
  };
  const fillHltvSelect = () => {
    if (!hltvSelect) return;
    const recorders = getRecorders?.() || [];
    const key = keyOf(recorders);
    if (key === hltvKey) return;
    const choice = hltvChoice(recorders);
    hltvKey = key;
    hltvSelect.textContent = '';
    const add = (value, label) => {
      const option = document.createElement('option');
      option.value = value;
      option.textContent = label;
      hltvSelect.appendChild(option);
    };
    add(HLTV_PLAYERS.MISSING, STRINGS.REVIEW.HLTV_MISSING);
    add(HLTV_PLAYERS.RECORDERS, STRINGS.REVIEW.HLTV_RECORDERS);
    add(HLTV_PLAYERS.ALL, STRINGS.REVIEW.HLTV_ALL);
    add(HLTV_PLAYERS.PICKED, STRINGS.REVIEW.HLTV_PICKED);
    for (const p of recorders) add(p.id, p.label);
    hltvSelect.value = choice;
    hltvPick?.refresh();
  };
  fillHltvSelect();
  hltvSelect?.addEventListener('mousedown', fillHltvSelect);
  hltvSelect?.addEventListener('focus', fillHltvSelect);

  // A highlight the game sent that has no row: said at the first, while the rest can still
  // be held back, and counted at the end.
  const noteLost = (key) => {
    if (nowhere.size === 0) showToast(STRINGS.REVIEW.answersNowhere(1).trim(), 'warning', 15000);
    nowhere.add(key);
  };

  const toastRefused = (command) => showToast(STRINGS.REVIEW.refusedToast(command), 'warning', 8000, {
    action: { label: STRINGS.REVIEW.STOP, onClick: stopFromToast },
  });

  listen('review_event', (event) => {
    const e = event.payload || {};
    if (e.kind === 'started') {
      // An older hook DLL says no id. One not sent from here was an earlier Studio's.
      const sent = sentReviews.find(({ id, count }) => (e.id ? id === e.id : count === e.count));
      if (sent) {
        held = new Map(sent.holds);
        isCaughtUp = true;
        keepHeld(held);
      }
    } else if (e.kind === 'answer') {
      // Read per answer, so the box can be changed mid-review.
      const tickYes = !!answersLook || document.querySelector('#review-tick-yes-cb')?.checked === true;
      const streak = applyReviewAnswer(getDemos(), e, { tickYes, held, stayed: isCaughtUp ? null : stayed });
      if (streak) {
        keepHeld(held);
        if (stayed.has(e.key)) logFrontendEvent(STRINGS.REVIEW.changeHereStayedLog(e));
        else answers += 1;
        nowhere.delete(e.key);
        answered.add(streak);
        onChanged();
      } else {
        // The user gave this answer and it went nowhere: say so in the log
        // (#2252), and how many did once the review ends.
        noteLost(e.key);
        logFrontendEvent(STRINGS.REVIEW.answerNotInQueueLog(e));
      }
    } else if (e.kind === 'edit') {
      // The game's kill range and note form (#1139): the row's Kill Range
      // and Notes, its mark untouched; onChanged saves it to the review
      // library too.
      if (applyReviewEdit(getDemos(), e, { held, stayed: isCaughtUp ? null : stayed })) {
        keepHeld(held);
        nowhere.delete(e.key);
        onChanged();
      } else {
        noteLost(e.key);
        logFrontendEvent(STRINGS.REVIEW.editNotInQueueLog(e));
      }
    } else if (e.kind === 'ended' && running) {
      running = false;
      // Counted now: an answer can be changed until the review ends.
      const marked = (mark) => [...answered].filter((streak) => streak.curation === mark).length;
      const lost = `${STRINGS.REVIEW.answersNowhere(nowhere.size)}${STRINGS.REVIEW.changesHereStayed(stayed.size)}`;
      nowhere.clear();
      stayed.clear();
      const { more = '', action } = answersLook?.ended({ keeps: marked(CURATION.KEEP), maybes: marked(CURATION.MAYBE) }) ?? {};
      if (e.reason === LOAD_TIMEOUT_REASON) {
        showToast(`${STRINGS.REVIEW.loadTimeoutToast(fileNameOf(e.demo || ''), answers)}${lost}${more}`, 'warning', 15000, { action });
      } else {
        showToast(`${STRINGS.REVIEW.endedToast(e.reason, answers)}${lost}${more}`, lost ? 'warning' : 'info', lost ? 15000 : 8000, { action });
      }
    } else if (e.kind === 'refused') {
      // Launch Preview or a seek sent during a review (#880): the game
      // refused it, so say why and offer the way out.
      toastRefused(e.command);
    }
  }).catch((err) => console.error('[review] could not listen for answers:', err));

  /**
   * Sends the review of `paths`' highlights (those `covers` takes in, with
   * the HLTV, order and fast-forward boxes as they stand) to the game, one
   * demo after another as `paths` lists them, whatever the queue does since.
   * `tickedAny`: the paths are the ticked rows, for the "nothing covered"
   * message. `startFrom`: the game starts at the first highlight at or after
   * this demo time (#1142). `fromGame`: the game itself asked, so a running
   * game with other launch settings is refused rather than offered to close
   * (that game is the one asking). Resolves to null once the review is sent,
   * or to why it wasn't, which has been shown too.
   */
  async function startReview(paths, options) {
    starting += 1;
    try {
      return await sendReview(paths, options);
    } finally {
      starting -= 1;
    }
  }

  /** What the review's boxes and the queue's copies say now of the highlights it takes. */
  function takesNow() {
    const recorders = getRecorders?.() || [];
    const picked = hltvPick?.players() || [];
    return {
      picked,
      hltvPlayers: hltvPlayersFor(hltvChoice(recorders), recorders, { demos: getDemos(), recorderOf, picked }),
      markOf: sameHighlights.markOf,
      likely: likelyTicks(),
    };
  }

  async function sendReview(paths, { covers, tickedAny = false, startFrom = null, fromGame = false } = {}) {
    // A review the game itself asked for goes to that game, which captures nothing.
    const inBatch = () => (fromGame ? null : refuseWhileBatchInGame('review'));
    const busy = inBatch();
    if (busy) return busy;
    fillHltvSelect();
    const { picked, hltvPlayers, markOf, likely } = takesNow();
    // From here goes on in time from where the demo is (#1142): one player at a
    // time, the first highlight after it could be far past other players'.
    const order = startFrom === null ? document.querySelector('#review-order-select')?.value : REVIEW_ORDER.TIME;
    // The repeats of a highlight another copy holds are left out (#1584).
    const build = (demos, demoPaths) => dropRepeats(
      buildReviewQueue(demos, demoPaths, covers, hltvPlayers, { order, markOf, likely }),
      sameHighlights.reviewSkips(),
    );
    let { highlights, skipped, notChosen, repeats } = build(getDemos(), paths);
    if (highlights.length === 0) {
      let why = STRINGS.REVIEW.NOTHING_TO_REVIEW;
      if (skipped > 0) why = STRINGS.REVIEW.ONLY_OLD_HIGHLIGHTS;
      else if (repeats > 0) why = STRINGS.SAME_HIGHLIGHT.onlyRepeats(repeats);
      else if (notChosen > 0) why = STRINGS.REVIEW.hltvNoneChosen(hltvSelect?.value, notChosen, picked.length);
      else if (paths.length > 0 && covers === REVIEW_COVERS.LIKELY) {
        why = tickedKinds(likely).length ? STRINGS.REVIEW.noLikelyLeft(countOf(paths, REVIEW_COVERS.UNMARKED)) : STRINGS.REVIEW.NO_LIKELY_TICKS;
      } else if (paths.length > 0) why = STRINGS.REVIEW.nothingCovered(covers, tickedAny);
      showToast(why, 'info');
      return why;
    }
    btn.disabled = true;
    const reviewed = new Set(highlights.map((h) => h.demo));
    const byPath = new Map(getDemos().map((d) => [d.path, d]));
    const asked = paths.map((p) => byPath.get(p)).filter(Boolean);
    const pathsThen = new Map(asked.map((d) => [d, d.path]));
    const named = { paths: highlights.map((h) => h.demo) };
    // The game's own review is never asked about, so its list stands already.
    if (fromGame) onTheWay.add(named);
    try {
      // Before anything is asked or closed: a game started without the hook
      // DLL can't run a review (#2273). Only an open game the review goes to
      // as it is needs no start.
      const needsStart = !fromGame && (await checkRunningGame())?.state !== 'match';
      const noHookDll = needsStart && (await reviewHookDllRefusal());
      if (noHookDll) {
        showToast(noHookDll, 'error');
        return noHookDll;
      }
      // Only the demos with a highlight in this review: one whose file is
      // gone is asked about, and the queue is built again without a skipped
      // one, or with a located one's new path. A row can also be pointed at
      // another file, or leave the queue, while the checks above and the
      // questions run.
      const queued = getDemos();
      const settled = await settleMissingDemos(asked.filter((d) => queued.includes(d) && reviewed.has(pathsThen.get(d))), { fromGame });
      if (!settled.ok) return STRINGS.REVIEW.NOT_STARTED;
      let keptPaths = paths;
      const now = getDemos();
      if (settled.touched || asked.some((d) => !now.includes(d) || d.path !== pathsThen.get(d))) {
        keptPaths = asked.filter((d) => now.includes(d) && !settled.dropped.has(d)).map((d) => d.path);
        ({ highlights, skipped, notChosen, repeats } = build(now, keptPaths));
        if (highlights.length === 0) {
          const skips = settled.dropped.size;
          const nothingLeft = skips > 0 ? STRINGS.REVIEW.nothingLeftAfterSkip(skips) : STRINGS.REVIEW.NOTHING_LEFT_IN_QUEUE;
          showToast(nothingLeft, 'info');
          return nothingLeft;
        }
      }
      named.paths = highlights.map((h) => h.demo);
      onTheWay.add(named);
      // A demo whose map is missing a WAD file stops the game as it loads
      // (#1592), and one damaged before its map starts never loads (#2025):
      // left out, with a line saying which, before the game is sent anything.
      const inReview = [...new Set(highlights.map((h) => h.demo))];
      const noMap = leaveOutOfReviewNoMap(getDemos().filter((d) => inReview.includes(d.path)));
      const noWads = await leaveOutMissingWads(inReview.filter((p) => !noMap.has(p)), getGamePath());
      const left = new Set([...noMap, ...noWads]);
      if (left.size > 0) {
        keptPaths = keptPaths.filter((p) => !left.has(p));
        ({ highlights, skipped, notChosen, repeats } = build(getDemos(), keptPaths));
        if (highlights.length === 0) return STRINGS.REVIEW.nothingLeftAfterSkip(left.size);
      }
      // A game started with other launch settings is closed and started
      // again, if the user says so; otherwise nothing is sent (#666).
      if (!fromGame && !(await closeGameWithOtherSettings(null, { button: btn }))) return STRINGS.REVIEW.NOT_STARTED;
      // Starting the game needs Steam, as for a batch or a preview (#1598);
      // a review sent to a running game doesn't.
      if (!fromGame && !(await gameRunning()) && !(await ensureSteamReady())) {
        return STRINGS.REVIEW.NOT_STARTED;
      }
      // Again: the questions above can stay open for long.
      const busyNow = inBatch();
      if (busyNow) return busyNow;
      const gap = fastForwardGap(
        document.querySelector('#review-fast-forward-cb')?.checked === true,
        document.querySelector('#review-fast-forward-gap')?.value,
      );
      // A demo over the engine's entity limit plays a trimmed copy (#207),
      // and a protocol-47 one a converted copy (#1549), made first: the
      // queue's status line shows the steps, and the button keeps its label (#1962).
      const stopCopyStatus = await watchReviewCopies();
      const holds = heldByGame(highlights, getDemos());
      const id = Math.max(Date.now(), (sentReviews[0]?.id ?? 0) + 1);
      sentReviews = [{ id, count: highlights.length, holds }, ...sentReviews].slice(0, 2);
      // Kept from here on: Studio can close before the game says that it started.
      keepHeld(holds);
      let started;
      try {
        started = await startHighlightReview(forGame(highlights), gap, startFrom, id);
      } catch (err) {
        keepHeld(held);
        throw err;
      } finally {
        stopCopyStatus();
      }
      running = true;
      reviewedPaths = highlights.map((h) => h.demo);
      answers = 0;
      answered.clear();
      if (repeats > 0) logFrontendEvent(STRINGS.SAME_HIGHLIGHT.reviewLeftOutLog(repeats));
      showToast(STRINGS.REVIEW.startedToast(started.count, started.launched, skipped), 'success', 8000, {
        action: { label: STRINGS.REVIEW.STOP, onClick: stopFromToast },
      });
      return null;
    } catch (err) {
      // ipc_bridge has shown the error.
      return String(err?.message ?? err);
    } finally {
      onTheWay.delete(named);
      btn.disabled = false;
    }
  }

  /** What a click on Review takes now: its demos, and the marks its box covers. */
  const clicked = () => {
    const ticked = getCheckedPaths();
    return {
      paths: reviewDemoPaths(ticked, getShownPaths()),
      covers: document.querySelector('#review-covers-select')?.value,
      tickedAny: ticked.length > 0,
    };
  };
  btn.addEventListener('click', () => {
    const { paths, covers, tickedAny } = clicked();
    startReview(inQueueOrder(paths), { covers, tickedAny });
  });

  /** How many highlights of `paths`' demos a review with `covers` plays, by the boxes as they stand. */
  function countOf(paths, covers) {
    const { hltvPlayers, markOf, likely } = takesNow();
    return countForReview(getDemos(), paths, { covers, hltvPlayers, markOf, likely, skips: sameHighlights.reviewSkips() });
  }

  function countNow() {
    const { paths, covers } = clicked();
    return countOf(paths, covers);
  }

  const isReviewOf = (path) => (running && reviewedPaths.includes(path)) || [...onTheWay].some((r) => r.paths.includes(path));
  const refusePreview = () => {
    if (running) toastRefused('viewdemo');
    return running;
  };
  /** How the new look takes a review's answers, or null for today's way. While one is set a
   *  Yes is always ticked for capture, and `ended({ keeps, maybes })` gives what the toast at
   *  the end also says, `{ more, action }`. */
  const setAnswersLook = (look) => { answersLook = look; };
  return { setAnswersLook, startReview, isReviewing: () => running || starting > 0, isReviewOf, refusePreview, countNow, fillPlayers: fillHltvSelect };
}
