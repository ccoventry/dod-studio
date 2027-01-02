import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

// The game's `review_event`s as review_mode.js turns them into toasts and
// row changes.

vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('./ipc_bridge.js', () => ({
  startHighlightReview: vi.fn(),
  stopHighlightReview: vi.fn(() => Promise.resolve()),
  checkRunningGame: vi.fn(() => Promise.resolve({ state: "none" })),
  logFrontendEvent: vi.fn(),
  reviewHookDllMissing: vi.fn(() => Promise.resolve(null)),
}));
vi.mock('./running_game_guard.js', () => ({ closeGameWithOtherSettings: vi.fn() }));
vi.mock('./steam_guard.js', () => ({ ensureSteamReady: vi.fn(() => Promise.resolve(true)) }));
// Its own tests: batch_in_game.test.js.
vi.mock('./batch_in_game.js', () => ({ refuseWhileBatchInGame: () => null }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));

const { listen } = await import('@tauri-apps/api/event');
const { startHighlightReview, stopHighlightReview, logFrontendEvent } = await import('./ipc_bridge.js');
const { closeGameWithOtherSettings } = await import('./running_game_guard.js');
const { showToast } = await import('./toast.js');
const { STRINGS } = await import('./strings.js');
const { initReviewMode } = await import('./review_mode.js');
const { streakUid } = await import('./take_index.js');

/** Wires review mode against a page with only its button, and returns the
 *  `review_event` handler it registered, with its startReview. */
function wire({ demos = [], onChanged = vi.fn(), answersLook = null, hltvPick = null } = {}) {
  const button = { addEventListener: vi.fn(), disabled: false };
  globalThis.document = {
    querySelector: (selector) => (selector === '#review-highlights-btn' ? button : null),
  };
  const { setAnswersLook, startReview } = initReviewMode({
    getDemos: () => demos,
    getCheckedPaths: () => [],
    getShownPaths: () => [],
    onChanged,
    hltvPick,
    getGamePath: () => '',
  });
  setAnswersLook(answersLook);
  const call = listen.mock.calls.find(([name]) => name === 'review_event');
  return Object.assign(call[1], { startReview });
}

describe('review_event toasts', () => {
  beforeEach(() => {
    listen.mockClear();
    showToast.mockClear();
    stopHighlightReview.mockClear();
  });

  it('says a review is running when the game refused what Studio sent (#880)', () => {
    const onEvent = wire();
    onEvent({ payload: { kind: 'refused', command: 'viewdemo' } });
    expect(showToast).toHaveBeenCalledTimes(1);
    const [message, type, , options] = showToast.mock.calls[0];
    expect(message).toBe(STRINGS.REVIEW.refusedToast('viewdemo'));
    expect(type).toBe('warning');
    expect(options.action.label).toBe(STRINGS.REVIEW.STOP);
    options.action.onClick();
    expect(stopHighlightReview).toHaveBeenCalledTimes(1);
  });

  it('a Stop that could not be sent says so in an error toast (#1807)', async () => {
    const onEvent = wire();
    onEvent({ payload: { kind: 'refused', command: 'viewdemo' } });
    const { action } = showToast.mock.calls[0][3];
    showToast.mockClear();
    stopHighlightReview.mockRejectedValueOnce(new Error('pipe closed'));
    action.onClick();
    await Promise.resolve();
    await Promise.resolve();
    expect(showToast).toHaveBeenCalledWith(STRINGS.REVIEW.stopFailed(new Error('pipe closed')), 'error');
  });

  it("puts the game form's kill range and note on the row, quietly (#1139)", () => {
    const streak = { player_index: 2, kills: [[10, 1, 'K98'], [20, 2, 'K98'], [30, 3, 'K98']], curation: 'Keep' };
    const onChanged = vi.fn();
    const onEvent = wire({ demos: [{ path: 'a.dem', streaks: [streak] }], onChanged });
    onEvent({ payload: { kind: 'edit', demo: 'a.dem', key: streakUid('a.dem', streak), from: 2, to: 3, note: 'flick' } });
    expect(streak).toMatchObject({ start_index: 1, end_index: 2, notes: 'flick', curation: 'Keep' });
    expect(onChanged).toHaveBeenCalledTimes(1);
    expect(showToast).not.toHaveBeenCalled();
  });

  it("in the new look ticks each Yes, and its end counts the Keeps the review left", async () => {
    const { startHighlightReview } = await import('./ipc_bridge.js');
    startHighlightReview.mockResolvedValue({ count: 3, launched: false });
    (await import('./running_game_guard.js')).closeGameWithOtherSettings.mockResolvedValue(true);
    const streaks = [10, 20, 30, 40].map((tick) => ({ player_index: 2, kills: [[tick, tick, 'K98']], viewdemo_times: [tick] }));
    const action = { label: 'Open Clips', onClick: vi.fn() };
    const onEvent = wire({ demos: [{ path: 'a.dem', streaks }], answersLook: { ended: ({ keeps, maybes }) => ({ more: ` ${keeps} and ${maybes}.`, action }) } });
    const answer = (streak, verdict) => onEvent({ payload: { kind: 'answer', demo: 'a.dem', key: streakUid('a.dem', streak), verdict, from: 1, to: 1 } });
    await onEvent.startReview(['a.dem'], { covers: 'all' });
    answer(streaks[0], 'yes');
    answer(streaks[1], 'yes');
    answer(streaks[1], 'skip');
    answer(streaks[2], 'yes');
    answer(streaks[3], 'maybe');
    expect(streaks.map((s) => s.selected === true)).toEqual([true, false, true, false]);
    onEvent({ payload: { kind: 'ended', reason: 'stopped' } });
    const [text, , , options] = showToast.mock.calls.at(-1);
    expect(text).toBe(`${STRINGS.REVIEW.endedToast('stopped', 5)} 2 and 1.`);
    expect(options.action).toBe(action);
    // One that ends on a demo that doesn't load says it too.
    await onEvent.startReview(['a.dem'], { covers: 'all' });
    answer(streaks[1], 'yes');
    onEvent({ payload: { kind: 'ended', reason: 'load_timeout', demo: 'a.dem' } });
    expect(showToast.mock.calls.at(-1)[0]).toMatch(/ 1 and 0\.$/);
    expect(showToast.mock.calls.at(-1)[3].action).toBe(action);
  });

  it('shows nothing for an end this Studio did not start', () => {
    const onEvent = wire();
    onEvent({ payload: { kind: 'ended', reason: 'stopped' } });
    expect(showToast).not.toHaveBeenCalled();
  });
});

