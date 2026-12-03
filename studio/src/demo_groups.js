// demo_groups.js
// Demo groups (#1646): when a scan or a project load finds demos that are
// one match half split where the recording player crashed and reconnected,
// a toast asks whether to keep them together, with Group / Not now / Never
// for these. The answer is saved in the project (`demoGroups`), by the
// demos' file keys, so a rename keeps it. A grouped demo shows a "Part n/N"
// badge on its queue row, and its right-click menu ungroups it; a found set
// that isn't grouped (Never, Not now, or a closed toast) is grouped from
// the same menu. Nothing touches a demo on disk: the files stay as they are.
//
// The detection is the match grouping's (queue_match_groups.js, after every
// scan and project load), which carries its own progress; this module only
// reads its answer, so it adds no wait of its own. Showing the group as one
// demo in the queue and Highlights, and capture playing the right part per
// clip, is #1646's part 2.

import { logFrontendEvent } from './ipc_bridge.js';
import { setDemoGroupBadge } from './master_pane.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';
import {
  DECISION, foundSetOf, groupOf, normalizeDemoGroups, setId, setsToOffer, splitSets,
  withDecision,
} from './demo_groups_logic.js';

/** The parts' names, for the log and the badge's tooltip. */
function namesOf(demos) {
  return demos.map((d) => d.name || d.path);
}

/**
 * Wires demo groups. `getDemos()` is the queue, `markDirty()` the project's,
 * `renderQueue()` redraws the queue (for the badges). Returns:
 * `getState()` / `setState(raw)` for the project file, `offer(grouping)` for
 * each match grouping's answer, and `menuActions(demo)` for a queue row's
 * right-click menu (`{ group, ungroup }`, each a function or null).
 */
export function createDemoGroups({ getDemos, markDirty, renderQueue }) {
  const W = STRINGS.DEMO_GROUPS;
  let decisions = [];
  // The sets the last grouping found among the queued demos.
  let found = [];
  // Sets put off with Not now in this window: not asked again until the
  // project is opened again.
  const putOff = new Set();
  let prompt = null;

  function badge(demo) {
    const g = groupOf(decisions, demo);
    if (!g) return null;
    const el = document.createElement('span');
    el.className = 'demo-group-badge';
    el.textContent = W.badge(g.part, g.count);
    const byKey = new Map(getDemos().map((d) => [d.file_key, d]));
    el.title = W.badgeTitle(g.keys.map((k) => byKey.get(k)?.name || k));
    el.style.cssText = 'flex-shrink:0;font-size:0.75em;font-weight:normal;color:var(--info-light);border:1px solid var(--info-light);border-radius:2px;padding:0 4px;cursor:help;';
    return el;
  }
  setDemoGroupBadge(badge);

  function decide(set, decision) {
    decisions = withDecision(decisions, set.keys, decision);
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
    if (prompt?.isConnected) return;
    const [set] = setsToOffer(found, decisions, putOff);
    if (!set) return;
    const { half, demos } = set;
    logFrontendEvent(W.offerLog(namesOf(demos), half.reason));
    const answer = (run) => () => { prompt = null; run(); offerNext(); };
    prompt = showToast(W.offer(demos.length, half.recorder_name, half.map, half.server), 'info', 0, {
      sticky: true,
      actions: [
        { label: W.GROUP, onClick: answer(() => {
          decide(set, DECISION.GROUPED);
          showToast(W.groupedToast(demos.length), 'success', 5000);
        }) },
        { label: W.NOT_NOW, onClick: answer(() => {
          putOff.add(setId(set.keys));
          logFrontendEvent(W.decidedLog('not now', namesOf(demos)));
        }) },
        { label: W.NEVER, onClick: answer(() => decide(set, DECISION.NEVER)) },
      ],
    });
  }

  function offer(grouping) {
    const started = performance.now();
    found = splitSets(grouping?.split_halves, getDemos());
    if (found.length) {
      const demos = found.reduce((n, s) => n + s.demos.length, 0);
      logFrontendEvent(W.foundLog(found.length, demos, Math.round(performance.now() - started)));
    }
    offerNext();
  }

  function ungroup(demo) {
    const g = groupOf(decisions, demo);
    if (!g) return;
    const byKey = new Map(getDemos().map((d) => [d.file_key, d]));
    const demos = g.keys.map((k) => byKey.get(k) || { name: k });
    // Ungrouping is a no for this set: it isn't asked about again, and the
    // menu groups it back.
    decide({ keys: g.keys, demos }, DECISION.NEVER);
    showToast(W.ungroupedToast(g.count), 'info', 4000);
  }

  return {
    getState: () => (decisions.length ? decisions.map((d) => ({ keys: [...d.keys], decision: d.decision })) : undefined),
    setState(raw) {
      decisions = normalizeDemoGroups(raw);
      found = [];
      putOff.clear();
      closePrompt();
    },
    offer,
    menuActions(demo) {
      if (groupOf(decisions, demo)) return { ungroup: () => ungroup(demo), group: null };
      const set = foundSetOf(found, demo);
      if (!set) return { ungroup: null, group: null };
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
