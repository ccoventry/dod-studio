// shell_nodes.js
// The new look's element helpers (page_shell.js, settings_page.js): making its own
// elements, and borrowing today's: a control the new look shows somewhere else is
// today's own, moved, so its listeners, state and tooltip come with it.

const SVG = 'http://www.w3.org/2000/svg';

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