describe('review_event for a highlight no longer in the queue (#2252)', () => {
  beforeEach(() => {
    listen.mockClear();
    logFrontendEvent.mockClear();
  });

  it('an answer for a highlight no longer in the queue writes one line to the activity log', () => {
    const onChanged = vi.fn();
    const onEvent = wire({ onChanged });
    const answer = { kind: 'answer', demo: 'gone.dem', key: 'gone.dem#2#10#30', verdict: 'yes', from: 1, to: 3 };
    onEvent({ payload: answer });
    expect(logFrontendEvent.mock.calls).toEqual([[STRINGS.REVIEW.answerNotInQueueLog(answer)]]);
    expect(onChanged).not.toHaveBeenCalled();
  });

  it('a kill range and note for a highlight no longer in the queue writes one line to the activity log', () => {
    const onEvent = wire();
    const edit = { kind: 'edit', demo: 'gone.dem', key: 'gone.dem#2#10#30', from: 2, to: 3, note: 'flick' };
    onEvent({ payload: edit });
    expect(logFrontendEvent.mock.calls).toEqual([[STRINGS.REVIEW.editNotInQueueLog(edit)]]);
  });

  describe('with a review sent', () => {
    const KILLS = [[10, 1, 'K98'], [20, 2, 'K98'], [30, 3, 'K98']];
    const answer = (streak, sent) => ({ payload: { kind: 'answer', demo: 'a.dem', key: streakUid('a.dem', streak), verdict: 'yes', from: 1, to: 3, note: '', ...sent } });
    async function reviewing(streaks) {
      const demos = [{ path: 'a.dem', is_pov: true, streaks }];
      const onEvent = wire({ demos });
      startHighlightReview.mockResolvedValue({ count: streaks.length, launched: false });
      closeGameWithOtherSettings.mockResolvedValue(true);
      expect(await onEvent.startReview(['a.dem'], { covers: 'all' })).toBe(null);
      showToast.mockClear();
      return { demos, onEvent };
    }
    const streakAt = (at) => ({ player_index: 2, kills: KILLS.map(([t, ...rest]) => [t + at, ...rest]), viewdemo_times: [1, 2, 3].map((t) => t + at) });

    it('a note and Kill Range changed here meanwhile stay as an answer comes', async () => {
      const streak = streakAt(0);
      const { onEvent } = await reviewing([streak]);
      onEvent({ payload: { kind: 'started', count: 1 } });
      Object.assign(streak, { notes: 'typed here', start_index: 1, end_index: 1 });
      onEvent(answer(streak));
      expect(streak).toMatchObject({ curation: 'Keep', notes: 'typed here', start_index: 1, end_index: 1 });
    });

    it('a long note goes to the game as far as it can send it back, so letters taken out there are out once', async () => {
      const letters = Array.from({ length: 600 }, (_, i) => String.fromCharCode(0x4e00 + i)).join('');
      const streak = { ...streakAt(0), notes: letters };
      const { onEvent } = await reviewing([streak]);
      const box = startHighlightReview.mock.calls.at(-1)[0][0].note;
      expect(box).toBe(letters.slice(0, 500));
      onEvent({ payload: { kind: 'started', count: 1 } });
      onEvent(answer(streak, { note: box.slice(5) }));
      expect(streak.notes).toBe(letters.slice(5));
    });

    it('a Kill Range and note put back here to what the review was sent stay', async () => {
      const streak = { ...streakAt(0), notes: 'old' };
      const { onEvent } = await reviewing([streak]);
      onEvent({ payload: { kind: 'started', count: 1 } });
      onEvent(answer(streak, { from: 2, note: 'new' }));
      const asSent = { notes: 'old', start_index: 0, end_index: 2 };
      Object.assign(streak, asSent);
      onEvent(answer(streak, { from: 2, note: 'new' }));
      expect(streak).toMatchObject(asSent);
    });

    it('a note cleared and a Kill Range widened in the game are written', async () => {
      const streak = { ...streakAt(0), notes: 'old', start_index: 1, end_index: 1 };
      const { onEvent } = await reviewing([streak]);
      onEvent({ payload: { kind: 'started', count: 1 } });
      onEvent(answer(streak));
      expect(streak).toMatchObject({ notes: '', start_index: 0, end_index: 2 });
    });

    it('a review started while another was on its way is told from it', async () => {
      const streaks = [{ ...streakAt(0), notes: 'old' }, streakAt(100)];
      const { onEvent } = await reviewing(streaks);
      startHighlightReview.mockResolvedValue({ count: 1, launched: false });
      streaks[1].curation = 'Keep';
      await onEvent.startReview(['a.dem'], { covers: 'keep' });
      expect(startHighlightReview.mock.calls.at(-1)[0]).toHaveLength(1);
      onEvent({ payload: { kind: 'started', count: 2 } });
      onEvent(answer(streaks[0], { note: 'new' }));
      expect(streaks[0].notes).toBe('new');
    });

    it('a second review of as many highlights keeps what it was sent, not what the first changed', async () => {
      const streak = { ...streakAt(0), notes: 'old' };
      const { onEvent } = await reviewing([streak]);
      await onEvent.startReview(['a.dem'], { covers: 'all' });
      onEvent({ payload: { kind: 'started', count: 1 } });
      onEvent(answer(streak, { note: 'new' }));
      onEvent({ payload: { kind: 'started', count: 1 } });
      onEvent(answer(streak, { note: 'old' }));
      expect(streak.notes).toBe('new');
    });

    it("an earlier review's answer, which comes before this one's start, leaves a newer note", async () => {
      const streak = { ...streakAt(0), notes: 'typed after Studio came back' };
      const { onEvent } = await reviewing([streak]);
      onEvent(answer(streak));
      expect(streak).toMatchObject({ curation: 'Keep', notes: 'typed after Studio came back' });
    });

    it('From here plays on in time, not one player at a time (#1142)', async () => {
      const at = (player, t) => ({ player_index: 1, target_player: player, spectated: true, kills: [[t * 100, t, 'K98']], viewdemo_times: [t] });
      const onEvent = wire({
        demos: [{ path: 'a.dem', is_pov: false, streaks: [at('alice', 100), at('alice', 1500), at('bob', 1010)] }],
        hltvPick: { choice: () => 'all', players: () => [], refresh: () => {} },
      });
      const { querySelector } = document;
      document.querySelector = (selector) => (selector === '#review-order-select' ? { value: 'player' } : querySelector(selector));
      const played = async (options) => {
        startHighlightReview.mockClear();
        await onEvent.startReview(['a.dem'], { covers: 'all', fromGame: true, ...options });
        return startHighlightReview.mock.calls[0][0].map((h) => h.kill_times[0]);
      };
      expect(await played({ startFrom: 1000 })).toEqual([100, 1010, 1500]);
      expect(await played({})).toEqual([100, 1500, 1010]);
    });

    it('its end counts what was lost once for each highlight, an earlier review\'s too, and not what landed after all', async () => {
      const [streak, other] = [streakAt(0), streakAt(100)];
      const demos = [{ path: 'a.dem', is_pov: true, streaks: [streak, other] }];
      const onEvent = wire({ demos });
      closeGameWithOtherSettings.mockResolvedValue(true);
      const end = async () => {
        showToast.mockClear();
        onEvent({ payload: { kind: 'ended', reason: 'done' } });
        return showToast.mock.calls[0]?.[0];
      };
      // Read before the send resolves: what the game kept while Studio was closed.
      startHighlightReview.mockImplementation(async () => {
        onEvent(answer(streak, { key: 'gone' }));
        onEvent({ payload: { ...answer(streak, { key: 'only edited' }).payload, kind: 'edit' } });
        return { count: 2, launched: false };
      });
      await onEvent.startReview(['a.dem'], { covers: 'all' });
      expect(await end()).toContain('2 highlights you answered or edited in the game are no longer');
      startHighlightReview.mockResolvedValue({ count: 2, launched: false });
      await onEvent.startReview(['a.dem'], { covers: 'all' });
      const [demo] = demos.splice(0, 1);
      onEvent(answer(streak));
      onEvent({ payload: { ...answer(other).payload, kind: 'edit' } });
      demos.push(demo);
      onEvent(answer(streak));
      onEvent({ payload: { ...answer(other).payload, kind: 'edit' } });
      expect(await end()).not.toContain('no longer');
    });

    it('the first lost answer is said at once, the rest with it at the end', async () => {
      const streaks = [streakAt(0), streakAt(100)];
      const { demos, onEvent } = await reviewing(streaks);
      demos.length = 0; // another project
      onEvent(answer(streaks[0]));
      onEvent(answer(streaks[0], { verdict: 'no' }));
      onEvent(answer(streaks[1]));
      expect(showToast.mock.calls.map(([text, type]) => [text, type])).toEqual([
        ['1 highlight you answered or edited in the game is no longer in the project, so that could not be saved.', 'warning'],
      ]);
      onEvent({ payload: { kind: 'ended', reason: 'done' } });
      expect(showToast.mock.calls[1][0]).toBe('Review finished: 0 answers saved. 2 highlights you answered or edited in the game are no longer in the project, so those could not be saved.');
      expect(showToast.mock.calls[1][1]).toBe('warning');
    });

    describe('left by an earlier Studio', () => {
      const kept = new Map();
      beforeEach(() => {
        kept.clear();
        let now = 1000;
        vi.spyOn(Date, 'now').mockImplementation(() => { now += 1000; return now; });
        vi.stubGlobal('localStorage', { getItem: (k) => kept.get(k) ?? null, setItem: (k, v) => kept.set(k, v), removeItem: (k) => kept.delete(k) });
      });
      afterEach(() => { vi.unstubAllGlobals(); vi.restoreAllMocks(); });
      const sentId = () => startHighlightReview.mock.calls.at(-1)[3];
      const reopened = (demos) => { listen.mockClear(); return wire({ demos }); };

      it('an answer that waited in the game is held against what that review was sent', async () => {
        const [widened, changedHere] = [{ ...streakAt(0), notes: 'old', start_index: 1, end_index: 2 }, { ...streakAt(100), start_index: 1, end_index: 2 }];
        const { demos } = await reviewing([widened, changedHere]);
        const first = sentId();
        Object.assign(changedHere, { curation: 'Keep', selected: true, start_index: 0, end_index: 2 });
        const onEvent = reopened(demos);
        startHighlightReview.mockImplementation(async () => {
          onEvent({ payload: { kind: 'started', count: 2, id: first } });
          onEvent(answer(widened, { from: 1, to: 3, note: '' }));
          onEvent(answer(changedHere, { from: 2, to: 3, verdict: 'no' }));
          return { count: 2, launched: false };
        });
        await onEvent.startReview(['a.dem'], { covers: 'all' });
        expect(widened).toMatchObject({ curation: 'Keep', start_index: 0, end_index: 2, notes: '' });
        expect(changedHere).toMatchObject({ curation: 'Keep', selected: true, start_index: 0, end_index: 2 });
        // This review's own answer is the last word again.
        onEvent({ payload: { kind: 'started', count: 2, id: sentId() } });
        onEvent(answer(widened, { verdict: 'no' }));
        expect(widened.curation).toBe('Skip');
        showToast.mockClear();
        onEvent({ payload: { kind: 'ended', reason: 'done' } });
        expect(showToast.mock.calls[0][0]).toContain('1 highlight changed both here and, while DoD Studio was closed, in the game keeps what you set here.');
      });

      it('a review that could not be sent leaves what the last one holds', async () => {
        const streak = { ...streakAt(0), notes: 'old' };
        const { demos } = await reviewing([streak]);
        const before = [...kept.values()];
        const onEvent = reopened(demos);
        streak.notes = 'newer';
        startHighlightReview.mockRejectedValue(new Error('refused'));
        await onEvent.startReview(['a.dem'], { covers: 'all' }).catch(() => { /* the send failed, as this test has it */ });
        const held = (values) => JSON.parse(values[0])[0][1];
        expect(held([...kept.values()])).toMatchObject(held(before));
      });

      /** A review of one highlight takes the lines of `sent`, of which Studio's crash leaves
       *  saved what the first `saved` did; then `last` comes in the next Studio. */
      async function crashed(sent, saved, last) {
        const streak = { ...streakAt(0), notes: 'old' };
        const { demos, onEvent } = await reviewing([streak]);
        onEvent({ payload: { kind: 'started', count: 1, id: sentId() } });
        const saves = [{ ...streak }, ...sent.map((line) => { onEvent(answer(streak, line)); return { ...streak }; })];
        demos[0].streaks = [saves[saved]];
        reopened(demos)(answer(saves[saved], last));
        return saves[saved];
      }

      it('what was done in the game and not saved before a crash comes back with the next answer', async () => {
        const edit = (from, note) => ({ kind: 'edit', verdict: undefined, from, to: 3, note });
        const now = { curation: 'Keep', start_index: 1, end_index: 2, notes: 'the flick' };
        const last = { from: 2, to: 3, note: 'the flick' };
        expect(await crashed([edit(2, 'the flick')], 0, last)).toMatchObject(now);
        for (const saved of [0, 1, 2]) expect(await crashed([edit(3, 'a try'), edit(2, 'the flick')], saved, last)).toMatchObject(now);
      });

      it('an answer changed in the game after a crash that lost the first is written', async () => {
        const yes = { note: 'old' };
        for (const saved of [0, 1]) expect((await crashed([yes], saved, { ...yes, verdict: 'no' })).curation).toBe('Skip');
      });

      it("once a review has started, what is kept is that one's, whatever an earlier one still sent", async () => {
        const streak = { ...streakAt(0), notes: 'old' };
        const { onEvent } = await reviewing([streak]);
        const first = [...kept.values()][0];
        onEvent(answer(streak, { note: 'new' }));
        expect([...kept.values()][0]).not.toBe(first);
        onEvent({ payload: { kind: 'started', count: 1, id: sentId() } });
        expect([...kept.values()][0]).toBe(first);
      });

      it('a highlight that kept what was set here is told of at one end only', async () => {
        const streak = streakAt(0);
        const { demos } = await reviewing([streak]);
        streak.curation = 'Keep';
        const onEvent = reopened(demos);
        const end = async () => {
          await onEvent.startReview(['a.dem'], { covers: 'all' });
          showToast.mockClear();
          onEvent({ payload: { kind: 'ended', reason: 'done' } });
          return showToast.mock.calls[0][0];
        };
        onEvent(answer(streak, { verdict: 'no' }));
        expect(await end()).toContain('keeps what you set here');
        expect(await end()).not.toContain('keeps what you set here');
      });

      it("what can't be kept leaves no older review's in its place", async () => {
        const { onEvent } = await reviewing([streakAt(0)]);
        expect(kept.size).toBe(1);
        localStorage.setItem = () => { throw new Error('full'); };
        await onEvent.startReview(['a.dem'], { covers: 'all' });
        expect(kept.size).toBe(0);
      });
    });
  });

  it('an answer that lands on its row writes nothing to the activity log', () => {
    const streak = { player_index: 2, kills: [[10, 1, 'K98'], [20, 2, 'K98'], [30, 3, 'K98']], start_index: 0, end_index: 2 };
    const onEvent = wire({ demos: [{ path: 'a.dem', streaks: [streak] }] });
    onEvent({ payload: { kind: 'answer', demo: 'a.dem', key: streakUid('a.dem', streak), verdict: 'yes', from: 1, to: 3 } });
    expect(logFrontendEvent).not.toHaveBeenCalled();
  });
});

