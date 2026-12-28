// follow.js
// How the new look keeps up with today's controls without their modules knowing it:
// it redraws whenever something of theirs changes on the page.

/**
 * Runs `update` now, and again whenever one of `selectors`' elements changes.
 * @param {string[]} selectors
 * @param {MutationObserverInit} options  which changes count
 * @param {() => void} update
 * @returns {() => void}  stops it
 */
export function follow(selectors, options, update) {
  const observer = new MutationObserver(update);
  selectors.forEach((selector) => observer.observe(document.querySelector(selector), options));
  update();
  return () => observer.disconnect();
}
