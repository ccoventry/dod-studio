// clips_run.js
// The new look's Clips page's one main button and the menu that says what it does.
// Capture presses today's Start Capture Batch, which decides whether it can run and says
// why not. Whether the clips are then rendered is today's setting "When a batch finishes",
// the open project's own (#1085), so the two can't disagree. Render is this page's: it
// renders the ticked clips that are captured already.

import { button, el, find, icon, panelOf } from './shell_nodes.js';
import { capturedBefore, RUN, runState, waitingText } from './clips_page_logic.js';
import { hasExportDir, isRenderBatchRunning, renderJobs } from './render_pane.js';
import { JOB_STATUS } from './render_jobs.js';
import { finishAfterBatchInEffect } from './capture_in_effect.js';
import { onSettingsInEffectChange, setOpenProjectSetting } from './project_settings.js';
import { STRINGS } from './strings.js';
import { placesNow } from './place_names.js';

const S = STRINGS.CLIPS_PAGE;
const DOWN_ICON = 'M7 10l5 5 5-5';

const MODES = {
  [RUN.CAPTURE_AND_RENDER]: { label: S.RUN_BOTH, text: S.RUN_BOTH_TEXT },
  [RUN.CAPTURE]: { label: S.RUN_CAPTURE, text: S.RUN_CAPTURE_TEXT },
  [RUN.RENDER]: { label: S.RUN_RENDER, text: S.RUN_RENDER_TEXT },
};

const FINISH = '#config-finish-clips';
const WHILE_CAPTURING = '#config-render-while-capturing';

/** Sets today's control as a press on it would, so it is saved and heard of. */
function choose(selector, property, value) {
  const control = find(selector);
  if (control[property] === value) return;
  control[property] = value;
  control.dispatchEvent(new Event('change', { bubbles: true }));
}

/** Sets "When a batch finishes", in the open project too when Configuration already shows
 *  `on` and only the project differs. */
function chooseFinish(on) {
  choose(FINISH, 'value', on ? 'finish' : 'off');
  setOpenProjectSetting('finish_clips_after_batch', on);
}

/**
 * @param {HTMLElement} parent
 * @param {object} app  getTicked() the ticked clips, viewOf(clip) clip_view.js's, and
 *   render(takes); `undo` collects what stops it.
 * @returns {{ refresh: () => void }}
 */