describe('startReview with a demo whose file is missing (#1376)', () => {
  const streak = (player) => ({ player_index: player, kills: [[10, 1, 'K98'], [20, 2, 'K98'], [30, 3, 'K98']], curation: 'Keep', viewdemo_times: [1, 2, 3] });
  const demos = () => ['a.dem', 'b.dem'].map((name) => ({ path: `C:/demos/${name}`, name, streaks: [streak(1)] }));

  async function review(settle, options = {}) {
    const { startHighlightReview } = await import('./ipc_bridge.js');
    startHighlightReview.mockReset();
    startHighlightReview.mockResolvedValue({ count: 1, launched: true });
    (await import('./running_game_guard.js')).closeGameWithOtherSettings.mockResolvedValue(true);
    const list = demos();
    const button = { addEventListener: vi.fn(), disabled: false };
    globalThis.document = { querySelector: (s) => (s === '#review-highlights-btn' ? button : null) };
    const { startReview } = initReviewMode({
      getDemos: () => list, getCheckedPaths: () => [], getShownPaths: () => [], onChanged: vi.fn(), getGamePath: () => '', settleMissingDemos: settle(list),
    });
    const result = await startReview(list.map((d) => d.path), { covers: 'all', ...options });
    return { result, sent: startHighlightReview.mock.calls[0]?.[0], list };
  }

  it('reviews the rest of the queue when the missing demo was skipped', async () => {
    const { sent, result } = await review((list) => async () => ({ ok: true, touched: true, dropped: new Set([list[0]]) }));
    expect(result).toBeNull();
    expect(sent.map((h) => h.demo)).toEqual(['C:/demos/b.dem']);
  });

  it('tells the check whether the game asked for the review (#1993)', async () => {
    const settle = vi.fn(async () => ({ ok: true, touched: false, dropped: new Set() }));
    await review(() => settle);
    expect(settle.mock.calls[0][1]).toEqual({ fromGame: false });
    await review(() => settle, { fromGame: true });
    expect(settle.mock.calls[1][1]).toEqual({ fromGame: true });
  });

  it('sends nothing when the pop-up was closed', async () => {
    const { sent, result } = await review(() => async () => ({ ok: false, touched: false, dropped: new Set() }));
    expect(result).toBe(STRINGS.REVIEW.NOT_STARTED);
    expect(sent).toBeUndefined();
  });

  it('reviews a located demo under its new path', async () => {
    const { sent } = await review((list) => async () => {
      list[0].path = 'C:/demos/moved/a.dem';
      return { ok: true, touched: true, dropped: new Set() };
    });
    expect(sent.map((h) => h.demo).sort()).toEqual(['C:/demos/b.dem', 'C:/demos/moved/a.dem']);
  });

  it('reviews the rest when a demo leaves the queue before the review is sent', async () => {
    const { sent, result } = await review((list) => async () => {
      list.splice(0, 1);
      return { ok: true, touched: false, dropped: new Set() };
    });
    expect(result).toBeNull();
    expect(sent.map((h) => h.demo)).toEqual(['C:/demos/b.dem']);
  });

  it('says nothing is left when the only demo was skipped', async () => {
    const { sent, result } = await review((list) => async () => ({ ok: true, touched: true, dropped: new Set(list) }));
    expect(sent).toBeUndefined();
    expect(result).toBe(STRINGS.REVIEW.nothingLeftAfterSkip(2));
  });
});

