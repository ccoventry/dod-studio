import { beforeEach, describe, it, expect, vi } from 'vitest';

const heard = new Map();
let last = null;
let lastChanged = () => {};
let ended = null;
let stop = async () => {};
vi.mock('@tauri-apps/api/event', () => ({ listen: async (event, take) => { heard.set(event, take); } }));
vi.mock('./batch_results.js', () => ({ lastBatch: () => last, onLastBatch: (watcher) => { lastChanged = watcher; } }));
let waiting = false;
let waitChanged = () => {};
vi.mock('./batch_catch_up.js', () => ({ isBatchStillRunningInGame: () => waiting, onGameWait: (watcher) => { waitChanged = watcher; } }));
vi.mock('./render_pane.js', () => ({ renderBatchNow: () => ({ rows: [], left: null, ended }) }));
vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: () => {}, stopBatchAfterClip: () => stop() }));
vi.mock('./toast.js', () => ({ showToast: () => {} }));

const { createClipsBatch } = await import('./clips_batch.js');

const emit = (event, payload) => heard.get(event)({ payload });
const running = (more) => emit('capture_status', { running: true, stage: 'capturing', index: 0, total: 2, ...more });
const row = (uid, more = {}) => ({ uids: [uid], status: 'ok', captured: true, endedBy: 'cancel', text: 'Captured', folder: 'D:/take', obs: null, ...more });

/** Last Batch has news. */
function say(batch) {
  last = batch;
  lastChanged();
}

async function rendersEnd(finished, failed) {
  ended = { finished, failed, cancelled: 0, ms: 1000, rows: [{ id: `${finished}-${failed}` }] };
  emit('render_batch_finished', null);
  await vi.advanceTimersByTimeAsync(1);
}

let news;
let clips;
beforeEach(() => {
  vi.useFakeTimers();
  heard.clear();
  [last, ended, stop] = [null, null, async () => {}];
  news = vi.fn();
  clips = createClipsBatch({ onNews: news });
});

describe('the last batch', () => {
  it('is there once the batch ended, with how long it took, and goes at the next one', () => {
    running();
    vi.advanceTimersByTime(4000);
    say({ ended: 1, rows: null });
    expect(clips.result()).toBe(null);
    emit('capture_status', { running: false });
    expect(clips.result()).toMatchObject({ ended: 1, ms: 4000 });
    say({ ended: 1, rows: [row('a')] });
    expect(clips.result().ms).toBe(4000);
    say(null);
    running();
    expect(clips.result()).toBe(null);
  });

  it('knows whose it was, also with no take to show for it', () => {
    running();
    emit('capture_batch_planned', { can_stop_after_clip: true, clips: [{ demo: 1, uids: ['a', 'b'] }] });
    emit('capture_status', { running: false });
    say({ ended: 1, noTakeCheck: true, rows: null });
    expect(clips.result().uids).toEqual(['a', 'b']);
    say({ ended: 1, rows: [row('c')] });
    expect(clips.result().uids).toEqual(['c']);
  });

  it('stays closed whatever is heard of it later, and the next one shows', () => {
    say({ ended: 1, rows: [row('a', { captured: false, status: 'failed', text: 'Failed' })] });
    expect(clips.troubleOf('a').text).toBe('Failed');
    clips.close();
    say({ ended: 1, rows: [row('a', { captured: false, status: 'failed', text: 'Failed; take deleted since' })] });
    expect(clips.result()).toBe(null);
    expect(clips.troubleOf('a')).toBe(null);
    say({ ended: 2, rows: [row('a')] });
    expect(clips.result().ended).toBe(2);
  });

  it('says what went wrong with a clip, quietly for one the user left out', () => {
    say({ ended: 1, rows: [
      row('fine'),
      row('left', { captured: false, status: 'not_reached', endedBy: 'after_clip', text: 'Not reached', folder: '' }),
      row('closed', { captured: false, status: 'not_reached', endedBy: 'game_closed', text: 'Not reached', folder: '' }),
      row('cut', { captured: false, status: 'cut_short', text: 'Cut short', folder: 'D:/partial' }),
      row('lagged', { obs: { text: '9% lost', title: 'of 900' } }),
    ] });
    expect(clips.troubleOf('fine')).toBe(null);
    expect(clips.troubleOf('not in it')).toBe(null);
    expect(clips.troubleOf('left').muted).toBe(true);
    expect(clips.troubleOf('closed').muted).toBe(false);
    expect(clips.troubleOf('cut').folder).toBe('D:/partial');
    expect(clips.troubleOf('lagged')).toMatchObject({ text: '9% lost', folder: '' });
  });
});

describe('the renders', () => {
  it('add up over a batch, and count alone without one', async () => {
    await rendersEnd(1, 0);
    await rendersEnd(2, 1);
    expect(clips.renders()).toMatchObject({ finished: 2, failed: 1 });
    running();
    expect(clips.renders()).toBe(null);
    // Render While Capturing has a render batch per take.
    await rendersEnd(1, 0);
    await rendersEnd(3, 1);
    expect(clips.renders()).toMatchObject({ finished: 4, failed: 1 });
    expect(clips.renders().rows).toHaveLength(2);
    clips.close();
    expect(clips.renders()).toBe(null);
  });
});

describe('Stop after this clip', () => {
  it('is taken back when it could not be asked', async () => {
    running();
    emit('capture_batch_planned', { can_stop_after_clip: true, clips: [{ demo: 1, uids: ['a'] }, { demo: 1, uids: ['b'] }] });
    expect(clips.canStopAfter()).toBe(true);
    await clips.stopAfterClip();
    expect(clips.run()).toMatchObject({ stopping: true, stopsHere: false });
    emit('capture_status', { running: false });
    running();
    stop = async () => { throw new Error('no'); };
    await clips.stopAfterClip();
    expect(clips.run().stopping).toBe(false);
  });

  it('leaves out the next clip when the batch held as it was asked, but not in the batch after', async () => {
    running();
    stop = async () => true;
    await clips.stopAfterClip();
    expect(clips.run()).toMatchObject({ stopping: true, stopsHere: true });
    // Asked again and refused, it is still to stop.
    stop = async () => { throw new Error('no'); };
    await clips.stopAfterClip();
    expect(clips.run().stopping).toBe(true);
    let answer;
    stop = () => new Promise((done) => { answer = done; });
    const asked = clips.stopAfterClip();
    emit('capture_status', { running: false });
    vi.advanceTimersByTime(10);
    running();
    answer(true);
    await asked;
    expect(clips.run()).toMatchObject({ stopping: false, stopsHere: false });
  });
});

it('says when a batch from before Studio closed is waited for, and when no longer', () => {
  waiting = true;
  waitChanged();
  expect(news).toHaveBeenLastCalledWith({ rows: false });
  expect(clips.isUnwatched()).toBe(true);
  waiting = false;
  expect(clips.isUnwatched()).toBe(false);
});