export function buildClipsRun(parent, { getTicked, viewOf, render, undo }) {
  let renderOnly = false;
  const holder = el('div', 'clips-run');
  const main = button('clips-run-btn', undefined, { onClick: press });
  const label = el('span', 'clips-run-label');
  const count = el('span', 'clips-run-count');
  // Said on the button itself: a press records those a second time.
  const again = el('span', 'clips-run-again');
  main.append(label, again, count);
  const toggle = button('clips-run-more', undefined, { title: S.RUN_MENU_LABEL });
  toggle.setAttribute('aria-label', S.RUN_MENU_LABEL);
  toggle.append(icon(DOWN_ICON));
  const panel = el('div', 'clips-panel clips-run-panel');
  panel.setAttribute('role', 'group');
  panel.setAttribute('aria-label', S.RUN_MENU_LABEL);
  const open = panelOf(toggle, panel);

  const choices = Object.entries(MODES).map(([mode, { label: name, text }]) => {
    const choice = button('clips-run-choice', undefined, { onClick: () => { pick(mode); open(false); toggle.focus(); } });
    const number = el('span', 'clips-run-count');
    choice.append(el('b', '', name), number, el('span', 'clip-second', text));
    panel.append(choice);
    return { mode, choice, number };
  });
  // Today's box is in Settings; this one presses it.
  const early = el('label', 'clips-option');
  const earlyBox = el('input');
  earlyBox.type = 'checkbox';
  earlyBox.addEventListener('change', () => choose(WHILE_CAPTURING, 'checked', earlyBox.checked));
  early.append(earlyBox, el('span', '', S.RENDER_WHILE_CAPTURING));
  early.title = STRINGS.RENDER_WHILE_CAPTURING.TITLE;
  const waiting = el('p', 'clip-second');
  const againText = el('p', 'clip-second');
  panel.append(early, againText, waiting);
  holder.append(main, toggle, panel);
  parent.append(holder);

  const toRender = () => getTicked().map(viewOf).filter((view) => view.renderable).map((view) => view.take);
  const rendersAfter = () => finishAfterBatchInEffect() || find(WHILE_CAPTURING).checked;

  function pick(mode) {
    renderOnly = mode === RUN.RENDER;
    if (mode === RUN.CAPTURE_AND_RENDER) chooseFinish(true);
    if (mode === RUN.CAPTURE) {
      chooseFinish(false);
      choose(WHILE_CAPTURING, 'checked', false);
    }
    refresh();
  }

  function press() {
    if (main.getAttribute('aria-disabled') === 'true') return;
    if (renderOnly) render(toRender());
    else find('#start-capture-btn').click();
  }

  /** Why Start Capture Batch is off, in its own words. */
  function captureReason() {
    const start = find('#start-capture-btn');
    if (!start.disabled) return '';
    if (!find('#cancel-batch-btn').disabled) return S.RUNNING;
    if (!getTicked().length) return S.TICK_FIRST;
    return find('#disk-space-warning-banner').textContent || S.CHECKING;
  }

  function refresh() {
    const ticked = getTicked().length;
    const takes = toRender();
    const renders = takes.length;
    const state = runState({
      renderOnly, rendersAfter: rendersAfter(), ticked, toRender: renders,
      needsScan: getTicked().some((clip) => viewOf(clip).needsScan),
      captureReason: captureReason(),
      renderReason: hasExportDir() ? '' : placesNow(STRINGS.RENDER.START_RENDER_NO_EXPORT_DIR_TITLE),
    });
    holder.dataset.mode = state.mode;
    label.textContent = MODES[state.mode].label;
    count.textContent = state.count;
    const twice = state.mode === RUN.RENDER ? 0 : capturedBefore(getTicked());
    again.textContent = twice ? S.runAgain(twice) : '';
    againText.textContent = twice ? S.capturesAgain(twice, state.count) : '';
    againText.hidden = !twice;
    main.setAttribute('aria-label', S.runLabel(MODES[state.mode].label, state.count, twice));
    // Greyed but still there for the keyboard and its tooltip, which says why.
    main.setAttribute('aria-disabled', String(!!state.reason));
    main.title = state.reason || [MODES[state.mode].text, againText.textContent].filter(Boolean).join(' ');
    choices.forEach(({ mode, choice, number }) => {
      choice.setAttribute('aria-pressed', String(mode === state.mode));
      number.textContent = mode === RUN.RENDER ? renders : ticked;
    });
    earlyBox.checked = find(WHILE_CAPTURING).checked;
    early.hidden = state.mode !== RUN.CAPTURE_AND_RENDER;
    const asked = new Set(renderOnly ? takes.map((take) => take.key) : []);
    const others = renderJobs().filter((job) => job.status === JOB_STATUS.QUEUED && !asked.has(job.take_key));
    waiting.textContent = waitingText({
      mode: state.mode, waiting: new Set(others.map((job) => job.take_folder)).size,
      running: isRenderBatchRunning(), whileCapturing: find(WHILE_CAPTURING).checked,
    });
    waiting.hidden = !waiting.textContent;
  }

  const observer = new MutationObserver(refresh);
  ['#start-capture-btn', '#cancel-batch-btn'].forEach((id) => observer.observe(find(id), { attributeFilter: ['disabled', 'title'] }));
  observer.observe(find('#disk-space-warning-banner'), { childList: true, characterData: true, subtree: true });
  const settings = [FINISH, WHILE_CAPTURING].map(find);
  settings.forEach((control) => control.addEventListener('change', refresh));
  // It floats over the list, so it goes once the pointer or Tab is elsewhere.
  const outside = (e) => { if (!holder.contains(e.target)) open(false); };
  document.addEventListener('pointerdown', outside, true);
  holder.addEventListener('focusout', (e) => { if (e.relatedTarget && !holder.contains(e.relatedTarget)) open(false); });
  // A project opened, or an edit in Settings reached the open one.
  undo.push(onSettingsInEffectChange(refresh), () => {
    observer.disconnect();
    settings.forEach((control) => control.removeEventListener('change', refresh));
    document.removeEventListener('pointerdown', outside, true);
  });
  return { refresh };
}
