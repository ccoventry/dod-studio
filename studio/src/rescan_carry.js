// rescan_carry.js
// Carries a rescanned demo's highlight work onto its new highlights.
//
// A rescan (re-adding a demo an older Studio scanned, the rescan offered when
// a project opens, or rescanning a demo changed on disk) makes new highlight
// objects, and a newer Studio may draw a life differently: a grenade kill
// becoming its own highlight changes the highlight's uid (take_index.js), and
// carrying by uid alone silently dropped the work on it.
//
// So: a highlight whose uid is still there and has as many kills keeps its
// work as it was (free, and the usual case). The rest go through the split's
// kill matcher (split_carry.js): same player, same kills in order, same gaps
// between them, never guessed. One that gained a kill between its own is found
// by their ticks. And none goes to another recording put at the demo's path
// (withinRecording).
//
// Whatever finds no single match is named in the activity log and set aside
// with the demo (set_aside.js): a file damaged on disk can scan with fewer
// highlights, or none, and putting the whole file back has to bring the work
// back too (#1972). Every later rescan looks for those again.

import { UNCARRIED_REASON, followedWithoutWork, hasWork, matchByKills, workLossLines } from './split_carry.js';
import { addSetAside, allHighlights, gaveWayCount, highlightsSetAside, withinRecording } from './set_aside.js';
import { hasKillClock } from './kill_clock.js';
import { applyMatchedWork } from './set_aside_work.js';
import { fileNameOf } from './path_display.js';
import { STRINGS } from './strings.js';

/** What names a highlight within one recording, wherever its file is: the
 *  uid (take_index.js) without the path. */
function idIn(streak) {
  const kills = streak.kills || [];
  return `${streak.player_index}#${kills[0]?.[0] ?? streak.start_tick}#${kills.at(-1)?.[0] ?? streak.end_tick}`;
}

/** Where `from`'s kills sit in the one highlight of `fresh` that has them all at
 *  the same ticks with any others between, or null: a newer Studio can read a kill
 *  an older one missed in the middle of a life (#2273). Every tick being the same says it
 *  is the same moment, so the victims, whose names it may read now, aren't
 *  compared. */
function withMoreBetween(from, fresh) {
  const kills = from.kills || [];
  const found = (fresh?.streaks || []).filter((s) => s.player_index === from.player_index).flatMap((to) => {
    let next = 0;
    const at = kills.map((kill) => {
      const k = (to.kills || []).findIndex((other, i) => i >= next && other[0] === kill[0] && other[2] === kill[2]);
      next = k < 0 ? Infinity : k + 1;
      return k;
    });
    return at.length > 0 && !at.includes(-1) ? [{ to, at }] : [];
  });
  return found.length === 1 ? found[0] : null;
}

/** Puts those of `entries`, `{ from, reason }`, that `fresh` has at their own ticks
 *  (withMoreBetween) in `result.carried`, and returns the rest. `isOnlyApart`: only
 *  where a kill came between them, which matchByKills can't find. */
function findByTicks(fresh, entries, taken, result, isOnlyApart) {
  return entries.filter((entry) => {
    const { from } = entry;
    const found = entry.reason === UNCARRIED_REASON.TAKEN ? null : withMoreBetween(from, fresh);
    if (!found || (isOnlyApart && found.at.every((k, i) => i === 0 || k === found.at[i - 1] + 1))) return true;
    const { to, at } = found;
    if (taken?.has(to)) {
      entry.reason = UNCARRIED_REASON.TAKEN;
      return true;
    }
    taken?.add(to);
    const range = from.capturedRange;
    const captured = range && at[range.start] !== undefined && at[range.end] !== undefined
      ? { start: at[range.start], end: at[range.end] } : null;
    result.carried.push({
      from, to, piece: fresh, narrowed: false, captured, at,
      start_index: at[from.start_index ?? 0] ?? at[0],
      end_index: at[from.end_index ?? at.length - 1] ?? at.at(-1),
    });
    return false;
  });
}

