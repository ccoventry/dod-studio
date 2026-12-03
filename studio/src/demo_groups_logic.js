// demo_groups_logic.js
// The pure side of demo groups (#1646): demos that are one match half split
// where the recording player crashed and reconnected. The backend finds them
// (analysis::find_half_parts, sent as the match grouping's `split_halves`);
// the project keeps what the user decided for each set. Nothing here touches
// a demo file.
//
// A saved decision is `{ keys, paths, decision }`: the parts' file keys
// (`<size>-<hash>`, scan_manager.rs) and paths, first part first, and one of
// DECISION. Each part is followed by either: its key through a rename or a
// move, its path through a rewrite in place (a protocol-47 conversion or an
// in-place repair changes the key), so `reconcile` keeps both up to date.
// A part's key is unique among the saved decisions: saving a decision drops
// every older one that shares a part, so a set found again with a part more
// or less replaces its group instead of saving a second, overlapping one.

/** What the user decided for a set of parts. */
export const DECISION = Object.freeze({
  GROUPED: 'grouped',
  NEVER: 'never',
});

const DECISIONS = new Set(Object.values(DECISION));

/** One text for a set of keys, whatever their order. */
export function setId(keys) {
  return [...keys].sort().join('|');
}

/**
 * The saved decisions from a project file's `demoGroups`, keeping only
 * well-formed entries (two or more distinct string keys, a known decision).
 * `paths` is kept when it has one string per key, else left empty. A later
 * entry sharing a part with an earlier one replaces it. Anything else, an
 * older or hand-edited file, reads as no decision.
 */
export function normalizeDemoGroups(raw) {
  if (!Array.isArray(raw)) return [];
  let out = [];
  for (const entry of raw) {
    const keys = entry?.keys;
    if (!Array.isArray(keys) || !DECISIONS.has(entry.decision)) continue;
    if (!keys.every((k) => typeof k === 'string' && k)) continue;
    if (new Set(keys).size !== keys.length || keys.length < 2) continue;
    const paths = Array.isArray(entry.paths) && entry.paths.length === keys.length
      && entry.paths.every((p) => typeof p === 'string') ? entry.paths : [];
    out = withDecision(out, { keys, paths }, entry.decision);
  }
  return out;
}

/**
 * `decisions` with `set` (`{ keys, paths }`) set to `decision`, dropping
 * every earlier decision that shares a part with it.
 */
export function withDecision(decisions, set, decision) {
  const keys = new Set(set.keys);
  return [
    ...decisions.filter((d) => !d.keys.some((k) => keys.has(k))),
    { keys: [...set.keys], paths: [...(set.paths || [])], decision },
  ];
}

/**
 * The backend's split halves as sets of queued demos: `{ half, demos, keys,
 * paths }` per split half whose parts are all in the queue, on disk and
 * scanned (a file key each), parts in the backend's order. A half with a
 * part the queue lacks is left out: offering a set the user can't see would
 * be a guess.
 */
export function splitSets(splitHalves, demos) {
  const byPath = new Map(demos.filter((d) => !d.missing).map((d) => [d.path, d]));
  const out = [];
  for (const half of splitHalves || []) {
    const parts = (half.paths || []).map((p) => byPath.get(p));
    if (parts.length < 2 || parts.some((d) => !d?.file_key)) continue;
    const keys = parts.map((d) => d.file_key);
    if (new Set(keys).size !== keys.length) continue;
    out.push({ half, demos: parts, keys, paths: parts.map((d) => d.path) });
  }
  return out;
}

/**
 * The sets to ask about: found, not put off with Not now in this window
 * (`putOff`, a Set of setId texts), and not already covered by a decision:
 * the same set, or a set whose parts all sit in one decided set (a part of
 * a group left the queue). A set with a part a decision lacks is asked
 * about: the half grew.
 */
export function setsToOffer(sets, decisions, putOff) {
  return sets.filter((s) => !putOff.has(setId(s.keys))
    && !decisions.some((d) => s.keys.every((k) => d.keys.includes(k))));
}

/** Whether every part of `set` is still in the queue and on disk. */
export function isSetWhole(set, demos) {
  const queued = new Set(demos.filter((d) => !d.missing));
  return set.demos.every((d) => queued.has(d));
}

/**
 * Brings saved decisions up to date with the queue: a part whose key no
 * queued demo has, but whose saved path a queued demo has under a new key
 * (rewritten in place), takes that key; a part found by its key at another
 * path (renamed or moved) takes that path. Returns `{ decisions, changed }`.
 */
export function reconcile(decisions, demos) {
  const byKey = new Map();
  const byPath = new Map();
  for (const d of demos) {
    if (d.file_key && !byKey.has(d.file_key)) byKey.set(d.file_key, d);
    byPath.set(d.path, d);
  }
  let changed = false;
  const out = decisions.map((dec) => {
    const keys = [...dec.keys];
    const paths = dec.paths.length === keys.length ? [...dec.paths] : keys.map(() => '');
    keys.forEach((key, i) => {
      if (byKey.has(key)) {
        // A copy at the saved path keeps it; else the path follows the key.
        if (byPath.get(paths[i])?.file_key !== key) {
          paths[i] = byKey.get(key).path;
          changed = true;
        }
        return;
      }
      const rewritten = paths[i] && byPath.get(paths[i]);
      if (rewritten?.file_key && !keys.includes(rewritten.file_key)) {
        keys[i] = rewritten.file_key;
        changed = true;
      }
    });
    return { ...dec, keys, paths };
  });
  return { decisions: out, changed };
}

/** The decisions worth saving: those with a part still in the queue. */
export function decisionsToSave(decisions, demos) {
  const keys = new Set(demos.map((d) => d.file_key).filter(Boolean));
  return decisions.filter((d) => d.keys.some((k) => keys.has(k)));
}

/**
 * Where `demo` sits in a grouped set: `{ keys, part, count }` (`part` from
 * 1), or null. Of two queued copies of a part (one file key) only one is the
 * part: the one at the saved path, else the first in the queue, so a copy
 * isn't badged as a second part 1.
 */
export function groupOf(decisions, demo, demos) {
  const key = demo?.file_key;
  if (!key) return null;
  for (const d of decisions) {
    if (d.decision !== DECISION.GROUPED) continue;
    const at = d.keys.indexOf(key);
    if (at < 0) continue;
    const copies = demos.filter((q) => q.file_key === key);
    const chosen = copies.find((q) => q.path === d.paths[at]) ?? copies[0];
    if (chosen && chosen !== demo) return null;
    return { keys: d.keys, part: at + 1, count: d.keys.length };
  }
  return null;
}

/** The found set that holds `demo`, or null. */
export function foundSetOf(sets, demo) {
  return sets.find((s) => s.demos.includes(demo)) ?? null;
}
