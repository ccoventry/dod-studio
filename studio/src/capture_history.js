// capture_history.js
//
// A highlight card's capture history (#439): a ▸ on the card that opens
// a list of every capture of the highlight, newest first, with its settings,
// whether its take is still on disk, the highlights it was captured with, and
// the renders of that take, including the videos the project recorded for a
// take since deleted (#1264). The lines come from capture_history_logic.js;
// this draws them and asks the disk about the takes (takeCaptureStates) and
// where their videos are now (locateRenderedVideos).

import { STRINGS } from './strings.js';
import { streakUid } from './take_index.js';
import { capturesOf, folderList, describeCapture, videosToLocate } from './capture_history_logic.js';
import { highlightStartSeconds } from './highlight_time.js';
import { clockFloor } from './time_format.js';
import { renderSizeText } from './byte_size.js';

const GONE_OPACITY = '0.5';

/** A render's size the way the Render tab writes it. */
function formatSize(bytes) {
  return bytes == null ? STRINGS.RENDER.FILE_SIZE_UNKNOWN : renderSizeText(bytes, 2);
}

function el(tag, text, { title, className } = {}) {
  const node = document.createElement(tag);
  if (text != null) node.textContent = text;
  if (title) node.title = title;
  if (className) node.className = className;
  return node;
}

function revealButton(label, title, path, reveal) {
  const button = el('button', label, { title });
  button.type = 'button';
  button.style.cssText = 'margin-left:6px;font-size:0.9em;cursor:pointer;';
  button.addEventListener('click', () => reveal(path));
  return button;
}

function takeCell(line, reveal) {
  const cell = el('span', STRINGS.CAPTURE_HISTORY.take(line.takeName));
  const note = (text, title) => cell.append(' · ', el('span', text, { title }));
  if (line.status === 'gone') note(STRINGS.CAPTURE_HISTORY.TAKE_GONE, STRINGS.CAPTURE_HISTORY.TAKE_GONE_TITLE);
  else if (line.status === 'unknown') note(STRINGS.CAPTURE_HISTORY.TAKE_FOLDER_UNKNOWN, STRINGS.CAPTURE_HISTORY.TAKE_FOLDER_UNKNOWN_TITLE);
  else if (line.status === 'checking') note(STRINGS.CAPTURE_HISTORY.CHECKING);
  else if (line.status === 'unchecked') note(STRINGS.CAPTURE_HISTORY.CHECK_FAILED);
  else cell.append(revealButton(STRINGS.CAPTURE_HISTORY.OPEN_FOLDER, STRINGS.CAPTURE_HISTORY.OPEN_FOLDER_TITLE, line.folder, reveal));
  return cell;
}

function lineElement(line, reveal) {
  const row = el('div', null, { className: 'capture-history-line' });
  row.dataset.takeKey = line.takeKey;
  row.dataset.takeStatus = line.status;
  row.style.cssText = 'padding:3px 0;';
  // Dim, not hide: a deleted take is still a capture that happened.
  if (line.status === 'gone') row.style.opacity = GONE_OPACITY;
  row.append(el('span', line.when), ' · ', el('span', line.settings), ' · ', takeCell(line, reveal));
  if (line.shared.length) {
    row.append(' · ', el('span', STRINGS.CAPTURE_HISTORY.sharedWith(line.shared), { title: STRINGS.CAPTURE_HISTORY.SHARED_TITLE }));
  }
  const settings = el('div', line.capturedWith.text, { title: line.capturedWith.title, className: 'capture-history-settings' });
  settings.style.cssText = 'margin-left:18px;font-size:0.9em;opacity:0.85;';
  row.append(settings);
  const renders = el('div', null, { className: 'capture-history-renders' });
  renders.style.cssText = 'margin-left:18px;font-size:0.9em;opacity:0.85;';
  if (line.status !== 'checking' && line.renders.length === 0) renders.textContent = STRINGS.CAPTURE_HISTORY.NO_RENDERS;
  line.renders.forEach((render) => {
    const item = el('div', render.text, { className: 'capture-history-render' });
    // Dim, not hide: a moved or deleted video was still rendered.
    if (render.missing) {
      item.dataset.videoMissing = 'true';
      item.style.opacity = GONE_OPACITY;
    }
    if (render.videoPath) item.append(revealButton(STRINGS.CAPTURE_HISTORY.OPEN_VIDEO, STRINGS.CAPTURE_HISTORY.OPEN_VIDEO_TITLE, render.videoPath, reveal));
    renders.append(item);
  });
  row.append(renders);
  return row;
}