/** Finds each of `worked` in `fresh`: by its id, then by its kills, and by their
 *  ticks: first where a kill came between them, as another life can look like
 *  the old one, else for what the kills don't tell. `all` has
 *  every highlight of the scans before, and `taken` is matchByKills'. What it
 *  found stays in `worked`'s order: of work set aside, the newest is first. */
function findIn(all, fresh, worked, taken) {
  const result = { carried: [], uncarried: [] };
  const freshById = new Map((fresh?.streaks || []).map((s) => [idIn(s), s]));
  const rest = [];
  worked.forEach((from) => {
    const to = freshById.get(idIn(from));
    if (to && !taken?.has(to) && (to.kills || []).length === (from.kills || []).length) {
      taken?.add(to);
      const last = Math.max((to.kills || []).length - 1, 0);
      result.carried.push({
        from, to, piece: fresh, exact: true, narrowed: false,
        start_index: from.start_index ?? 0,
        end_index: from.end_index ?? last,
        captured: from.capturedRange,
      });
    } else {
      rest.push(from);
    }
  });
  const left = findByTicks(fresh, rest.map((from) => ({ from })), taken, result, true);
  const isTaken = ({ reason }) => reason === UNCARRIED_REASON.TAKEN;
  const unplaced = left.filter((entry) => !isTaken(entry)).map(({ from }) => from);
  if (unplaced.length > 0) matchByKills(all, [fresh], unplaced, taken, result);
  result.uncarried = [...left.filter(isTaken), ...findByTicks(fresh, result.uncarried, taken, result, false)];
  const place = new Map(worked.map((s, i) => [s, i]));
  result.carried.sort((a, b) => place.get(a.from) - place.get(b.from));
  return result;
}

/** Whether `fresh` is the recording `previous` listed, moved as a whole (its start
 *  cut off): two or more lives of two or more kills that fit it, on a clock that
 *  runs, say so, as matchByKills takes only matches moved by one offset. The
 *  lives with no work on them say it too, but not the ones set aside, which can
 *  be another recording's. */
function isMovedAsAWhole(previous, fresh) {
  if (!hasKillClock(fresh)) return false;
  const own = { streaks: previous?.streaks || [] };
  const lives = { carried: [], uncarried: [] };
  matchByKills(own, [fresh], own.streaks.filter((s) => (s.kills || []).length > 1), null, lives);
  return lives.carried.length > 1;
}

/** withinRecording for the demo's own work. Whether the file moved as a whole is
 *  only looked at, once, when a match is turned down: it takes every highlight. */
function ownWithin(previous, fresh) {
  let isMoved = null;
  return (matches) => {
    const kept = withinRecording(matches, fresh?.file_key);
    if (kept.carried.length === matches.carried.length) return kept;
    isMoved ??= isMovedAsAWhole(previous, fresh);
    return isMoved ? matches : kept;
  };
}

/** findIn for the demo's own work, each highlight taken once, with only what
 *  `isWithin` lets through. Work that found its place taken by a match turned
 *  down looks again, until a look turns none down. */
function findOwn(all, fresh, own, isWithin) {
  const result = { carried: [], uncarried: [] };
  const taken = new Set();
  for (let looking = own; looking.length > 0;) {
    const matches = findIn(all, fresh, looking, new Set(taken));
    const found = isWithin(matches);
    found.carried.forEach((c) => taken.add(c.to));
    result.carried.push(...found.carried);
    const isLate = ({ reason }) => found.carried.length < matches.carried.length && reason === UNCARRIED_REASON.TAKEN;
    result.uncarried.push(...found.uncarried.filter((u) => !isLate(u)));
    looking = found.uncarried.filter(isLate).map((u) => u.from);
  }
  return result;
}

/**
 * Matches `previous`'s worked-on highlights, and the ones earlier rescans set
 * aside with it, to `fresh`'s (the same demo, scanned again). The demo's own
 * go first, as work done since wins. Another recording can have been put at the
 * demo's path, so both go by withinRecording. Pure: changes nothing. Same shape as
 * matchSplitHighlights, with `exact: true` on the matches by id; `pick` is where
 * those a running batch was sent with went when they have no work on them.
 */
