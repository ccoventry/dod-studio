// shell_nodes.js
// The new look's element helpers (page_shell.js, demos_page.js): making its own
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
