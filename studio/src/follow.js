// follow.js
// How the new look keeps up with today's controls without their modules knowing it:
// it redraws whenever something of theirs changes on the page.

/**
 * Runs `update` now, and again whenever one of `targets` changes.
 * @param {(string | Element)[]} targets  elements, or selectors for them
 * @param {MutationObserverInit} options  which changes count
 * @param {() => void} update
 * @returns {() => void}  stops it
 */
export function follow(targets, options, update) {
  const observer = new MutationObserver(update);
  targets.forEach((target) => observer.observe(typeof target === 'string' ? document.querySelector(target) : target, options));
  update();
  return () => observer.disconnect();
}
