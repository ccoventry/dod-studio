// demo_groups.js
// Demo groups (#1646): when a scan or a project load finds demos that are
// one match half split where the recording player crashed and reconnected,
// a toast asks whether to keep them together, with Group / Not now / Never
// for these (a set that rests on the server clock alone is worded as
// less sure). The answer is saved in the project (`demoGroups`), by the
// demos' file keys and paths, so a rename or a rewrite in place keeps it. A grouped demo shows a "Part n/N"
// badge on its queue row, and its right-click menu ungroups it; a found set
// that isn't grouped (Never, Not now, or a closed toast) is grouped from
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
import { isDemoTracked } from './take_index.js';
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

/** The question for a found set, less sure when it rests on the clock. */
function offerText(W, { half, demos }) {
  const text = half.confidence === 'Strong' ? W.offer : W.offerLikely;
  return text(demos.length, half.recorder_name, half.map, half.server);
}

/**
 * Wires demo groups. `getDemos()` is the queue, `markDirty()` the project's,
 * `renderQueue()` redraws the queue and the selected demo's Highlight
 * Details (a group's list changes with it). Returns:
 * `getState()` / `setState(raw)` for the project file, `offer(grouping)` for
 * each match grouping's answer, `replacePart(gone, replacement)` for a part
 * another copy stands in for, and `menuActions(demo)` for a queue row's
 * right-click menu (`{ group, ungroup }`, each a function or null).
 * `isQuiet()` holds the question back while Rescan Recent Sessions opens
 * projects in the background (#1663): it would flash up and vanish with each
 * session the user isn't looking at. The session it reopens asks again.
 */
export function createDemoGroups({ getDemos, markDirty, renderQueue, isQuiet = () => false }) {
  const W = STRINGS.DEMO_GROUPS;
  let decisions = [];
  // The sets the last grouping found among the queued demos.
  let found = [];
  // Sets put off with Not now in this window: not asked again until the
  // project is opened again.
  const putOff = new Set();
  let prompt = null;
  // The set the question on screen is about.
  let asked = null;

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
    openMenu: (view, { at, row, fromKeyboard }) => {
      row.classList.add('context-target');
      menu.open({
        at,
        items: [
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

  // Every part leaves the queue; with work on any of them, asked first.
  async function removeGroup(view) {
    if (view.parts.some(isDemoTracked)
      && !(await themedConfirm(W.removeGroupConfirm(view.parts.length), { destructive: true }))) return;
    view.parts.forEach((d) => removeQueuedDemo(d));
  }

  function decide(set, decision) {
    decisions = withDecision(decisions, set, decision);
    logFrontendEvent(W.decidedLog(decision, namesOf(set.demos)));
    markDirty();
    renderQueue();
  }

  function closePrompt() {
    if (prompt?.isConnected) prompt.remove();
    prompt = null;
  }

  // One question at a time: the next set is asked once this one is answered.
  function offerNext() {
    if (prompt?.isConnected || isQuiet()) return;
    const [set] = setsToOffer(found, decisions, putOff);
    if (!set) return;
    asked = set;
    logFrontendEvent(W.offerLog(namesOf(set.demos), set.half.confidence, set.half.reason));
    // A part removed from the queue while the question was up: the answer
    // would save a set that is no longer there.
    const answer = (run) => () => {
      prompt = null;
      if (isSetWhole(set, getDemos())) run();
      else logFrontendEvent(W.goneLog(namesOf(set.demos)));
      offerNext();
    };
    prompt = showToast(offerText(W, set), 'info', 0, {
      sticky: true,
      actions: [
        { label: W.GROUP, onClick: answer(() => {
          decide(set, DECISION.GROUPED);
          showToast(W.groupedToast(set.demos.length), 'success', 5000);
        }) },
        { label: W.NOT_NOW, onClick: answer(() => {
          putOff.add(setId(set.keys));
          logFrontendEvent(W.decidedLog(W.NOT_NOW_LOG, namesOf(set.demos)));
        }) },
        { label: W.NEVER, onClick: answer(() => decide(set, DECISION.NEVER)) },
      ],
    });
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
    // The question's set may have lost a part since it was asked.
    if (prompt?.isConnected && !found.some((f) => setId(f.keys) === setId(asked.keys))) closePrompt();
    offerNext();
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
      closePrompt();
    },
    offer,
    /** `gone` is leaving the queue and `replacement`, a copy of the same
     *  recording, stays (#1963): it takes `gone`'s place in its group. The
     *  caller redraws the queue and marks the project unsaved. */
    replacePart(gone, replacement) {
      decisions = withPartReplaced(decisions, gone, replacement);
    },
    menuActions(demo) {
      if (groupOf(decisions, demo, getDemos())) return { ungroup: () => ungroup(demo), group: null };
      const set = foundSetOf(found, demo);
      if (!set || !isSetWhole(set, getDemos())) return { ungroup: null, group: null };
      return {
        ungroup: null,
        group: () => {
          // A question still up may be about this set: it is asked again
          // below only if it was about another one.
          closePrompt();
          decide(set, DECISION.GROUPED);
          showToast(W.groupedToast(set.demos.length), 'success', 5000);
          offerNext();
        },
      };
    },
  };
}
