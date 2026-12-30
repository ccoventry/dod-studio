// demo_groups.js
// Demo groups (#1646): when a scan or a project load finds demos that are
// one match half split where the recording player crashed and reconnected,
// the Master Demo Queue's needs-attention panel (queue_attention.js) asks
// whether to keep them together, naming each demo, with Group / Never for
// these and a dismiss for Not now (a set that rests on the server clock
// alone is worded as less sure). The answer is saved in the project (`demoGroups`), by the
// demos' file keys and paths, so a rename or a rewrite in place keeps it. A grouped demo shows a "Part n/N"
// badge on its queue row, and its right-click menu ungroups it; a found set
// that isn't grouped (Never, or Not now) is grouped from
// the same menu. Nothing touches a demo on disk: the files stay as they are.
//
// The detection is the match grouping's (queue_match_groups.js, after every
// scan and project load), which carries its own progress; this module only
// reads its answer, so it adds no wait of its own. A grouped set shows as
// one queue row (queue_group_row.js) with its parts under a ▸, and one
// Highlight Details list (detail_pane.js); each part stays its own demo, so
// capture plays every highlight from the part it is in (#1646 part 2).

import { logFrontendEvent } from './ipc_bridge.js';
import { setDemoGroupBadge, setQueueGroups, removeQueuedDemo } from './master_pane.js';
import { createContextMenu } from './context_menu.js';
import { copyOfDemo, createDemoFileActions } from './demo_menu_actions.js';
import { isDemoTracked } from './take_index.js';
import { busyRemoveText, demoJobOf } from './queue_demo_jobs.js';
import { themedConfirm } from './themed_confirm.js';
import { setDetailGroupParts } from './detail_pane.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';
import {
  DECISION, decisionsToSave, foundSetOf, groupOf, groupView, isSetWhole, normalizeDemoGroups, reconcile,
  setId, setsToOffer, splitSets, withDecision, withPartReplaced,
} from './demo_groups_logic.js';

/** The parts' names, for the log and the badge's tooltip. */
function namesOf(demos) {
  return demos.map((d) => d.name || d.path);
}

/**
 * Wires demo groups. `getDemos()` is the queue, `markDirty()` the project's,
 * `renderQueue()` redraws the queue and the selected demo's Highlight
 * Details (a group's list changes with it). Returns:
 * `getState()` / `setState(raw)` for the project file, `offer(grouping)` for
 * each match grouping's answer, `replacePart(gone, replacement)` for a part
 * another copy or its repaired demo stands in for, and `menuActions(demo)` for a queue row's
 * right-click menu (`{ group, ungroup }`, each a function or null).
 * `startReview(paths, opts)` (review_mode.js) and `ensureDemoFiles(demos)`
 * (demo_file_recheck.js) are for the half's own right-click menu.
 * `isQuiet()` holds the question back while Rescan Recent Sessions opens
 * projects in the background (#1663): it would flash up and vanish with each
 * session the user isn't looking at. The session it reopens asks again.
 * The question itself is the panel's: `offers()` lists the sets to ask
 * about, `answer(set, DECISION.GROUPED | DECISION.NEVER | null)` records the
 * reply (null is Not now).
 */
