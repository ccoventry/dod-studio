// dialog_focus.js
// Keeps the keyboard in a dialog while it is open. The app's dialogs are plain
// elements over the page, so opening one leaves the focus on the control
// beneath, where Enter or Space presses it again behind the dialog and Tab
// walks the page. themed_confirm.js's box, the unsaved-changes prompt, the
// Clear All / Remove Tracked Demo question (queue_actions.js), the
// moved-demos list (moved_demos_dialog.js), the local copies question
// (local_copies_dialog.js), the Needs attention window (queue_attention.js),
// Clips' question for what is missing (capture_needs.js), Setup
// (setup_window.js), Rescan recent (rescan_recent.js), Make a movie copy
// (movie_copy_ui.js) and every window made with createPlainWindow
// (plain_window.js) use takeDialogFocus and returnDialogFocus; keepTabInside
// is for any dialog that handles its own keys (analyzer_demo_choice_dialog.js).

/** The dialogs holding the keyboard, in the order they opened: each `modal`
 *  and `opener`, what had the focus before it. */
const openDialogs = [];

const boxOf = (modal) => modal?.querySelector?.('.modal-content') ?? null;

const drawnAt = (modal) => Number(globalThis.getComputedStyle?.(modal).zIndex) || 0;

/** The open dialog drawn over the others, not always the one that opened last
 *  (Day of Defeat Is Already Running, once a batch's checks are done, opens
 *  beneath Report a problem), or null with none. */
function topDialog() {
  return openDialogs.reduce((top, dialog) => (top && isDrawnOver(top.modal, dialog.modal) ? top : dialog), null);
}

const isShown = (el) => !!el?.isConnected && el.getClientRects().length > 0;

/** Whether any of the app's windows (`.modal`) is on screen, whether it took
 *  the focus with takeDialogFocus or not (the Analyzer's demo choice). A
 *  window opened from code can leave the focus on the page. */
const anyWindowShown = () => [...(document.querySelectorAll?.('.modal') ?? [])].some(isShown);

/** How often, and for how long at most, the focus waits for a disabled
 *  control to come back before it goes there (#2420). */
const WAIT_STEP_MS = 100;
const WAIT_MAX_MS = 60000;

/** Whether nothing a key could reach has the focus: the page itself, or a
 *  control that has gone or is hidden. */
function focusIsNowhere() {
  const active = document.activeElement;
  return !active || active === document.body || !isShown(active);
}

/** Whether the focus is on `modal`'s box, where no key presses anything. */
export const isOnDialogBox = (modal) => document.activeElement === boxOf(modal);

/** `el`, able to take the focus from code until it loses it again. The queue's
 *  table is one: left focusable, a later click on its header would take the
 *  focus too. A hidden one takes no focus and is left as it is. */
export function focusableFromCode(el) {
  if (!isShown(el)) return el;
  el.tabIndex = -1;
  el.addEventListener('blur', function lost() {
    // Studio's own window lost the focus (Alt+Tab): the element gets it back.
    if (document.activeElement === el) return;
    el.removeEventListener('blur', lost);
    el.removeAttribute('tabindex');
  });
  return el;
}

/** Puts the focus on `modal`'s box, where no key presses anything. */
export function focusBox(modal) {
  const box = boxOf(modal);
  if (!box) return;
  // Focusable from code only; the box is no stop of its own for Tab.
  box.tabIndex = -1;
  box.focus({ preventScroll: true });
}

/** Puts the focus on `modal`'s box when `button`, just pressed in it, was
 *  disabled or hidden where it stands: the browser leaves it on nothing. */
export function focusBoxWhenSpent(modal, button) {
  if (!button.disabled && isShown(button)) return;
  if (document.activeElement === button || focusIsNowhere()) focusBox(modal);
}

/** Moves the focus into `modal` (a `.modal` element on screen) and keeps Tab
 *  there until returnDialogFocus: onto `control` when given, else onto the
 *  dialog's box and none of its buttons. On the box, Enter and Space do
 *  nothing, so a key meant for the page can't answer the question, and Tab
 *  goes to the dialog's first control. The field left behind gets its `change`
 *  event before this returns. A `modal` that is already open (one question
 *  replacing another) keeps what it first took the focus from.
 *  `returnTo()`: where the focus goes back to when what had it is gone or had
 *  already lost it (a button that disabled itself while its work ran, a
 *  toast's button), an element or a list whose first one on screen is taken. */
