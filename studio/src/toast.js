import { logFrontendEvent } from './ipc_bridge.js';
import { STRINGS } from './strings.js';

/** The activity-log line for a toast (#873): its kind and its text on one
 *  line, so a log shows what the user was told. */
export function toastLogLine(message, type = 'info') {
  return `[toast ${type}] ${String(message).replace(/\s*\n\s*/g, ' ').trim()}`;
}

/** The message each toast on screen was shown with: a sticky toast's
 *  `textContent` also holds its × button, so it can't be compared (#1835). */
const toastMessages = new WeakMap();

/**
 * `action` ({ label, onClick }) adds a button to the toast, e.g. Undo;
 * `actions` adds several, in order (a question with Yes / Not now / Never,
 * #1646). Clicking one runs its onClick and dismisses the toast at once.
 * Every toast is also written to the activity log (#873).
 * The same text and kind already on screen isn't shown a second time (#1097).
 * `sticky` keeps it up until its action or its close button is clicked
 * (`duration` is then ignored), for one the user has to act on (#1373).
 */
export function showToast(message, type = 'info', duration = 3000, { action, actions, sticky = false } = {}) {
  const buttons = actions || (action ? [action] : []);
  let container = document.querySelector('#toast-container');
  const className = `toast toast-${type}`;
  if (!buttons.length && container && [...container.children].some(
    (t) => t.className === className && toastMessages.get(t) === String(message),
  )) return;

  logFrontendEvent(toastLogLine(message, type));

  if (!container) {
    container = document.createElement('div');
    container.id = 'toast-container';
    container.style.cssText = 'position: fixed; bottom: 20px; right: 20px; z-index: 9999; display: flex; flex-direction: column; gap: 8px;';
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
    button.textContent = action.label;
    button.style.cssText = 'margin-left: 12px; background: transparent; color: var(--text-strong); border: 1px solid var(--wash-70); border-radius: 3px; padding: 2px 8px; cursor: pointer; font-size: 13px;';
    button.addEventListener('click', () => {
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
