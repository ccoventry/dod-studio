// shell_nodes.js
// Element helpers, mostly the new look's (page_shell.js, demos_page.js, settings_page.js):
// making elements and panels, for which both looks' after_damage_rows.js uses them too, and
// borrowing today's: a control the new look shows somewhere else is today's own, moved, so its
// listeners, state and tooltip come with it.

const SVG = 'http://www.w3.org/2000/svg';

/** The arrow of what opens under it. */
export const DOWN_ICON = 'M7 10l5 5 5-5';

/** An element with a class and a text, either left out. */
export function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

/** The page's one element for `selector`. */
export function find(selector) {
  return document.querySelector(selector);
}

export function button(className, text, { title, onClick } = {}) {
  const node = el('button', className, text);
  node.type = 'button';
  if (title) node.title = title;
  if (onClick) node.addEventListener('click', onClick);
  return node;
}

/**
 * Makes `panel` one that `toggle` opens and closes, shut to begin with. Esc in
 * either shuts it and goes back to `toggle`.
 * @returns {(show: boolean) => void}  opens or shuts it
 */
export function panelOf(toggle, panel) {
  const open = (show) => {
    panel.hidden = !show;
    toggle.setAttribute('aria-expanded', String(show));
  };
  open(false);
  toggle.addEventListener('click', () => open(panel.hidden));
  const shut = (e) => {
    if (e.key !== 'Escape' || panel.hidden) return;
    e.stopPropagation(); // One press, one thing shut.
    open(false);
    toggle.focus();
  };
  [toggle, panel].forEach((node) => node.addEventListener('keydown', shut));
  return open;
}

/** Runs `open(e)` at a click anywhere on `row` but on a control of its own, or one that
 *  ends a drag over its words, which selected some to copy. The row's own arrow is the
 *  button for the keyboard and a screen reader. */
export function onRowPress(row, open) {
  row.addEventListener('click', (e) => {
    if (e.target.closest('button, input, select, textarea, a')) return;
    const chosen = window.getSelection();
    if (String(chosen) && row.contains(chosen.anchorNode)) return;
    open(e);
  });
}

/** One of the design's line icons, from its path. */
export function icon(path, className = 'shell-icon') {
  const svg = document.createElementNS(SVG, 'svg');
  svg.setAttribute('viewBox', '0 0 24 24');
  svg.setAttribute('class', className);
  svg.setAttribute('aria-hidden', 'true');
  const shape = document.createElementNS(SVG, 'path');
  shape.setAttribute('d', path);
  svg.append(shape);
  return svg;
}

/** Moves `node` to the end of `parent`; the answer puts it back where it was. */
export function borrow(node, parent) {
  const home = document.createComment('');
  node.before(home);
  parent.append(node);
  return () => home.replaceWith(node);
}

/** Gives `node` another text; the answer puts the old one back. */
export function retext(node, text) {
  const before = node.textContent;
  node.textContent = text;
  return () => { node.textContent = before; };
}