describe("the queue's order (#1741)", () => {
  const streak = () => ({ player_index: 1, kills: [[10, 1, 'K98'], [20, 2, 'K98'], [30, 3, 'K98']], viewdemo_times: [1, 2, 3] });

  /** Clicks Review highlights over demos added as a, b, c and drawn as c, a, b;
   *  returns the demos of the review sent, in order. */
  async function click({ ticked = [], settle = async () => ({ ok: true, touched: false, dropped: new Set() }), noWads = [] } = {}) {
    const { startHighlightReview } = await import('./ipc_bridge.js');
    startHighlightReview.mockReset();
    startHighlightReview.mockResolvedValue({ count: 1, launched: true });
    (await import('./running_game_guard.js')).closeGameWithOtherSettings.mockResolvedValue(true);
    const list = ['a.dem', 'b.dem', 'c.dem'].map((name) => ({ path: name, name, streaks: [streak()] }));
    const drawn = ['c.dem', 'a.dem', 'b.dem'];
    const button = { addEventListener: vi.fn(), disabled: false };
    globalThis.document = { querySelector: (s) => (s === '#review-highlights-btn' ? button : null) };
    initReviewMode({
      getDemos: () => list,
      getCheckedPaths: () => ticked,
      getShownPaths: () => drawn,
      inQueueOrder: (paths) => drawn.filter((p) => paths.includes(p)),
      onChanged: vi.fn(),
      getGamePath: () => '',
      settleMissingDemos: (missing) => settle(missing, list),
      leaveOutMissingWads: async () => new Set(noWads),
    });
    button.addEventListener.mock.calls.find(([name]) => name === 'click')[1]();
    await vi.waitFor(() => expect(startHighlightReview).toHaveBeenCalled());
    return startHighlightReview.mock.calls[0][0].map((h) => h.demo);
  }

  it('with none ticked, plays the shown demos from the top row down', async () => {
    expect(await click()).toEqual(['c.dem', 'a.dem', 'b.dem']);
  });

  it('plays ticked demos in the order of their rows, not of the ticks', async () => {
    expect(await click({ ticked: ['b.dem', 'c.dem'] })).toEqual(['c.dem', 'b.dem']);
  });

  it('keeps the order when a demo was located at a new path', async () => {
    const settle = async (missing, list) => {
      expect(missing.map((d) => d.path)).toEqual(['c.dem', 'a.dem', 'b.dem']);
      list[2].path = 'moved/c.dem';
      return { ok: true, touched: true, dropped: new Set() };
    };
    expect(await click({ settle })).toEqual(['moved/c.dem', 'a.dem', 'b.dem']);
  });

  it('keeps the order of the rest when a missing demo is skipped', async () => {
    const settle = async (missing, list) => ({ ok: true, touched: true, dropped: new Set([list[0]]) });
    expect(await click({ settle })).toEqual(['c.dem', 'b.dem']);
  });

  it('keeps the order of the rest when a demo is left out for a missing WAD file', async () => {
    expect(await click({ noWads: ['a.dem'] })).toEqual(['c.dem', 'b.dem']);
  });
});

