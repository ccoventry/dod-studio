// demo_groups_logic.js
// The pure side of demo groups (#1646): demos that are one match half split
// where the recording player crashed and reconnected. The backend finds them
// (analysis::find_half_parts, sent as the match grouping's `split_halves`);
// the project keeps what the user decided for each set, by the demos' file
// keys (`<size>-<hash>`, scan_manager.rs), so a renamed or moved demo keeps
// its decision. Nothing here touches a demo file.
//
// A saved decision is `{ keys, decision }`: `keys` the parts' file keys,
// first part first, `decision` one of DECISION. A set is matched by its keys
// in any order, so the same parts found again in another order are the same
// set.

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
 * well-formed entries (two or more distinct string keys, a known decision)
 * and the last one for each set. Anything else, an older or hand-edited
 * file, reads as no decision.
 */
export function normalizeDemoGroups(raw) {
  if (!Array.isArray(raw)) return [];
  const bySet = new Map();
  for (const entry of raw) {
    const keys = entry?.keys;
    if (!Array.isArray(keys) || !DECISIONS.has(entry.decision)) continue;
    if (!keys.every((k) => typeof k === 'string' && k)) continue;
    if (new Set(keys).size !== keys.length || keys.length < 2) continue;
    bySet.set(setId(keys), { keys: [...keys], decision: entry.decision });
  }
  return [...bySet.values()];
}

/** The decision saved for `keys`, or null. */
export function decisionFor(decisions, keys) {
  const id = setId(keys);
  return decisions.find((d) => setId(d.keys) === id)?.decision ?? null;
}

/** `decisions` with `keys` set to `decision` (replacing any earlier one). */
export function withDecision(decisions, keys, decision) {
  const id = setId(keys);
  return [...decisions.filter((d) => setId(d.keys) !== id), { keys: [...keys], decision }];
}

/** `decisions` without the one for `keys`. */
export function withoutDecision(decisions, keys) {
  const id = setId(keys);
  return decisions.filter((d) => setId(d.keys) !== id);
}

/**
 * The backend's split halves as sets of queued demos: `{ half, demos, keys }`
 * per split half whose parts are all in the queue, on disk and scanned (a
 * file key each), parts in the backend's order. A half with a part the queue
 * lacks is left out: offering a set the user can't see would be a guess.
 */
export function splitSets(splitHalves, demos) {
  const byPath = new Map(demos.filter((d) => !d.missing).map((d) => [d.path, d]));
  const out = [];
  for (const half of splitHalves || []) {
    const parts = (half.paths || []).map((p) => byPath.get(p));
    if (parts.length < 2 || parts.some((d) => !d?.file_key)) continue;
    const keys = parts.map((d) => d.file_key);
    if (new Set(keys).size !== keys.length) continue;
    out.push({ half, demos: parts, keys });
  }
  return out;
}

/**
 * The sets to ask about: found, not decided in the project, and not put off
 * with Not now in this window (`putOff`, a Set of setId texts).
 */
export function setsToOffer(sets, decisions, putOff) {
  return sets.filter((s) => decisionFor(decisions, s.keys) === null && !putOff.has(setId(s.keys)));
}

/**
 * Where `demo` sits in a grouped set: `{ keys, part, count }` (`part` from
 * 1), or null when no grouped set holds its file key.
 */
export function groupOf(decisions, demo) {
  const key = demo?.file_key;
  if (!key) return null;
  for (const d of decisions) {
    if (d.decision !== DECISION.GROUPED) continue;
    const at = d.keys.indexOf(key);
    if (at >= 0) return { keys: d.keys, part: at + 1, count: d.keys.length };
  }
  return null;
}

/** The found set that holds `demo`, or null. */
export function foundSetOf(sets, demo) {
  if (!demo?.file_key) return null;
  return sets.find((s) => s.keys.includes(demo.file_key)) ?? null;
}
