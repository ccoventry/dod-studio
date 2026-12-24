// audit_consolidate.js — the Demo Auditor's Consolidate (#872), the parts
// with no DOM: what the request sends, what the preview and progress lines
// say. audit_consolidate_ui.js does the DOM; native::demo_consolidate plans
// and moves.
import { STRINGS } from './strings.js';
import { wastedSizeText, isNotCopy, shownPath } from './audit_duplicates.js';

const asDemo = (file, size) => ({ path: file.path, size, game_folder: file.in_use === 'game_folder' });

/// What `consolidate_plan` / `consolidate_run` take: each group's kept copy
/// (its first file) and every demo without copies move; the group's other
/// copies are recycled once the backend finds each matches its `keep` byte
/// for byte. A row already marked "Not an exact copy" is a different demo,
/// so it is never sent to be recycled. Groups hold loose copies only: an
/// archive's copy is a backup (#929), never moved or recycled.
export function consolidateRequest({ groups, singles, roots, destination, layout, includeGameFolders }) {
  const keep = [];
  const recycle = [];
  for (const g of groups ?? []) {
    const loose = g.files ?? [];
    if (!loose.length) continue;
    const kept = loose.find((f) => !isNotCopy(g, f.path)) ?? loose[0];
    keep.push(asDemo(kept, g.size));
    loose
      .filter((f) => f !== kept && !isNotCopy(g, f.path))
      .forEach((f) => recycle.push({ ...asDemo(f, g.size), keep: kept.path }));
  }
  (singles ?? []).forEach((s) => keep.push(asDemo(s, s.size)));
  return {
    destination: destination ?? '',
    layout: layout === 'subfolders' ? 'subfolders' : 'flat',
    include_game_folders: !!includeGameFolders,
    roots: roots ?? [],
    keep,
    recycle,
  };
}

/// How many rows are marked "Not an exact copy" and so left out of the
/// request: the preview counts them, or they'd stay behind unexplained.
export function markedDifferent(groups) {
  return (groups ?? []).reduce((n, g) => n + (g.files ?? []).filter((f) => isNotCopy(g, f.path)).length, 0);
}

/// Whether there is anything for Consolidate to work on.
export function hasDemos(groups, singles) {
  return (groups?.length ?? 0) + (singles?.length ?? 0) > 0;
}

/// The preview line for a plan, and whether Move Demos can start. `different`
/// is markedDifferent's count.
export function planView(plan, different = 0) {
  if (!plan) return { text: '', ready: false };
  if (!plan.enough_space) {
    return {
      text: STRINGS.AUDITOR.consolidateNoSpace(wastedSizeText(plan.copy_bytes), wastedSizeText(plan.free_bytes)),
      ready: false,
    };
  }
  if (plan.moves.length === 0 && plan.recycle.length === 0) {
    return { text: STRINGS.AUDITOR.NOTHING_TO_CONSOLIDATE + STRINGS.AUDITOR.consolidateStaying(plan, different), ready: false };
  }
  return { text: STRINGS.AUDITOR.consolidatePreview(plan, wastedSizeText(plan.move_bytes), different), ready: true };
}

/// `consolidate_progress` → the bar's width and the step line. Moves are
/// measured in bytes (a copy between drives is the slow part), checking
/// and recycling in files.
export function consolidateProgressView(p) {
  const files = Math.min(p?.files_done ?? 0, p?.files_total ?? 0);
  const total = p?.files_total ?? 0;
  if (p?.step === 'checking') {
    return {
      pct: total ? Math.round((files / total) * 100) : 0,
      text: STRINGS.AUDITOR.checkingCopiesLine(files, total),
      current: p?.current ?? '',
    };
  }
  if (p?.step === 'recycling') {
    return {
      pct: total ? Math.round((files / total) * 100) : 0,
      text: STRINGS.AUDITOR.recyclingLine(files, total),
      current: '',
    };
  }
  const bytesTotal = p?.bytes_total ?? 0;
  const bytes = Math.min(p?.bytes_done ?? 0, bytesTotal);
  const line = p?.step === 'undoing' ? STRINGS.AUDITOR.undoingLine : STRINGS.AUDITOR.movingLine;
  return {
    pct: bytesTotal ? Math.round((bytes / bytesTotal) * 100) : 0,
    text: line(files, total, wastedSizeText(bytes), wastedSizeText(bytesTotal)),
    current: p?.current ?? '',
  };
}

/// Every file a run or an Undo moved, as `{ from, to }`: the demos, and the
/// original kept beside each one converted from protocol 47 (#1553).
export function movedFiles(outcome) {
  return (outcome?.moved ?? []).flatMap(({ from, to, kept = [] }) => [{ from, to }, ...kept]);
}

/// Where each copy the run recycled went: to its kept demo, which it matched
/// byte for byte, wherever that is now. A queued row on a recycled copy (the
/// Keep pick was another copy) follows it, as rows on moved demos do.
export function recycledFollowPairs(request, outcome) {
  const key = (p) => shownPath(p ?? '').replace(/\//g, '\\').toLowerCase();
  const movedTo = new Map(movedFiles(outcome).map((m) => [key(m.from), m.to]));
  const recycled = new Set((outcome?.recycled ?? []).map(key));
  return (request?.recycle ?? [])
    .filter((c) => c.keep && recycled.has(key(c.path)))
    .map((c) => ({ from: shownPath(c.path), to: movedTo.get(key(c.keep)) ?? shownPath(c.keep) }));
}

/// Demos a delete left without copies (`groups` before it): they join the
/// demos without copies, so Consolidate still moves them.
export function singlesAfterDelete(groups, deleted) {
  const gone = new Set(deleted);
  const out = [];
  for (const g of groups ?? []) {
    const left = g.files.filter((f) => !gone.has(f.path));
    if (left.length === 1 && left.length < g.files.length) {
      out.push({ path: left[0].path, size: g.size, in_use: left[0].in_use ?? null });
    }
  }
  return out;
}