export function matchRescanHighlights(previous, fresh) {
  const own = (previous?.streaks || []).filter(hasWork);
  const all = { streaks: allHighlights(previous) };
  const isWithin = ownWithin(previous, fresh);
  const found = findOwn(all, fresh, own, isWithin);
  const uncarried = found.uncarried.map((u) => ({ reason: UNCARRIED_REASON.OTHER_MOMENT, ...u }));
  const result = { carried: found.carried, uncarried, holder: fresh };
  const taken = new Set(found.carried.map((c) => c.to));
  const aside = withinRecording(findIn(all, fresh, highlightsSetAside(previous), null), fresh?.file_key);
  const pick = isWithin(findIn(all, fresh, followedWithoutWork(previous?.streaks), null)).carried;
  return Object.assign(addSetAside(result, aside, taken), { pick });
}

/** matchRescanHighlights for `row`'s set-aside highlights alone, in another
 *  file of the same recording: a highlight there with work of its own keeps it. */
export function matchSetAside(row, fresh) {
  const taken = new Set((fresh.streaks || []).filter(hasWork));
  const found = withinRecording(findIn({ streaks: allHighlights(row) }, fresh, highlightsSetAside(row), null), fresh.file_key);
  return addSetAside({ carried: [], uncarried: [], holder: row }, found, taken);
}

/** Whether `copies`, `[{ found }]`, have all the work set aside with `row` between them. */
export function allFound(row, copies) {
  return highlightsSetAside(row).every((s) => copies.some(({ found }) => found.has(s)));
}

/** Which of the highlights set aside with `row` are in `copy`. */
export function setAsideFoundIn(row, copy) {
  const lacks = new Set(matchSetAside(row, copy).setAside);
  return new Set(highlightsSetAside(row).filter((s) => !lacks.has(s)));
}

/**
 * Puts the work on the new highlights. Returns old uid -> new uid for the
 * take index, leaving out the uids that didn't change. `options` are
 * applyMatchedWork's.
 */
export function applyRescanWork(previous, result, options) {
  const renames = applyMatchedWork(previous, result, options);
  [...renames].forEach(([from, to]) => { if (from === to) renames.delete(from); });
  return renames;
}

/**
 * What a scan's rescans did with the work, over every demo it rescanned:
 * `reports` is `[{ previous, result }]`. One toast for the whole scan (null
 * when no rescanned highlight had work on it), and activity log lines: a
 * summary, then for each demo that set aside or narrowed anything, its name
 * and one line per highlight.
 */
export function rescanReport(reports) {
  const total = reports.reduce((n, r) => n + r.result.withWork, 0);
  if (total === 0) return { toast: null, log: [] };
  const kept = reports.reduce((n, r) => n + r.result.carried.length + r.result.joined.length, 0);
  const gaveWay = reports.reduce((n, r) => n + gaveWayCount(r.result), 0);
  const log = [STRINGS.MAIN.rescanCarryLog(kept, total, reports.filter((r) => r.result.withWork > 0).length)];
  reports.forEach(({ previous, result }) => {
    const lines = workLossLines(previous, result, {
      narrowed: STRINGS.MAIN.rescanNarrowedLog,
      uncarried: STRINGS.MAIN.rescanUncarriedLog,
      reasons: STRINGS.MAIN.RESCAN_UNCARRIED_REASON,
    });
    if (lines.length > 0) log.push(STRINGS.MAIN.rescanDemoLog(fileNameOf(previous.path)), ...lines);
  });
  return {
    toast: {
      text: STRINGS.MAIN.rescanCarryToast(kept, total) + STRINGS.MAIN.leftOutNote(gaveWay),
      type: kept === total && gaveWay === 0 ? 'success' : 'warning',
    },
    log,
  };
}