describe('startReview and Steam (#1598)', () => {
  const streak = { player_index: 1, kills: [[10, 1, 'K98'], [20, 2, 'K98'], [30, 3, 'K98']], curation: 'Keep', viewdemo_times: [1, 2, 3] };

  // The other describes start reviews with Steam ready and no game running.
  afterEach(async () => {
    (await import('./steam_guard.js')).ensureSteamReady.mockResolvedValue(true);
    (await import('./ipc_bridge.js')).checkRunningGame.mockResolvedValue({ state: 'none' });
    (await import('./ipc_bridge.js')).reviewHookDllMissing.mockResolvedValue(null);
  });

  async function review({ running, steamReady, fromGame = false, noHookDll = null }) {
    const ipc = await import('./ipc_bridge.js');
    ipc.reviewHookDllMissing.mockResolvedValue(noHookDll);
    const { ensureSteamReady } = await import('./steam_guard.js');
    ipc.startHighlightReview.mockReset();
    ipc.startHighlightReview.mockResolvedValue({ count: 1, launched: !running });
    ipc.checkRunningGame.mockResolvedValue({ state: running === true ? "match" : running || "none" });
    ensureSteamReady.mockReset();
    ensureSteamReady.mockResolvedValue(steamReady);
    (await import('./running_game_guard.js')).closeGameWithOtherSettings.mockResolvedValue(true);
    const list = [{ path: 'C:/demos/a.dem', name: 'a.dem', streaks: [streak] }];
    const button = { addEventListener: vi.fn(), disabled: false };
    globalThis.document = { querySelector: (s) => (s === '#review-highlights-btn' ? button : null) };
    const { startReview } = initReviewMode({
      getDemos: () => list, getCheckedPaths: () => [], getShownPaths: () => [], onChanged: vi.fn(), getGamePath: () => '',
    });
    const result = await startReview(['C:/demos/a.dem'], { covers: 'all', fromGame });
    return { result, sent: ipc.startHighlightReview.mock.calls.length > 0, asked: ensureSteamReady.mock.calls.length, button };
  }

  it('checks Steam before it has to start the game, and starts nothing without it', async () => {
    const { result, sent, asked, button } = await review({ running: false, steamReady: false });
    expect(asked).toBe(1);
    expect(sent).toBe(false);
    expect(result).toBe(STRINGS.REVIEW.NOT_STARTED);
    expect(button.disabled).toBe(false);
  });

  it('starts the game once Steam is ready', async () => {
    const { result, sent, asked } = await review({ running: false, steamReady: true });
    expect(asked).toBe(1);
    expect(sent).toBe(true);
    expect(result).toBeNull();
  });

  it('names its button to the question about a game with other settings, which gives it the focus back (#2608)', async () => {
    const { closeGameWithOtherSettings } = await import('./running_game_guard.js');
    closeGameWithOtherSettings.mockClear();
    const { button } = await review({ running: 'mismatch', steamReady: true });
    expect(closeGameWithOtherSettings.mock.calls).toEqual([[null, { button }]]);
    expect(closeGameWithOtherSettings.mock.calls[0][1].button).toBe(button);
  });

  it('refuses a review that would start a game without the hook DLL, before it asks about Steam (#2273)', async () => {
    showToast.mockClear();
    const noHookDll = "DoD Studio's hook DLL isn't in C:/Studio/goldsrc-hooks, ...";
    const { result, sent, asked, button } = await review({ running: false, steamReady: true, noHookDll });
    expect(result).toBe(noHookDll);
    expect(showToast).toHaveBeenCalledWith(noHookDll, 'error');
    expect(asked).toBe(0);
    expect(sent).toBe(false);
    expect(button.disabled).toBe(false);
    // A game open with other launch settings would be closed for a new one:
    // it stays, and nothing is asked.
    const { closeGameWithOtherSettings } = await import('./running_game_guard.js');
    closeGameWithOtherSettings.mockClear();
    expect((await review({ running: 'mismatch', steamReady: true, noHookDll })).sent).toBe(false);
    expect(closeGameWithOtherSettings).not.toHaveBeenCalled();
    // One the review goes to, or that asked for it itself, needs no start.
    expect((await review({ running: true, steamReady: true, noHookDll })).sent).toBe(true);
    expect((await review({ running: false, steamReady: true, noHookDll, fromGame: true })).sent).toBe(true);
  });

  it('sends to a running game without asking about Steam', async () => {
    const { sent, asked } = await review({ running: true, steamReady: false });
    expect(asked).toBe(0);
    expect(sent).toBe(true);
  });

  it("doesn't ask about Steam when the game itself asked for the review", async () => {
    const { sent, asked } = await review({ running: false, steamReady: false, fromGame: true });
    expect(asked).toBe(0);
    expect(sent).toBe(true);
  });
});

