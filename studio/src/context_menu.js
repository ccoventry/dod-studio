// context_menu.js
// The app's one right-click menu (#1111): themed like the File/Help dropdowns,
// opened at the pointer or beside a focused row, usable from the keyboard,
// and closed by anything that moves the page out from under it. Each place
// that wants a menu builds its items and calls open(); nothing here knows
// what a demo or a highlight is.

/** Gap kept between the menu and the window edge. */
const VIEWPORT_MARGIN = 4;

const MODIFIER_KEYS = new Set(['Control', 'Shift', 'Alt', 'AltGraph', 'Meta']);

/** Whether a keydown is a shortcut (Ctrl+C). AltGr, which Windows sends as
 *  Ctrl+Alt, only types a character. */
const isShortcut = (e) => (e.ctrlKey || e.altKey || e.metaKey) && !e.getModifierState('AltGraph');

/** What a `keepFocus` menu sets on the box it is about while it is open. */
const SPOKEN_ATTRIBUTES = ['aria-controls', 'aria-activedescendant'];

let menusCreated = 0;

/**
 * Where a menu of `size` goes when asked for `at`, so all of it stays inside
 * `viewport`: slid back from the right and bottom edges, never past the top
 * or left ones (a menu taller than the window starts at the top margin).
 */
export function clampToViewport(at, size, viewport, margin = VIEWPORT_MARGIN) {
  const maxX = viewport.width - size.width - margin;
  const maxY = viewport.height - size.height - margin;
  return {
    x: Math.max(margin, Math.min(at.x, maxX)),
    y: Math.max(margin, Math.min(at.y, maxY)),
  };
}

/** Items as the menu draws them: falsy entries (a `cond && item` slot) dropped,
 *  and separators trimmed so none leads, trails or doubles up. */
export function normalizeItems(items) {
  const out = [];
  for (const item of items.filter(Boolean)) {
    if (item.separator) {
      if (out.length === 0 || out[out.length - 1].separator) continue;
    }
    out.push(item);
  }
  while (out.length && out[out.length - 1].separator) out.pop();
  return out;
}

/**
 * Whether an item can be chosen and what its tooltip says. `disabled` is
 * `true` or a string; a string is the reason, shown on hover so a dimmed item
 * explains itself instead of just not responding.
 */
export function itemState(item) {
  const disabled = !!item.disabled;
  const reason = typeof item.disabled === 'string' ? item.disabled : '';
  return { enabled: !disabled, tooltip: disabled ? reason : (item.title || '') };
}

/**
 * The index the arrow keys land on from `from` (-1 for none yet), stepping
 * `dir` (1 or -1) over separators and dimmed items and wrapping around.
 * -1 when nothing can be chosen.
 */
export function nextIndex(items, from, dir) {
  const n = items.length;
  for (let step = 1; step <= n; step++) {
    const i = ((from + dir * step) % n + n) % n;
    if (!items[i].separator && itemState(items[i]).enabled) return i;
  }
  return -1;
}

/**
 * @param {object} [opts]
 * @param {Document} [opts.doc]
 * @param {Window} [opts.win]  the window `doc` is in
 * @param {boolean} [opts.keepFocus]  leaves the focus where it is, for a menu
 *   about a text box (text_box_menu.js): leaving the box would save what is
 *   typed in it and drop its selection. The menu's keys are read off the
 *   window from the moment it is created, ahead of the dialogs' own Esc, which
 *   each listens for only while it is open.
 * @returns {{ open: Function, close: Function, isOpen: Function }}
 */