/** Highlight Details' list: a line per take, with its renders under it. */
const linesDrawer = (reveal) => (list, lines) =>
  list.replaceChildren(...lines.map((line) => lineElement(line, reveal)));

/**
 * `getTakeIndex()` is the project's take index and `getDemos()` the queue (to
 * name the highlights a take is shared with). `fetchStates(folders)` is
 * `takeCaptureStates`, `locateVideos(videos)` is `locateRenderedVideos` and
 * `reveal(path)` is `revealInExplorer`. `drawLines(list, lines)` puts
 * describeCapture()'s lines into the list's element, each time anew.
 */
export function createCaptureHistory({ getTakeIndex, getDemos, fetchStates, locateVideos, reveal, drawLines = linesDrawer(reveal) }) {
  // Highlights whose list is open, kept across the pane's re-renders, and the
  // last answers from the disk (a take's by its key) so a re-render shows them while
  // it asks again.
  const open = new Set();
  const lastStates = new Map();
  const lastLocated = new Map();

  function labelOfUid() {
    const names = new Map();
    (getDemos() || []).forEach((demo) => (demo.streaks || []).forEach((streak) => {
      const time = clockFloor(highlightStartSeconds(streak, demo.tickrate));
      names.set(streakUid(demo.path, streak), STRINGS.CAPTURE_HISTORY.otherHighlight(time, demo.is_pov ? '' : streak.target_player));
    }));
    return (uid) => names.get(uid) || null;
  }

  function draw(list, uid, captures, states, located) {
    const label = labelOfUid();
    const context = { labelOfUid: label, formatSize, located: located || new Map() };
    drawLines(list, captures.map((capture, i) => describeCapture(capture, uid, states?.[i], context)));
  }

  /** Where each finished video of the list is now: its key -> current path or
   *  null (missing). Empty when the lookup failed: the lines then fall back
   *  to what the take folders said. */
  async function locate(captures, states) {
    const videos = videosToLocate(captures, states);
    if (videos.size === 0) return new Map();
    const answer = await locateVideos([...videos.values()]);
    return answer ? new Map([...videos.keys()].map((key, i) => [key, answer[i] ?? null])) : new Map();
  }

  async function fill(list, uid, captures) {
    draw(list, uid, captures, captures.map(({ takeKey }) => lastStates.get(takeKey)), lastLocated.get(uid));
    const answer = await fetchStates(folderList(captures));
    // null = the check failed; each line says so rather than staying "checking".
    const states = answer ? answer.map((state, i) => (captures[i].record.take_folder ? state : undefined)) : captures.map(() => null);
    captures.forEach(({ takeKey }, i) => lastStates.set(takeKey, states[i]));
    const located = await locate(captures, states);
    lastLocated.set(uid, located);
    // Out of the page too: an open clip that was closed meanwhile is shown again as it is.
    draw(list, uid, captures, states, located);
  }

  function showList(card, uid, captures) {
    const list = el('div', null, { className: 'capture-history-list' });
    card.append(list);
    fill(list, uid, captures);
    return list;
  }

  /** Adds the ▸ to a highlight's card, before its Status, when it was
   *  captured at least once. */
  function attach(card, demo, streak) {
    const uid = streakUid(demo.path, streak);
    const captures = capturesOf(getTakeIndex?.(), uid);
    if (captures.length === 0) return;

    const toggle = el('button', null, { title: STRINGS.CAPTURE_HISTORY.TOGGLE_TITLE, className: 'capture-history-toggle' });
    toggle.type = 'button';
    toggle.setAttribute('aria-label', STRINGS.CAPTURE_HISTORY.TOGGLE_TITLE);
    let list = null;
    const sync = () => {
      toggle.textContent = open.has(uid) ? '▾' : '▸';
      toggle.setAttribute('aria-expanded', String(open.has(uid)));
    };
    const set = (wantOpen) => {
      if (wantOpen) {
        open.add(uid);
        list = showList(card, uid, captures);
      } else {
        open.delete(uid);
        list?.remove();
        list = null;
      }
      sync();
    };
    toggle.addEventListener('click', () => set(!open.has(uid)));
    card.querySelector('.highlight-state').prepend(toggle);
    sync();
    // The pane rebuilds its cards after every edit; an open list stays open.
    if (open.has(uid)) list = showList(card, uid, captures);
  }

  /** Adds the list itself, open, for a card that is only there while it is open
   *  (the new look's clip_details.js). */
  function show(card, demo, streak) {
    const uid = streakUid(demo.path, streak);
    const captures = capturesOf(getTakeIndex?.(), uid);
    if (captures.length) showList(card, uid, captures);
  }

  return { attach, show };
}
