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

/**
 * `decisions` with `gone`'s place in its set taken by `replacement`, another
 * copy of the same recording (#1963). Unchanged when `gone` is in no set or
 * `replacement` is already a part of one: a part's key stays unique.
 */
export function withPartReplaced(decisions, gone, replacement) {
  if (!gone.file_key || !replacement.file_key) return decisions;
  if (decisions.some((d) => d.keys.includes(replacement.file_key))) return decisions;
  return decisions.map((d) => {
    const at = d.keys.indexOf(gone.file_key);
    if (at < 0) return d;
    const paths = d.paths.length === d.keys.length ? d.paths : d.keys.map(() => '');
    return { ...d, keys: d.keys.with(at, replacement.file_key), paths: paths.with(at, replacement.path) };
  });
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

/**
 * The group view of the grouped set holding `demo`: `{ id, parts, numbers,
 * count }`, `parts` its queued demos first part first (one per part, as
 * `groupOf` picks it), `numbers` each one's place in the saved set (from 1),
 * `count` the saved set's size and `id` its setId, which stays the same
 * while a part is out of the queue. Null when `demo` is in no group or fewer
 * than two of its parts are queued: a group of one is just a demo.
 */
export function groupView(decisions, demo, demos) {
  const g = groupOf(decisions, demo, demos);
  if (!g) return null;
  const parts = [];
  const numbers = [];
  g.keys.forEach((key, i) => {
    const part = demos.find((q) => q.file_key === key && groupOf(decisions, q, demos));
    if (part) {
      parts.push(part);
      numbers.push(i + 1);
    }
  });
  return parts.length >= 2 ? { id: setId(g.keys), parts, numbers, count: g.keys.length } : null;
}

/**
 * The queue's rows with each group folded into one: `rows` are the queue's
 * `{ header }` and `{ demo }` entries in display order (sorted and
 * filtered); `viewOf(demo)` is `groupView` for the queue. A group's row
 * `{ group: view, shown }` takes the place of its first shown part (so a
 * sort puts it where that part goes, not by the group's sums); `shown` is
 * the parts the filters show, which its columns add up. Its shown parts
 * follow as `{ demo, part }` (`part` its number in the saved set) only while
 * `isExpanded(view)`; every other row of a part goes.
 */
export function arrangeQueueRows(rows, viewOf, isExpanded) {
  const visible = new Set(rows.filter((r) => r.demo).map((r) => r.demo));
  const done = new Set();
  const out = [];
  for (const row of rows) {
    const view = row.demo ? viewOf(row.demo) : null;
    if (!view) {
      out.push(row);
      continue;
    }
    if (done.has(view.id)) continue;
    done.add(view.id);
    const shown = view.parts.filter((d) => visible.has(d));
    out.push({ group: view, shown });
    if (isExpanded(view)) {
      view.parts.forEach((demo, i) => {
        if (visible.has(demo)) out.push({ demo, part: view.numbers[i] });
      });
    }
  }
  return out;
}

/** The demos of `arrangeQueueRows`' rows from the top down, each once: a
 *  group's shown parts stand where its row does, open or folded; with
 *  `hiddenParts`, the parts the filters hide as well, in the group's order. */
export function demosInRowOrder(arranged, { hiddenParts = false } = {}) {
  const partsOf = ({ group, shown }) => (hiddenParts ? group.parts : shown);
  return [...new Set(arranged.flatMap((row) => (row.group ? partsOf(row) : row.demo ? [row.demo] : [])))];
}

/** `arrangeQueueRows`' rows with each heading about the demos drawn under it, and
 *  without one that has none. A group's parts are all under its row, which may not
 *  be where a part's own date or folder has its heading. */
export function headingsOfDrawn(arranged) {
  const starts = arranged.flatMap((row, i) => (row.header ? [i] : []));
  const drawn = new Map(starts.map((start, n) => [start, demosInRowOrder(arranged.slice(start + 1, starts[n + 1]))]));
  return arranged.flatMap((row, i) => {
    if (!row.header) return [row];
    const demos = drawn.get(i);
    return demos.length ? [{ header: { ...row.header, demos, text: row.header.textFor(demos) } }] : [];
  });
}

/** The part of a group Launch Preview plays (a preview plays one demo
 *  file): the one holding the first ticked highlight, else the first part
 *  with any highlight, else the first part; null for no parts. */
export function previewPartOf(parts) {
  return parts.find((p) => (p.streaks || []).some((s) => s.selected === true))
    || parts.find((p) => (p.streaks || []).length > 0) || parts[0] || null;
}
