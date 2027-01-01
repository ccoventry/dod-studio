import { logFrontendEvent } from './ipc_bridge.js';
import { ignoreHeldPress } from './dialog_focus.js';
import { STRINGS } from './strings.js';
import { placesNow } from './place_names.js';

/** The activity-log line for a toast (#873): its kind and its text on one
 *  line, so a log shows what the user was told. */
export function toastLogLine(message, type = 'info') {
  return `[toast ${type}] ${String(message).replace(/\s*\n\s*/g, ' ').trim()}`;
}

// Set while Studio closes or restarts: a call racing the webview's teardown
// rejects with "failed to send message to the webview", and whichever path
// reports it (the error reporter, an ipc_bridge.js wrapper's own toast) shows
// no fault to the user in the moment before the window goes (#2012). Each
// such toast is still logged.
let closing = false;
// Bumped by each setClosing(true), so a close's still-open timer can tell
// whether another close, restart or install has set the flag since its own
// (#2012).
let closingGen = 0;

/** Whether Studio is closing: set once the close prompts have been answered,
 *  all but the one for review marks that can't be saved (close_guard.js), or a
 *  restart or install is under way (updater_pane.js), and cleared if that fails
 *  and Studio stays open, or by close_guard.js's still-open timer when the
 *  window is still there well after its destroy rejected (#2012). */
export function setClosing(on) {
  closing = !!on;
  if (closing) closingGen += 1;
}

export function isClosing() {
  return closing;
}

/** Which setClosing(true) the flag was last set by (#2012). */
export function closingGeneration() {
  return closingGen;
}

/** The message each toast on screen was shown with: a sticky toast's
 *  `textContent` also holds its × button, so it can't be compared (#1835). */
const toastMessages = new WeakMap();

/** What had the focus before a toast's button, in the page. */
let beforeToast = null;

/** Gives the focus back from a toast's button about to go, before its work
 *  runs: a question that opens then hands it back to there as it closes. */
function leaveToast(container) {
  const back = beforeToast;
  beforeToast = null;
  if (!back?.isConnected || !container.contains(document.activeElement)) return;
  // A list box opens its list as it gets the focus (searchable_select.js).
  if (back.getAttribute?.('role') === 'combobox') return;
  back.focus({ preventScroll: true });
  // An Enter still held would press it.
  ignoreHeldPress();
}

/**
 * `action` ({ label, onClick }) adds a button to the toast, e.g. Undo;
 * `actions` adds several, in order (a question with Yes / Not now / Never,
 * #1646). Clicking one runs its onClick and dismisses the toast at once.
 * Every toast is also written to the activity log (#873).
 * The same text and kind already on screen isn't shown a second time (#1097).
 * `sticky` keeps it up until its action or its close button is clicked
 * (`duration` is then ignored), for one the user has to act on (#1373).
 */
export function showToast(text, type = 'info', duration = 3000, { action, actions, sticky = false } = {}) {
  const message = placesNow(text);
  const buttons = actions || (action ? [action] : []);
  let container = document.querySelector('#toast-container');
  const className = `toast toast-${type}`;
  if (!buttons.length && container && [...container.children].some(
    (t) => t.className === className && toastMessages.get(t) === String(message),
  )) return;

  if (closing && type === 'error') {
    logFrontendEvent(`${toastLogLine(message, type)} ${STRINGS.TOAST_NOT_SHOWN_CLOSING}`);
    return;
  }
  logFrontendEvent(toastLogLine(message, type));

  if (!container) {
    container = document.createElement('div');
    container.id = 'toast-container';
    container.style.cssText = 'position: fixed; bottom: 20px; right: 20px; z-index: 9999; display: flex; flex-direction: column; gap: 8px;';
    container.addEventListener('focusin', (e) => {
      if (!container.contains(e.relatedTarget)) beforeToast = e.relatedTarget;
    });
    document.body.appendChild(container);
  }

  const toast = document.createElement('div');
  toast.className = className;
  toast.textContent = message;
  toastMessages.set(toast, String(message));

  let bg = 'var(--info-bright)';
  if (type === 'success') bg = 'var(--ok)';
  if (type === 'error') bg = 'var(--danger)';
  if (type === 'warning') bg = 'var(--warn-deep)';

  toast.style.cssText = `background: ${bg}; color: var(--text-strong); padding: 10px 16px; border-radius: 4px; font-family: sans-serif; font-size: 14px; box-shadow: 0 4px 12px var(--shade-30); transition: all 0.3s ease; opacity: 1;`;

  for (const action of buttons) {
    const button = document.createElement('button');
    button.type = 'button';
    button.textContent = placesNow(action.label);
    button.style.cssText = 'margin-left: 12px; background: transparent; color: var(--text-strong); border: 1px solid var(--wash-70); border-radius: 3px; padding: 2px 8px; cursor: pointer; font-size: 13px;';
    button.addEventListener('click', () => {
      leaveToast(container);
      action.onClick();
      if (toast.parentNode === container) container.removeChild(toast);
    });
    toast.appendChild(button);
  }

  if (sticky) {
    const close = document.createElement('button');
    close.type = 'button';
    close.className = 'toast-close';
    close.textContent = '×';
    close.title = STRINGS.TOAST_DISMISS;
    close.setAttribute('aria-label', STRINGS.TOAST_DISMISS);
    close.style.cssText = 'margin-left: 8px; background: transparent; color: var(--text-strong); border: none; cursor: pointer; font-size: 15px; line-height: 1;';
    close.addEventListener('click', () => {
      leaveToast(container);
      if (toast.parentNode === container) container.removeChild(toast);
    });
    toast.appendChild(close);
    container.appendChild(toast);
    return toast;
  }

  container.appendChild(toast);

  const fadeOutDuration = 500;
  const displayDuration = Math.max(0, duration - fadeOutDuration);

  setTimeout(() => {
    toast.classList.add('toast-fade-out');
    setTimeout(() => {
      if (toast.parentNode === container) {
        container.removeChild(toast);
      }
    }, fadeOutDuration);
  }, displayDuration);
  return toast;
}