describe('startReview with a demo the game cannot load: a missing WAD (#1592), or damage before its map', () => {
  const streak = () => ({ player_index: 1, kills: [[10, 1, 'K98'], [20, 2, 'K98'], [30, 3, 'K98']], curation: 'Keep', viewdemo_times: [1, 2, 3] });
  const demos = () => ['a.dem', 'b.dem'].map((name) => ({ path: `C:/demos/${name}`, name, streaks: [streak()] }));

  async function review(leaveOutMissingWads, list = demos()) {
    const { startHighlightReview } = await import('./ipc_bridge.js');
    startHighlightReview.mockReset();
    startHighlightReview.mockResolvedValue({ count: 1, launched: true });
    (await import('./running_game_guard.js')).closeGameWithOtherSettings.mockResolvedValue(true);
    const button = { addEventListener: vi.fn(), disabled: false };
    globalThis.document = { querySelector: (s) => (s === '#review-highlights-btn' ? button : null) };
    const { startReview } = initReviewMode({
      getDemos: () => list, getCheckedPaths: () => [], getShownPaths: () => [], onChanged: vi.fn(), getGamePath: () => 'C:/g/hl.exe', leaveOutMissingWads,
    });
    const result = await startReview(list.map((d) => d.path), { covers: 'all' });
    return { result, sent: startHighlightReview.mock.calls[0]?.[0] };
  }

  it('asks about every reviewed demo and reviews the rest without it', async () => {
    const leaveOut = vi.fn(async () => new Set(['C:/demos/a.dem']));
    const { sent, result } = await review(leaveOut);
    expect(leaveOut).toHaveBeenCalledWith(['C:/demos/a.dem', 'C:/demos/b.dem'], 'C:/g/hl.exe');
    expect(result).toBeNull();
    expect(sent.map((h) => h.demo)).toEqual(['C:/demos/b.dem']);
  });

  it('leaves out one damaged before its map starts, and names it', async () => {
    const { showToast } = await import('./toast.js');
    const [a, b] = demos();
    const noMap = (demo) => ({ ...demo, damage: {}, signon_maps: [] });
    const { sent } = await review(async () => new Set(), [noMap(a), b]);
    expect(sent.map((h) => h.demo)).toEqual(['C:/demos/b.dem']);
    expect(showToast).toHaveBeenCalledWith(STRINGS.NO_MAP_DEMOS.leftOut(['a.dem'], 'review'), 'warning', 12000);
    const none = await review(async () => new Set(), [noMap(a), noMap(b)]);
    expect([none.sent, none.result]).toEqual([undefined, STRINGS.REVIEW.nothingLeftAfterSkip(2)]);
  });

  it('sends nothing when every demo is left out', async () => {
    const { sent, result } = await review(async () => new Set(['C:/demos/a.dem', 'C:/demos/b.dem']));
    expect(sent).toBeUndefined();
    expect(result).toBe(STRINGS.REVIEW.nothingLeftAfterSkip(2));
  });
});

