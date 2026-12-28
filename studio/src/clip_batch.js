// clip_batch.js
// The running capture batch as the new look's Clips page tells it: which step it is at,
// which clip of how many, and where each clip of the list is in it. No DOM and no
// listening here (clips_batch.js feeds it), and nothing that Studio wasn't told: a clip
// is recording once the game went to it, and recorded once the game said so.

/** Where a clip is in the running batch. */
export const SPOT = { NOW: 'now', NEXT: 'next', WAITING: 'waiting', RECORDED: 'recorded', SKIPPED: 'skipped' };

/** The steps that `index` of `total` counts clips in, and not demos or takes. */
const CLIP_STEPS = ['starting', 'loading', 'capturing'];

export function createClipBatch({ now = () => Date.now() } = {}) {
  let run = null;

  const begin = (test) => ({
    began: now(), test, stage: '', index: 0, total: 0,
    left: null, // the time left, `{ seconds, at }`
    clips: [], // the plan: each clip's demo, counted from 1, and its highlights' uids
    placeOf: new Map(), // uid -> its clip's place in it
    canStopAfter: false,
    at: -1, // the clip the game went to last
    done: new Set(), // the clips the game said it recorded
    skipped: new Map(), // the demos the game skipped, and why
    room: null, // Render While Capturing's hold (#861): 'holding' or 'held'
    stopping: false,
  });

  /** A `capture_status`; `test`: of a test's batch. Returns the run it ended, with how
   *  long it took, or null. */
  function status(payload, { test = false } = {}) {
    if (!payload?.running) {
      const ended = run && { ...run, ms: now() - run.began };
      run = null;
      return ended;
    }
    run ??= begin(test);
    run.stage = payload.stage || '';
    if (CLIP_STEPS.includes(run.stage) && payload.total != null) {
      run.index = Number(payload.index) || 0;
      run.total = Number(payload.total) || 0;
    }
    if (payload.seconds_left != null) run.left = { seconds: payload.seconds_left, at: now() };
    if (run.stage === 'checking') Object.assign(run, { left: null, room: null });
    return null;
  }

  /** `capture_batch_planned`: the clips in the order the game records them. */
  function planned(payload) {
    if (!run) return;
    run.clips = payload?.clips || [];
    run.canStopAfter = payload?.can_stop_after_clip === true;
    run.placeOf = new Map(run.clips.flatMap(({ uids }, i) => uids.map((uid) => [uid, i])));
  }

  /** `capture_fast_forward_to_clip`: the game goes to a clip of a demo. */
  function goTo(payload) {
    const first = run?.clips.findIndex(({ demo }) => demo === payload?.demo_index) ?? -1;
    if (first >= 0) run.at = first + Math.max(1, Number(payload.clip_index) || 1) - 1;
  }

  /** `capture_clip_recorded`. */
  function recorded() {
    if (run && run.at >= 0) run.done.add(run.at);
  }

  /** `capture_demo_skipped`. */
  function skipped(payload) {
    if (run && Number.isInteger(payload?.number)) run.skipped.set(payload.number, String(payload.why || ''));
  }

  const isSkippedAt = (i) => !run.done.has(i) && run.skipped.has(run.clips[i].demo);

  /** The place after `at` that the game goes to next, or -1. */
  const nextPlace = () => run.clips.findIndex((_, i) => i > run.at && !isSkippedAt(i));

  /** Where the clip of the highlight `uid` is, `{ kind, place, total, why }`, or null for
   *  one that isn't in the batch or that nothing more happens to. */
  function spotOf(uid) {
    if (!run || run.test) return null;
    const i = run.placeOf.get(uid);
    if (i === undefined) return null;
    if (run.done.has(i)) return { kind: SPOT.RECORDED };
    if (isSkippedAt(i)) return { kind: SPOT.SKIPPED, why: run.skipped.get(run.clips[i].demo) };
    // Its STOP_RECORD was missed: the game went on, so it is recorded too.
    if (i < run.at) return { kind: SPOT.RECORDED };
    if (run.stage === 'checking') return null;
    if (i === run.at) return { kind: SPOT.NOW };
    if (run.stopping) return null;
    if (i === nextPlace()) return { kind: SPOT.NEXT };
    return { kind: SPOT.WAITING, place: i + 1, total: run.clips.length };
  }

  /** Which clip of how many the game is at, and its highlights' uids. */
  function position() {
    const total = run.clips.length || run.total;
    if (run.at >= 0) return { n: run.at + 1, total, uids: run.clips[run.at].uids };
    return { n: Math.min(run.index + 1, total), total, uids: [] };
  }

  return {
    status, planned, goTo, recorded, skipped, spotOf, position,
    room(state) { if (run) run.room = state || null; },
    /** Whether Stop after this clip was pressed; false again when it could not be asked. */
    stopping(on) { if (run) run.stopping = on; },
    /** Whether the batch can be ended after the clip it is at, with clips left out by it. */
    canStopAfter: () => !!run?.canStopAfter && !run.test && ['loading', 'capturing'].includes(run.stage) && nextPlace() >= 0,
    run: () => run,
  };
}