export function takeDialogFocus(modal, control = null, { returnTo = null } = {}) {
  if (!boxOf(modal)) return;
  if (!openDialogs.some((dialog) => dialog.modal === modal)) {
    if (!openDialogs.length) {
      globalThis.window?.addEventListener('keydown', trapTab, true);
      globalThis.window?.addEventListener('mousedown', keepFocusBesideBox, true);
    }
    openDialogs.push({ modal, opener: document.activeElement, returnTo });
  }
  // Opened beneath another dialog: the keyboard stays with the one on top.
  if (topDialog().modal !== modal) return;
  if (control) control.focus();
  else focusBox(modal);
}

/** Gives the focus back as `modal` closes: to what had it before, when that is
 *  still on the page and visible, else to its `returnTo()`, or to the dialog
 *  beneath, also when the control there is disabled now or gone. Does nothing
 *  when the focus has already gone elsewhere, or for a dialog that never took
 *  it. A control of the page that is disabled now gets the focus once it is
 *  enabled again (Look again, Find Moved Videos: #2420). */
export function returnDialogFocus(modal) {
  const at = openDialogs.findIndex((dialog) => dialog.modal === modal);
  if (at === -1) return;
  const [{ opener, returnTo }] = openDialogs.splice(at, 1);
  if (!openDialogs.length) {
    globalThis.window?.removeEventListener('keydown', trapTab, true);
    globalThis.window?.removeEventListener('mousedown', keepFocusBesideBox, true);
  }
  // A dialog opened over this one returns the focus to where this one would.
  for (const dialog of openDialogs) {
    if (!modal.contains(dialog.opener)) continue;
    dialog.opener = opener;
    // Its own way back stays, after that one's.
    const own = dialog.returnTo;
    dialog.returnTo = () => [returnTo?.(), own?.()].flat();
  }
  ignoreHeldPress();
  const active = document.activeElement;
  if (active && active !== document.body && !modal.contains(active)) return;
  const beneath = topDialog();
  const target = focusTarget(opener, returnTo);
  const canGoBack = !!target && !target.disabled;
  if (beneath && !(canGoBack && beneath.modal.contains(target))) focusBox(beneath.modal);
  else giveFocusBack(opener, returnTo);
}

/** `opener`, or the first of `returnTo()` on screen when the opener is gone
 *  or was the page itself; undefined with neither. */
const focusTarget = (opener, returnTo) => (opener !== document.body && isShown(opener)
  ? opener : [returnTo?.()].flat().find(isShown));

/** Focuses `focusTarget`. One that is disabled is waited for, while
 *  nothing else takes the focus and no window is on screen: a dialog that
 *  took the focus, or any other `.modal` (#2420). */
function giveFocusBack(opener, returnTo) {
  let waited = 0;
  const attempt = () => {
    const el = focusTarget(opener, returnTo);
    if (!el) return;
    if (!el.disabled) {
      el.focus({ preventScroll: true });
      return;
    }
    if (waited >= WAIT_MAX_MS) return;
    waited += WAIT_STEP_MS;
    setTimeout(() => {
      if (!openDialogs.length && !anyWindowShown() && focusIsNowhere()) attempt();
    }, WAIT_STEP_MS);
  };
  attempt();
}

/** Tab and Shift+Tab (`e`, the keydown) go round `items`, a dialog's controls
 *  in Tab order: from the last to the first and back. Focus outside them is
 *  brought to the first, or the last. */
export function keepTabInside(e, items) {
  const last = items.length - 1;
  const at = items.indexOf(document.activeElement);
  const leaving = e.shiftKey ? at <= 0 : at === -1 || at === last;
  if (!leaving) return;
  e.preventDefault?.();
  items[e.shiftKey ? last : 0]?.focus();
}

/** What Tab stops at in a dialog. */
const TAB_STOPS = [
  ...['button', 'input', 'select', 'textarea'].map((tag) => `${tag}:not(:disabled)`), 'a[href]', 'summary',
].join(', ');

/** `modal`'s controls in Tab order, those in a folded part left out. A group
 *  of radio buttons is one stop: the picked one, or the first with none. */
function tabStopsIn(modal) {
  const items = [...modal.querySelectorAll(TAB_STOPS)].filter((el) => isShown(el) && el.checkVisibility?.() !== false);
  return items.filter((el) => {
    if (el.type !== 'radio' || !el.name) return true;
    const group = items.filter((other) => other.type === 'radio' && other.name === el.name);
    return el === (group.find((other) => other.checked) ?? group[0]);
  });
}