describe('countNow', () => {
  const streak = (at, curation, player) => ({ player_index: 1, kills: [[at, at, 'K98']], viewdemo_times: [at], curation, target_player: player });
  const list = [
    { path: 'a.dem', is_pov: true, streaks: [streak(1, 'Keep'), streak(2, 'Keep'), streak(3, 'Skip')] },
    { path: 'h.dem', is_pov: false, streaks: [streak(4, 'Keep', 'm00cat'), streak(5, 'Keep', 'stealth')] },
  ];
  const recorders = [{ id: '1', names: ['m00cat'], label: 'm00cat' }];

  /** The count, and how many highlights a click then sends. */
  async function both({ covers = 'all', ticked = [], choice = 'missing', picked = [], box = null, sameHighlights }) {
    const { startHighlightReview } = await import('./ipc_bridge.js');
    startHighlightReview.mockReset();
    startHighlightReview.mockResolvedValue({ count: 1, launched: true });
    (await import('./running_game_guard.js')).closeGameWithOtherSettings.mockResolvedValue(true);
    const button = { addEventListener: vi.fn(), disabled: false };
    const select = box && { addEventListener: vi.fn(), appendChild: vi.fn() };
    let picker = box ?? choice;
    globalThis.document = {
      querySelector: (s) => ({ '#review-highlights-btn': button, '#review-covers-select': { value: covers }, '#review-hltv-select': select })[s] ?? null,
      createElement: () => ({}),
    };
    const { countNow } = initReviewMode({
      getDemos: () => list, getCheckedPaths: () => ticked, getShownPaths: () => ['a.dem', 'h.dem'], onChanged: vi.fn(), getGamePath: () => '',
      getRecorders: () => recorders, recorderOf: () => null, leaveOutMissingWads: async () => new Set(), sameHighlights,
      hltvPick: { choice: () => picker, players: () => picked, refresh: vi.fn() },
    });
    picker = choice;
    const count = countNow();
    button.addEventListener.mock.calls.find(([type]) => type === 'click')[1]();
    if (count) await vi.waitFor(() => expect(startHighlightReview).toHaveBeenCalled());
    return [count, startHighlightReview.mock.calls[0]?.[0].length ?? 0];
  }

  it('is what a click sends: the marks, the ticked demos and the HLTV players', async () => {
    expect(await both({})).toEqual([4, 4]);
    expect(await both({ covers: 'keep' })).toEqual([3, 3]);
    expect(await both({ covers: 'keep', ticked: ['h.dem'] })).toEqual([1, 1]);
    expect(await both({ covers: 'keep', choice: 'all' })).toEqual([4, 4]);
    expect(await both({ choice: 'picked', ticked: ['h.dem'], picked: [{ id: '2', names: ['stealth'] }] })).toEqual([1, 1]);
    expect(await both({ covers: 'maybe' })).toEqual([0, 0]);
  });

  it('takes the default players when the one picked has left the queue', async () => {
    expect(await both({ choice: 'gone', ticked: ['h.dem'] })).toEqual([1, 1]);
  });

  it('goes by what the HLTV box shows once a project picks a player it doesn\'t list', async () => {
    expect(await both({ box: 'all', choice: 'gone', ticked: ['h.dem'] })).toEqual([2, 2]);
  });

  it('leaves a copy out, and reads the marks of a highlight\'s other copies', async () => {
    const [first, second] = list[0].streaks;
    const sameHighlights = {
      markOf: (s) => (s === second ? 'Skip' : s.curation),
      reviewSkips: () => new Map([[streakUid('h.dem', list[1].streaks[0]), streakUid('a.dem', first)]]),
    };
    expect(await both({ covers: 'keep', choice: 'all' })).toEqual([4, 4]);
    expect(await both({ covers: 'keep', choice: 'all', sameHighlights })).toEqual([2, 2]);
  });
});

