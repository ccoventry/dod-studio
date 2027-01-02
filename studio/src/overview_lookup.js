// overview_lookup.js
// The Kill Map's picture of a demo's map, looked up once and shared by every
// visit to the tab: it reads and base64-encodes an image, so it isn't redone
// on each render. Only a picture is kept: with none, the map can be added or
// the game path put right while the report is open.

/** `load(gamePath, demoPath, mapName)` resolves a picture, or null for none. */
export function createOverviewLookup(load) {
  let last = { key: null, promise: null };

  function of(gamePath, demoPath, mapName) {
    const key = [gamePath, demoPath, mapName].join('|');
    if (last.key === key) return last.promise;
    const lookup = { key, promise: load(gamePath, demoPath, mapName) };
    last = lookup;
    const forget = () => { if (last === lookup) last = { key: null, promise: null }; };
    lookup.promise.then((overview) => { if (!overview) forget(); }, forget);
    return lookup.promise;
  }

  return { of };
}