const isLaterInPage = (el, than) => !!(than.compareDocumentPosition(el) & 4); // Node.DOCUMENT_POSITION_FOLLOWING

const isDrawnOver = (el, other) => drawnAt(el) > drawnAt(other) || (drawnAt(el) === drawnAt(other) && isLaterInPage(el, other));

/** The window on screen drawn over `modal`, the topmost, that never took the
 *  focus with takeDialogFocus; null with none. */
function plainWindowOver(modal) {
  return [...(document.querySelectorAll?.('.modal') ?? [])]
    .filter((el) => isShown(el) && !openDialogs.some((dialog) => dialog.modal === el) && isDrawnOver(el, modal))
    .reduce((top, el) => (top && isDrawnOver(top, el) ? top : el), null);
}

function trapTab(e) {
  if (e.key !== 'Tab') return;
  let { modal } = topDialog();
  const active = document.activeElement;
  const holder = active?.closest?.('.modal');
  let over = null;
  // The focus is on the page after such a window opened from a toast.
  if (!holder) over = plainWindowOver(modal);
  else if (holder !== modal && isDrawnOver(holder, modal)) over = holder;
  if (over) {
    // One that keeps its own Tab (keepTabInside).
    if (over.hasAttribute?.('data-keeps-tab')) return;
    // A window that never took the focus from code, opened over them:
    // Tab goes round in it, not behind it.
    modal = over;
  }
  // Tick boxes too: the moved-demos list's (moved_demos_dialog.js).
  const items = tabStopsIn(modal);
  // On the box or in a list long enough to scroll, both ahead of the buttons:
  // the browser's own next stop is inside the dialog.
  if (items.length && !e.shiftKey && modal.contains(active) && !items.includes(active)) return;
  keepTabInside(e, items);
}

/** A press on the dark area around a dialog's box leaves the focus where it
 *  is: the browser would put it on the page, where Enter and Esc reach nothing. */
function keepFocusBesideBox(e) {
  if (openDialogs.some(({ modal }) => e.target === modal)) e.preventDefault();
}

/** Whether `modal` is on screen with none of the app's windows over it. */
const isOnTop = (modal) => isShown(modal)
  && ![...document.querySelectorAll('.modal')].some((el) => el !== modal && isShown(el) && isDrawnOver(el, modal));

/** Esc runs `close`, what `modal`'s Close or Cancel button does, while the
 *  window is on top. One press closes one window. Called once per window; a
 *  control inside that has its own use for Esc stops the key, or its default. */
export function closeOnEscape(modal, close) {
  document.addEventListener('keydown', (e) => closeIfOnTop(e, modal, close));
}

/** The same for a window made anew each time it opens, until the returned
 *  function is called. Capturing, so it hears the key while a dialog drawn over
 *  `modal` that closes itself on it still shows. */
export function closeOnEscapeWhileOpen(modal, close) {
  const onKey = (e) => closeIfOnTop(e, modal, close);
  globalThis.window.addEventListener('keydown', onKey, true);
  return () => globalThis.window.removeEventListener('keydown', onKey, true);
}

function closeIfOnTop(e, modal, close) {
  if (e.key !== 'Escape' || e.repeat || e.defaultPrevented || !isOnTop(modal)) return;
  e.stopImmediatePropagation();
  close();
}

/** Enter still held down from pressing a button repeats, and would press the
 *  control code moved the focus to (as a dialog closes, or in a list drawn
 *  again); a held Esc would close the dialog beneath. Swallows the repeats
 *  until the key is let go. It is added at that moment, so it reaches only
 *  window listeners added after it: the dialogs that add their own capturing
 *  window listener when they open (moved demos, local copies, the Analyzer's
 *  demo choice) ignore a repeated Esc themselves. */
export function ignoreHeldPress() {
  globalThis.window?.addEventListener('keydown', onHeldPress, true);
  globalThis.window?.addEventListener('keyup', onHeldPress, true);
}

function onHeldPress(e) {
  if (e.key !== 'Enter' && e.key !== ' ' && e.key !== 'Escape') return;
  if (e.type === 'keydown' && e.repeat) {
    e.preventDefault();
    e.stopPropagation();
    return;
  }
  globalThis.window.removeEventListener('keydown', onHeldPress, true);
  globalThis.window.removeEventListener('keyup', onHeldPress, true);
}