describe('isReviewing (#1963)', () => {
  async function start(settleMissingDemos, options = {}) {
    listen.mockClear();
    const bridge = await import('./ipc_bridge.js');
    bridge.startHighlightReview.mockReset();
    let sent;
    bridge.startHighlightReview.mockImplementation(() => new Promise((resolve) => { sent = () => resolve({ count: 1, launched: true }); }));
    (await import('./running_game_guard.js')).closeGameWithOtherSettings.mockResolvedValue(true);
    const list = [{ path: 'a.dem', streaks: [{ player_index: 1, kills: [[10, 1, 'K98'], [20, 2, 'K98'], [30, 3, 'K98']], viewdemo_times: [1, 2, 3] }] }];
    globalThis.document = { querySelector: (s) => (s === '#review-highlights-btn' ? { addEventListener: vi.fn(), disabled: false } : null) };
    const mode = initReviewMode({
      getDemos: () => list, getCheckedPaths: () => [], getShownPaths: () => [], onChanged: vi.fn(), getGamePath: () => '',
      leaveOutMissingWads: async () => new Set(), settleMissingDemos,
    });
    expect(mode.isReviewing()).toBe(false);
    const done = mode.startReview(['a.dem'], { covers: 'all', ...options });
    return { mode, list, done, sent: () => sent?.(), isSent: () => !!sent, onEvent: listen.mock.calls.find(([name]) => name === 'review_event')[1] };
  }

  it('is true from the click, through the game\'s start, until the review ends', async () => {
    const t = await start(async () => ({ ok: true, touched: false, dropped: new Set() }));
    expect(t.mode.isReviewing()).toBe(true);
    await vi.waitFor(() => expect(t.isSent()).toBe(true));
    expect(t.mode.isReviewing()).toBe(true);
    t.sent();
    await t.done;
    expect(t.mode.isReviewing()).toBe(true);
    t.onEvent({ payload: { kind: 'ended', reason: 'stopped' } });
    expect(t.mode.isReviewing()).toBe(false);
  });

  it('isReviewOf names the demos of a review once its list stands, until it ends (#1993)', async () => {
    let settle;
    const settled = new Promise((resolve) => { settle = resolve; });
    const t = await start(() => settled);
    // Still being asked about: its rows may move.
    expect(t.mode.isReviewOf('a.dem')).toBe(false);
    settle({ ok: true, touched: false, dropped: new Set() });
    await vi.waitFor(() => expect(t.isSent()).toBe(true));
    expect(t.mode.isReviewOf('a.dem')).toBe(true);
    t.sent();
    await t.done;
    expect(t.mode.isReviewOf('a.dem')).toBe(true);
    expect(t.mode.isReviewOf('b.dem')).toBe(false);
    t.onEvent({ payload: { kind: 'ended', reason: 'stopped' } });
    expect(t.mode.isReviewOf('a.dem')).toBe(false);
  });

  it('refuses Launch Preview with a Stop once the game has the review, until it ends', async () => {
    const t = await start(async () => ({ ok: true, touched: false, dropped: new Set() }));
    await vi.waitFor(() => expect(t.isSent()).toBe(true));
    // The game has no review yet to refuse it with.
    expect(t.mode.refusePreview()).toBe(false);
    t.sent();
    await t.done;
    showToast.mockClear();
    expect(t.mode.refusePreview()).toBe(true);
    expect(showToast).toHaveBeenCalledTimes(1);
    const [message, , , { action }] = showToast.mock.calls[0];
    expect(message).toBe(STRINGS.REVIEW.refusedToast('viewdemo'));
    expect(action.label).toBe(STRINGS.REVIEW.STOP);
    t.onEvent({ payload: { kind: 'ended', reason: 'stopped' } });
    expect(t.mode.refusePreview()).toBe(false);
  });

  it('sends a demo pointed at another file during the first checks under its new path', async () => {
    const { checkRunningGame, startHighlightReview } = await import('./ipc_bridge.js');
    let answer;
    checkRunningGame.mockImplementationOnce(() => new Promise((resolve) => { answer = () => resolve({ state: 'none' }); }));
    const asked = [];
    const t = await start(async (demos) => {
      asked.push(...demos.map((d) => d.path));
      return { ok: true, touched: false, dropped: new Set() };
    });
    t.list[0].path = 'moved/a.dem';
    answer();
    await vi.waitFor(() => expect(t.isSent()).toBe(true));
    expect(asked).toEqual(['moved/a.dem']);
    const [highlights] = startHighlightReview.mock.calls[0];
    expect(highlights.map((h) => h.demo)).toEqual(['moved/a.dem']);
    expect(t.mode.isReviewOf('moved/a.dem')).toBe(true);
    t.sent();
    await t.done;
  });

  it('asks about and sends nothing when its only demo leaves the queue during the first checks', async () => {
    const { checkRunningGame } = await import('./ipc_bridge.js');
    let answer;
    checkRunningGame.mockImplementationOnce(() => new Promise((resolve) => { answer = () => resolve({ state: 'none' }); }));
    const settle = vi.fn(async () => ({ ok: true, touched: false, dropped: new Set() }));
    const t = await start(settle);
    t.list.splice(0, 1);
    answer();
    expect(await t.done).toBe(STRINGS.REVIEW.NOTHING_LEFT_IN_QUEUE);
    expect(settle.mock.calls[0][0]).toEqual([]);
    expect(t.isSent()).toBe(false);
  });

  it('isReviewOf names the demos of a review the game asked for from its start (#1993)', async () => {
    const t = await start(() => new Promise(() => {}), { fromGame: true });
    expect(t.mode.isReviewOf('a.dem')).toBe(true);
  });

  it('a review the game ended on a slow load says which demo and what helps (#1994)', async () => {
    const t = await start(async () => ({ ok: true, touched: false, dropped: new Set() }));
    await vi.waitFor(() => expect(t.isSent()).toBe(true));
    t.sent();
    await t.done;
    showToast.mockClear();
    t.onEvent({ payload: { kind: 'ended', reason: 'load_timeout', demo: 'G:/My Drive/demos/carp.dem' } });
    expect(showToast).toHaveBeenCalledTimes(1);
    const [message, type] = showToast.mock.calls[0];
    expect(message).toBe(STRINGS.REVIEW.loadTimeoutToast('carp.dem', 0));
    expect(message).toContain('carp.dem did not load in three minutes');
    expect(message).toContain('copy it to a local disk');
    expect(type).toBe('warning');
    expect(t.mode.isReviewing()).toBe(false);
  });

  it('is false again when the review was never sent', async () => {
    const t = await start(async () => ({ ok: false, touched: false, dropped: new Set() }));
    await t.done;
    expect(t.mode.isReviewing()).toBe(false);
  });
});
