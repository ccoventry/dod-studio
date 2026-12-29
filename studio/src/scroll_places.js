// scroll_places.js
// Where each page of the new look was scrolled to. Settings, Players, Demos and Clips
// share one of today's scrolling panes, so without this each would open where the last
// one stood (page_shell.js).

/**
 * @param {HTMLElement} scroller
 * @param {() => string} openPage  the id of the page showing now
 * @returns {{ goTo: (id: string) => void, stop: () => void }}  goTo puts the scroller
 *   where that page was left, or at its top the first time.
 */
export function createScrollPlaces(scroller, openPage) {
  const places = new Map();
  const keep = () => places.set(openPage(), scroller.scrollTop);
  scroller.addEventListener('scroll', keep, { passive: true });
  return {
    goTo: (id) => { scroller.scrollTop = places.get(id) ?? 0; },
    stop: () => scroller.removeEventListener('scroll', keep),
  };
}