export function createDemoGroups({
  getDemos, markDirty, renderQueue, isQuiet = () => false, startReview = () => {}, ensureDemoFiles = async () => true,
}) {
  const W = STRINGS.DEMO_GROUPS;
  const file = createDemoFileActions(ensureDemoFiles);
  let decisions = [];
  // The sets the last grouping found among the queued demos.
  let found = [];
  // Sets put off with Not now in this window: not asked again until the
  // project is opened again.
  const putOff = new Set();
  // The sets already written to the activity log as offered, by setId.
  const announced = new Set();
  // The sets the panel last drew a question for, so a change redraws it.
  let offeredShown = '';

  function badge(demo) {
    const demos = getDemos();
    const g = groupOf(decisions, demo, demos);
    if (!g) return null;
    const el = document.createElement('span');
    el.className = 'demo-group-badge';
    el.textContent = W.badge(g.part, g.count);
    const byKey = new Map(demos.map((d) => [d.file_key, d]));
    el.title = W.badgeTitle(g.keys.map((k) => byKey.get(k)?.name || k));
    el.style.cssText = 'flex-shrink:0;font-size:0.75em;font-weight:normal;color:var(--info-light);border:1px solid var(--info-light);border-radius:2px;padding:0 4px;cursor:help;';
    return el;
  }
  setDemoGroupBadge(badge);

  // A group is one queue row and one Highlight Details list (part 2):
  // the parts stay separate demos, so capture plays each highlight from
  // the part it is in. Which groups are open is this window's alone, by the
  // saved set, so a group stays open when one of its parts leaves the queue.
  const open = new Set();
  const viewOf = (demo) => groupView(decisions, demo, getDemos());
  const menu = createContextMenu();
  setQueueGroups({
    viewOf,
    isExpanded: (view) => open.has(view.id),
    toggle: (view) => {
      if (!open.delete(view.id)) open.add(view.id);
    },
    ungroup: (view) => ungroup(view.parts[0]),
    openMenu: (view, { at, row, fromKeyboard }) => {
      // A half's folder is its first part's, or the next one's while that is missing.
      const here = view.parts.find((d) => !d.missing);
      const gone = !here && STRINGS.CONTEXT_MENU.DEMO_MISSING;
      row.classList.add('context-target');
      menu.open({
        at,
        items: [
          { label: W.MENU_REVIEW, disabled: gone, onSelect: () => reviewHalf(view) },
          { separator: true },
          { label: STRINGS.CONTEXT_MENU.OPEN_FOLDER, disabled: gone, onSelect: () => file.openFolder(here) },
          { label: STRINGS.CONTEXT_MENU.COPY_NAME, title: view.parts[0].name, onSelect: () => copyOfDemo(view.parts[0].name || '', STRINGS.CONTEXT_MENU.WHAT_NAME, view.parts[0]) },
          { separator: true },
          { label: W.MENU_UNGROUP, onSelect: () => ungroup(view.parts[0]) },
          { separator: true },
          { label: W.MENU_REMOVE_GROUP, onSelect: () => removeGroup(view), danger: true },
        ],
        label: W.groupMenuLabel(view.parts[0].name || view.parts[0].path),
        focusFirst: fromKeyboard,
        onClose: () => row.classList.remove('context-target'),
      });
    },
  });
  setDetailGroupParts(viewOf);

  /** Every part's highlights, as the demo row's own Review does one demo's. */
  function reviewHalf(view) {
    startReview(view.parts.map((d) => d.path), { covers: document.querySelector('#review-covers-select')?.value });
  }

  /** Whether a part has a Split or Repair running, with a toast saying so. */
  function refuseBusyGroup(view) {
    const busy = view.parts.filter((d) => demoJobOf(d));
    if (busy.length) showToast(W.removeGroupRefused(busyRemoveText(busy)), 'warning', 8000);
    return busy.length > 0;
  }

  // Every part leaves the queue; with work on any of them, asked first. A
  // group with a part being split or repaired stays whole (#2137).
  async function removeGroup(view) {
    if (refuseBusyGroup(view)) return;
    if (view.parts.some(isDemoTracked)
      && !(await themedConfirm(W.removeGroupConfirm(view.parts.length), { destructive: true }))) return;
    // Split all may have started a part's split during the confirm.
    if (refuseBusyGroup(view)) return;
    view.parts.forEach((d) => removeQueuedDemo(d));
  }

  function decide(set, decision) {
    decisions = withDecision(decisions, set, decision);
    logFrontendEvent(W.decidedLog(decision, namesOf(set.demos)));
    markDirty();
    renderQueue();
  }

  /** The sets the panel asks about: found, whole in the queue, not decided
   *  and not put off. Empty while the batch runs. */
  function offers() {
    if (isQuiet()) return [];
    return setsToOffer(found, decisions, putOff).filter((set) => isSetWhole(set, getDemos()));
  }

  /** Writes each set the panel is newly asked about to the activity log, once. */
  function logNewOffers(sets) {
    for (const set of sets) {
      const id = setId(set.keys);
      if (announced.has(id)) continue;
      announced.add(id);
      logFrontendEvent(W.offerLog(namesOf(set.demos), set.half.confidence, set.half.reason));
    }
  }

  /** The reply to an offer: a decision, or null for Not now. */
  function answer(set, decision) {
    // A part removed from the queue while the question was up: the answer
    // would save a set that is no longer there.
    if (!isSetWhole(set, getDemos())) {
      logFrontendEvent(W.goneLog(namesOf(set.demos)));
    } else if (decision) {
      decide(set, decision);
      if (decision === DECISION.GROUPED) showToast(W.groupedToast(set.demos.length), 'success', 5000);
      return;
    } else {
      putOff.add(setId(set.keys));
      logFrontendEvent(W.decidedLog(W.NOT_NOW_LOG, namesOf(set.demos)));
    }
    renderQueue();
  }

  function offer(grouping) {
    found = splitSets(grouping?.split_halves, getDemos());
    // Parts renamed, moved or rewritten in place since the decision.
    const caught = reconcile(decisions, getDemos());
    if (caught.changed) {
      decisions = caught.decisions;
      markDirty();
      renderQueue();
    }
    // The panel shows the question: draw it when what it asks changed.
    const asked = offers();
    logNewOffers(asked);
    const shown = asked.map((s) => setId(s.keys)).join('\n');
    if (shown !== offeredShown) {
      offeredShown = shown;
      renderQueue();
    }
  }

  function ungroup(demo) {
    const demos = getDemos();
    const g = groupOf(decisions, demo, demos);
    if (!g) return;
    const saved = decisions.find((d) => d.keys === g.keys);
    const byKey = new Map(demos.map((d) => [d.file_key, d]));
    // Ungrouping is a no for this set: it isn't asked about again, and the
    // menu groups it back.
    decide({ keys: g.keys, paths: saved?.paths, demos: g.keys.map((k) => byKey.get(k) || { name: k }) }, DECISION.NEVER);
    showToast(W.ungroupedToast(g.count), 'info', 4000);
  }

  return {
    getState() {
      const keep = decisionsToSave(decisions, getDemos());
      return keep.length ? keep.map((d) => ({ keys: [...d.keys], paths: [...d.paths], decision: d.decision })) : undefined;
    },
    setState(raw) {
      decisions = normalizeDemoGroups(raw);
      found = [];
      putOff.clear();
      announced.clear();
      offeredShown = '';
    },
    offer,
    offers,
    answer,
    /** `gone` is leaving the queue and `replacement`, a copy of the same
     *  recording (#1963) or its repaired demo (#2081), stays: it takes
     *  `gone`'s place in its saved answer, and the log says so, since the saved
     *  group's keys change with no other line saying why. The caller redraws
     *  the queue and marks the project unsaved. Returns whether there was a
     *  place to take: with none, there is none to give back either. */
    replacePart(gone, replacement) {
      const next = withPartReplaced(decisions, gone, replacement);
      const at = next.findIndex((d, i) => d !== decisions[i]);
      const changed = next[at];
      // A group shown open stays open under its new keys.
      if (changed && open.delete(setId(decisions[at].keys))) open.add(setId(changed.keys));
      decisions = next;
      if (changed) logFrontendEvent(W.partReplacedLog(changed.decision, ...namesOf([gone, replacement])));
      return Boolean(changed);
    },
    menuActions(demo) {
      if (groupOf(decisions, demo, getDemos())) return { ungroup: () => ungroup(demo), group: null };
      const set = foundSetOf(found, demo);
      if (!set || !isSetWhole(set, getDemos())) return { ungroup: null, group: null };
      return {
        ungroup: null,
        group: () => {
          decide(set, DECISION.GROUPED);
          showToast(W.groupedToast(set.demos.length), 'success', 5000);
        },
      };
    },
  };
}
