import { describe, it, expect, vi } from 'vitest';

vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve()) }));
vi.mock('./ipc_bridge.js', () => ({ queueRenderBatch: vi.fn(), startQueuedRender: vi.fn() }));
vi.mock('./finish_clips.js', () => ({ renderPayloadFor: vi.fn() }));
vi.mock('./capture_pane.js', () => ({ markClipCaptured: vi.fn(), showCaptureRoomLine: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));

const {
  settingHint, createClipRenderQueue, roomStatusLine, roomLineView, holdsForRoom, driveGoneToast,
  initRenderWhileCapturing,
  rendersAtOnceFrom, cpuSharePercent, rendersAtOnceLabel, showClipRenderFailure,
} = await import('./render_while_capturing.js');
const { listen } = await import('@tauri-apps/api/event');
const { showToast } = await import('./toast.js');
const { STRINGS } = await import('./strings.js');

describe('settingHint', () => {
  it('says clips render after the batch while off', () => {
    expect(settingHint(false, 'delete')).toBe(STRINGS.RENDER_WHILE_CAPTURING.HINT_OFF);
  });
  it('says the batch waits for room only when takes are deleted', () => {
    expect(settingHint(true, 'delete')).toBe(STRINGS.RENDER_WHILE_CAPTURING.HINT_ON_DELETE);
    expect(settingHint(true, 'keep')).toBe(STRINGS.RENDER_WHILE_CAPTURING.HINT_ON_KEEP);
    expect(settingHint(true, 'recycle')).toBe(STRINGS.RENDER_WHILE_CAPTURING.HINT_ON_KEEP);
  });
});

describe('rendersAtOnceFrom', () => {
  it('keeps 1 to 4, from the select\'s text too', () => {
    expect(rendersAtOnceFrom(1)).toBe(1);
    expect(rendersAtOnceFrom('3')).toBe(3);
    expect(rendersAtOnceFrom(4)).toBe(4);
  });
  it('reads 1 for settings saved before it existed, or anything out of range', () => {
    expect(rendersAtOnceFrom(undefined)).toBe(1);
    expect(rendersAtOnceFrom(0)).toBe(1);
    expect(rendersAtOnceFrom(5)).toBe(1);
    expect(rendersAtOnceFrom(2.5)).toBe(1);
    expect(rendersAtOnceFrom('x')).toBe(1);
  });
});

describe('the CPU share each choice takes', () => {
  it('is renders over the Render tab\'s number', () => {
    expect([1, 2, 3, 4].map((n) => cpuSharePercent(n, 4))).toEqual([25, 50, 75, 100]);
    expect(cpuSharePercent(1, 8)).toBe(13);
    expect(cpuSharePercent(1, 3)).toBe(33);
  });
  it('never passes all of it: the Render tab\'s number caps how many run', () => {
    expect(cpuSharePercent(4, 2)).toBe(100);
  });
  it('reads the Render tab as 2 when its box is empty, as the render payload does', () => {
    expect(cpuSharePercent(1, NaN)).toBe(50);
  });
  it('labels each option with it', () => {
    expect(rendersAtOnceLabel(2, 4)).toBe('2 (about 50% of the CPU)');
  });
});

function setup(overrides = {}) {
  const calls = [];
  const deps = {
    queue: vi.fn(async (payload) => { calls.push(['queue', payload.render_directories[0]]); }),
    start: vi.fn(async () => { calls.push(['start']); }),
    payloadFor: (clip) => ({ payload: { render_directories: [clip.take_folder] } }),
    wait: vi.fn(async () => {}),
    onSkip: vi.fn(),
    onError: vi.fn(),
    ...overrides,
  };
  return { calls, deps, q: createClipRenderQueue(deps) };
}

describe('createClipRenderQueue', () => {
  it('queues each take then starts the Render tab, one take at a time in order', async () => {
    const { calls, q } = setup();
    q.clipReady({ take_folder: 'a' });
    await q.clipReady({ take_folder: 'b' });
    expect(calls).toEqual([['queue', 'a'], ['start'], ['queue', 'b'], ['start']]);
  });

  it("hands the queue's summary to the Start, so it can tell a Clear Queue since (#2011)", async () => {
    const summary = { added: 1, clears: 4 };
    const { deps, q } = setup({ queue: vi.fn(async () => summary) });
    await q.clipReady({ take_folder: 'a' });
    expect(deps.start).toHaveBeenCalledWith(summary);
  });

  const CLEARING = 'Clear Queue is stopping the render batch, so nothing new joins the list until it has stopped.';

  it('a Start that Clear Queue refuses is reported, since the take is not rendered (#1881)', async () => {
    const { deps, q } = setup({ start: vi.fn(async () => { throw CLEARING; }) });
    await q.clipReady({ take_folder: 'a' });
    expect(deps.onError).toHaveBeenCalledWith(CLEARING);
  });

  it('a queue that Clear Queue refuses is reported, not tried again, and starts nothing (#1881)', async () => {
    const queue = vi.fn(async () => { throw CLEARING; });
    const { deps, q } = setup({ queue });
    await q.clipReady({ take_folder: 'a' });
    expect(queue).toHaveBeenCalledTimes(1);
    expect(deps.onError).toHaveBeenCalledWith(CLEARING);
    expect(deps.start).not.toHaveBeenCalled();
  });

  it('any refused Start is reported and the next take still goes', async () => {
    let first = true;
    const start = vi.fn(async () => {
      if (first) { first = false; throw 'Render batch already in progress'; }
    });
    const { deps, q } = setup({ start });
    q.clipReady({ take_folder: 'a' });
    await q.clipReady({ take_folder: 'b' });
    expect(deps.onError).toHaveBeenCalledTimes(1);
    expect(start).toHaveBeenCalledTimes(2);
  });

  it('tries again while a scan the user started holds the queue', async () => {
    let busy = 2;
    const queue = vi.fn(async () => {
      if (busy-- > 0) throw 'A scan for takes is already running — wait for it to finish.';
    });
    const { deps, q } = setup({ queue });
    await q.clipReady({ take_folder: 'a' });
    expect(queue).toHaveBeenCalledTimes(3);
    expect(deps.wait).toHaveBeenCalledTimes(2);
    expect(deps.start).toHaveBeenCalledTimes(1);
    expect(deps.onError).not.toHaveBeenCalled();
  });

  it('reports any other failure and goes on with the next take', async () => {
    let first = true;
    const queue = vi.fn(async () => {
      if (first) { first = false; throw 'no FFmpeg'; }
    });
    const { deps, q } = setup({ queue });
    q.clipReady({ take_folder: 'a' });
    await q.clipReady({ take_folder: 'b' });
    expect(deps.onError).toHaveBeenCalledWith('no FFmpeg');
    expect(deps.start).toHaveBeenCalledTimes(1);
  });

  it('a take that cannot be rendered is skipped with the reason', async () => {
    const { deps, q } = setup({ payloadFor: () => ({ skip: 'no_export_dir' }) });
    await q.clipReady({ take_folder: 'a' });
    expect(deps.onSkip).toHaveBeenCalledWith('no_export_dir');
    expect(deps.queue).not.toHaveBeenCalled();
  });
});

describe('roomStatusLine', () => {
  const size = (b) => `${b / 1e9} GB`;
  it('says nothing when the batch is not holding', () => {
    expect(roomStatusLine(null, size)).toBeNull();
    expect(roomStatusLine({}, size)).toBeNull();
  });
  it('says the batch will wait, then that it waits, with the time left when known', () => {
    expect(roomStatusLine({ state: 'holding', short_bytes: 4e9 }, size))
      .toBe(STRINGS.RENDER_WHILE_CAPTURING.holdingLine('4 GB'));
    expect(roomStatusLine({ state: 'held', short_bytes: 4e9, eta_seconds: 150 }, size))
      .toBe(STRINGS.RENDER_WHILE_CAPTURING.heldLine('4 GB', 3));
    expect(roomStatusLine({ state: 'held', short_bytes: 4e9, eta_seconds: null }, size))
      .toBe(STRINGS.RENDER_WHILE_CAPTURING.heldLine('4 GB', null));
  });
  it('says a hold for an unplugged drive names the drive, not room (#2014)', () => {
    const waiting = roomStatusLine({ state: 'drive_gone', held: false, clip: 3, drive: 'H:', stops_in_seconds: null }, size);
    expect(waiting).toBe(STRINGS.RENDER_WHILE_CAPTURING.driveGoneHoldingLine(3, 'H:'));
    expect(waiting).toContain('H:');
    expect(waiting).not.toContain('room');
    expect(roomStatusLine({ state: 'drive_gone', held: true, clip: 3, drive: 'H:', stops_in_seconds: 42 }, size))
      .toBe(STRINGS.RENDER_WHILE_CAPTURING.driveGoneHeldLine('H:', 42));
    expect(STRINGS.RENDER_WHILE_CAPTURING.driveGoneHeldLine('H:', 42)).toContain('42 s');
    expect(STRINGS.RENDER_WHILE_CAPTURING.driveGoneHeldLine('H:', 0)).toContain('0 s');
    expect(roomStatusLine({ state: 'drive_gone', held: true, clip: 3, drive: 'H:', stops_in_seconds: null }, size))
      .toBe(STRINGS.RENDER_WHILE_CAPTURING.driveGoneHeldLine('H:', null));
  });
});

describe('roomLineView', () => {
  const size = (b) => `${b / 1e9} GB`;
  const gone = { state: 'drive_gone', clip: 3, drive: 'H:', stops_in_seconds: null };
  it('replaces "Capturing clip N" only once the game holds (#2014)', () => {
    expect(roomLineView({ ...gone, held: false }, size).replaces).toBe(false);
    expect(roomLineView({ ...gone, held: true }, size).replaces).toBe(true);
    expect(roomLineView({ state: 'held', short_bytes: 4e9 }, size).replaces).toBe(true);
    expect(roomLineView({ state: 'holding', short_bytes: 4e9 }, size).replaces).toBe(false);
  });
  it('carries the status line, and clears it for no status', () => {
    expect(roomLineView({ ...gone, held: false }, size).text)
      .toBe(STRINGS.RENDER_WHILE_CAPTURING.driveGoneHoldingLine(3, 'H:'));
    expect(roomLineView(null, size)).toBeNull();
  });
});

describe('the capture_room_status listener', () => {
  it('warns once per hold for a gone drive, for 10 s, and again for a later hold (#2014)', async () => {
    const { listen } = await import('@tauri-apps/api/event');
    const { showToast } = await import('./toast.js');
    const { showCaptureRoomLine } = await import('./capture_pane.js');
    listen.mockClear();
    showToast.mockClear();
    showCaptureRoomLine.mockClear();
    // No page: the settings controls it wires are absent.
    vi.stubGlobal('document', { querySelector: () => null });
    try {
      initRenderWhileCapturing();
    } finally {
      vi.unstubAllGlobals();
    }
    const handler = listen.mock.calls.find(([name]) => name === 'capture_room_status')[1];
    const gone = { state: 'drive_gone', held: false, clip: 2, drive: 'X:', stops_in_seconds: null };
    handler({ payload: gone });
    handler({ payload: { ...gone, held: true, stops_in_seconds: 59 } });
    handler({ payload: null });
    handler({ payload: gone });
    const warned = STRINGS.RENDER_WHILE_CAPTURING.driveGoneToast(2, 'X:');
    expect(showToast.mock.calls).toEqual([[warned, 'warning', 10000], [warned, 'warning', 10000]]);
    expect(showCaptureRoomLine.mock.calls.map(([v]) => v && v.replaces)).toEqual([false, true, null, false]);
  });
});

describe('driveGoneToast', () => {
  const gone = { state: 'drive_gone', held: false, clip: 3, drive: 'H:' };
  it('warns once, as a hold for an unplugged drive begins', () => {
    expect(driveGoneToast(null, gone)).toBe(STRINGS.RENDER_WHILE_CAPTURING.driveGoneToast(3, 'H:'));
    expect(driveGoneToast({ state: 'holding' }, gone)).not.toBeNull();
    expect(driveGoneToast(gone, { ...gone, held: true })).toBeNull();
  });
  it('says nothing for a room hold or a cleared line', () => {
    expect(driveGoneToast(null, { state: 'held', short_bytes: 1 })).toBeNull();
    expect(driveGoneToast(gone, null)).toBeNull();
  });
});

describe('holdsForRoom', () => {
  const on = { enabled: true, captureMode: 'direct_to_video', hookRunsBatch: true, takeChoice: 'delete' };

  it('lets a batch short of room start when it can hold for deleted takes', () => {
    expect(holdsForRoom(on)).toBe(true);
    expect(holdsForRoom({ ...on, captureMode: 'frames' })).toBe(true);
  });

  it('needs the setting, the hook running the batch and permanent deletion, and not AGR', () => {
    expect(holdsForRoom({ ...on, enabled: false })).toBe(false);
    expect(holdsForRoom({ ...on, hookRunsBatch: false })).toBe(false);
    expect(holdsForRoom({ ...on, takeChoice: 'recycle' })).toBe(false);
    expect(holdsForRoom({ ...on, takeChoice: 'keep' })).toBe(false);
    expect(holdsForRoom({ ...on, captureMode: 'agr' })).toBe(false);
  });
});

describe('showClipRenderFailure', () => {
  const clearing = 'Clear Queue is stopping the render batch, so nothing new joins the list until it has stopped.';
  const emptied = 'Clear Queue emptied the list before the batch started. Scan for Takes to queue the takes again.';

  it('Clear Queue taking the clip is one warning whichever side of Start it landed on (#1881, #2011)', () => {
    const show = vi.fn();
    showClipRenderFailure(clearing, show);
    showClipRenderFailure(new Error(emptied), show);
    const notice = STRINGS.RENDER_WHILE_CAPTURING.CLIP_RENDER_CLEARED;
    expect(show.mock.calls).toEqual([[notice, 'warning', 8000], [notice, 'warning', 8000]]);
    expect(notice).toMatch(/take is kept/i);
    expect(notice).not.toMatch(/scan for takes first/i);
  });

  it('any other error is an error saying the render did not start', () => {
    const show = vi.fn();
    showClipRenderFailure('disk gone', show);
    expect(show.mock.calls).toEqual([["A recorded clip's render didn't start: disk gone", 'error', 8000]]);
  });
});

describe('a clip whose take never settled', () => {
  const warningFor = (payload) => {
    listen.mockClear();
    showToast.mockClear();
    vi.stubGlobal('document', { querySelector: () => null });
    initRenderWhileCapturing();
    vi.unstubAllGlobals();
    const unsettled = listen.mock.calls.find(([name]) => name === 'capture_clip_unsettled')?.[1];
    unsettled?.({ payload });
    expect(showToast).toHaveBeenCalledExactlyOnceWith(expect.any(String), 'warning', 12000);
    return showToast.mock.calls[0][0];
  };

  it('is named in a warning, since nothing after the batch renders it', () => {
    expect(warningFor({ clip: 6, batch_ended: false })).toMatch(/^Clip 6 wasn't rendered/);
  });

  it('is told from the next batch\'s clip of that number once its own batch ended', () => {
    expect(warningFor({ clip: 6, batch_ended: true })).toMatch(/^Clip 6 of the batch that just ended wasn't rendered/);
  });
});