export function createContextMenu({ doc = document, win = doc.defaultView, keepFocus = false } = {}) {
  let menuEl = null;
  let rows = [];        // [{ item, el }] for the choosable items, in order
  let activeIdx = -1;
  let textBox = null;   // the text box a keepFocus menu is about
  let opener = null;    // the element that had focus, to give it back
  let onClose = null;
  let stopListening = () => {};

  const id = `context-menu-${++menusCreated}`;

  const isOpen = () => menuEl !== null;

  function setActive(i) {
    activeIdx = i;
    rows.forEach((r, k) => r.el.classList.toggle('active', k === i));
    if (i < 0) return;
    if (keepFocus) textBox.setAttribute('aria-activedescendant', rows[i].el.id);
    else rows[i].el.focus({ preventScroll: true });
  }

  function close({ restoreFocus = true } = {}) {
    if (!menuEl) return;
    stopListening();
    menuEl.remove();
    menuEl = null;
    rows = [];
    activeIdx = -1;
    const back = opener;
    opener = null;
    const done = onClose;
    onClose = null;
    if (restoreFocus && back && back.isConnected) back.focus({ preventScroll: true });
    if (done) done();
  }

  function choose(i) {
    const { item } = rows[i];
    close();
    item.onSelect?.();
  }

  function onKeydown(e) {
    const items = rows.map((r) => r.item);
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      close();
    } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      const dir = e.key === 'ArrowDown' ? 1 : -1;
      const next = nextIndex(items, activeIdx, dir);
      if (next >= 0) setActive(next);
    } else if (e.key === 'Home' || e.key === 'End') {
      e.preventDefault();
      const next = e.key === 'Home' ? nextIndex(items, -1, 1) : nextIndex(items, items.length, -1);
      if (next >= 0) setActive(next);
    } else if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault();
      // Not a key still held down from what opened the menu.
      if (activeIdx >= 0 && !e.repeat) choose(activeIdx);
    } else if (e.key === 'Tab') {
      e.preventDefault();
      close();
    }
  }

  /** Ties an open `keepFocus` menu to `target`, which has the focus: a screen
   *  reader reads the item the box points at, and the menu closes with the
   *  focus leaving the box, such as for a dialog that opens by itself. */
  function tieTo(target) {
    textBox = target;
    const before = SPOKEN_ATTRIBUTES.map((name) => [name, target.getAttribute(name)]);
    target.setAttribute('aria-controls', id);
    const left = () => close();
    target.addEventListener('blur', left);
    const stop = stopListening;
    stopListening = () => {
      stop();
      target.removeEventListener('blur', left);
      for (const [name, value] of before) {
        if (value === null) target.removeAttribute(name);
        else target.setAttribute(name, value);
      }
    };
  }

  /** The key that closed a `keepFocus` menu, until it is let go. */
  let heldKey = null;

  /** The keys of an open `keepFocus` menu. The box and a dialog around it see
   *  none of them, a letter least of all: it would replace the selected text.
   *  A shortcut (Ctrl+C) closes the menu and does its own work. Nor does the
   *  box see the repeats of a key held down since it closed the menu. */
  function onWindowKeydown(e) {
    if (heldKey !== null && !(e.repeat && e.key === heldKey)) heldKey = null;
    if (!menuEl && heldKey === null) return;
    if (MODIFIER_KEYS.has(e.key)) return;
    if (menuEl && isShortcut(e)) {
      close();
      return;
    }
    e.stopImmediatePropagation();
    e.preventDefault();
    if (!menuEl) return;
    onKeydown(e);
    if (!menuEl) heldKey = e.key;
  }
  if (keepFocus) win.addEventListener('keydown', onWindowKeydown, true);

  /**
   * Shows a menu at `at` (`{ x, y }` in window pixels).
   * @param {object} spec
   * @param {{x:number,y:number}} spec.at
   * @param {Array} spec.items  `{ label, onSelect, disabled?, title?, danger? }`
   *   or `{ separator: true }`; see normalizeItems and itemState.
   * @param {string} [spec.label]  accessible name of the menu
   * @param {boolean} [spec.focusFirst]  start on the first choosable item (a keyboard open)
   * @param {Function} [spec.onClose]  called once when it goes away
   */
  function open({ at, items, label = '', focusFirst = false, onClose: closed = null }) {
    close({ restoreFocus: false });
    const list = normalizeItems(items);
    if (list.length === 0) return;
    opener = keepFocus ? null : doc.activeElement;
    onClose = closed;

    menuEl = doc.createElement('div');
    menuEl.className = 'context-menu';
    menuEl.id = id;
    menuEl.setAttribute('role', 'menu');
    if (label) menuEl.setAttribute('aria-label', label);
    menuEl.tabIndex = -1;
    rows = [];
    for (const item of list) {
      if (item.separator) {
        const sep = doc.createElement('div');
        sep.className = 'context-menu-separator';
        sep.setAttribute('role', 'separator');
        menuEl.appendChild(sep);
        continue;
      }
      const { enabled, tooltip } = itemState(item);
      const el = doc.createElement('div');
      el.className = 'context-menu-item';
      el.setAttribute('role', 'menuitem');
      el.tabIndex = -1;
      el.textContent = item.label;
      if (tooltip) el.title = tooltip;
      if (item.danger) el.classList.add('danger');
      if (!enabled) {
        el.classList.add('dimmed');
        el.setAttribute('aria-disabled', 'true');
      } else {
        const idx = rows.length;
        el.id = `${id}-item-${idx}`;
        el.addEventListener('mousemove', () => { if (activeIdx !== idx) setActive(idx); });
        el.addEventListener('click', () => choose(idx));
        rows.push({ item, el });
      }
      menuEl.appendChild(el);
    }
    // rows holds only the choosable items, so a dimmed one is in the DOM but
    // never in the keyboard order.
    menuEl.style.left = '0px';
    menuEl.style.top = '0px';
    doc.body.appendChild(menuEl);
    const box = menuEl.getBoundingClientRect();
    const spot = clampToViewport(at, { width: box.width, height: box.height },
      { width: win.innerWidth, height: win.innerHeight });
    menuEl.style.left = `${spot.x}px`;
    menuEl.style.top = `${spot.y}px`;

    const outside = (e) => { if (menuEl && !menuEl.contains(e.target)) close({ restoreFocus: false }); };
    const away = () => close({ restoreFocus: false });
    // Scrolling the page closes it; scrolling inside the menu itself doesn't.
    const scrolled = (e) => { if (menuEl && !menuEl.contains(e.target)) away(); };
    if (keepFocus) menuEl.addEventListener('mousedown', (e) => e.preventDefault());
    else menuEl.addEventListener('keydown', onKeydown);
    menuEl.addEventListener('contextmenu', (e) => e.preventDefault());
    doc.addEventListener('pointerdown', outside, true);
    doc.addEventListener('contextmenu', outside, true);
    doc.addEventListener('scroll', scrolled, true);
    doc.addEventListener('wheel', scrolled, { capture: true, passive: true });
    win.addEventListener('blur', away);
    win.addEventListener('resize', away);
    stopListening = () => {
      doc.removeEventListener('pointerdown', outside, true);
      doc.removeEventListener('contextmenu', outside, true);
      doc.removeEventListener('scroll', scrolled, true);
      doc.removeEventListener('wheel', scrolled, true);
      win.removeEventListener('blur', away);
      win.removeEventListener('resize', away);
    };

    // Esc and the arrows work however the menu was opened: it takes the focus,
    // or with keepFocus reads them off the window. A keyboard open also lands
    // on the first item, a pointer open waits for the pointer.
    if (keepFocus) tieTo(doc.activeElement);
    else menuEl.focus({ preventScroll: true });
    if (focusFirst) setActive(nextIndex(rows.map((r) => r.item), -1, 1));
  }

  return { open, close, isOpen };
}
