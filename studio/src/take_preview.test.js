import { describe, it, expect, vi } from 'vitest';
import { previewKey, frameLabel, passProgress, createTakePreview, openOnKey, sheetFailedText, PREVIEW_STATE, RECHECK_MS, RETRY_MS } from './take_preview.js';

const job = (over = {}) => ({ id: '0', take_folder: 'D:/caps/s/chain_01_b0/take0000', stream_folder: 'all', ...over });

/** Resolves once every queued promise callback has run. */
const settle = () => new Promise((r) => setTimeout(r, 0));

describe('take pictures (#1069)', () => {
  it('keys one picture per take stream, and none without a stream', () => {
    expect(previewKey(job())).toBe('D:/caps/s/chain_01_b0/take0000|all');
    expect(previewKey(job({ stream_folder: '' }))).toBe('');
    expect(previewKey(job({ take_folder: '' }))).toBe('');
  });

  it('a contact sheet stopped by its take being deleted says so, not "cancelled" (#2013)', () => {
    expect(sheetFailedText('cancelled')).toBe('The pictures stopped because this take is being deleted.');
    expect(sheetFailedText('disk gone')).toBe("Couldn't show the pictures: disk gone");
  });

  it('captions a frame with what is known of it', () => {
    expect(frameLabel({ secs: 4.5, frame: 1350 })).toBe('4.5 s · frame 1350');
    expect(frameLabel({ secs: null, frame: 12 })).toBe('frame 12');
    expect(frameLabel({})).toBe('');
  });

  it('counts the take being made by its frames, and hides once nothing is left', () => {
    const states = new Map([
      ['a', { status: PREVIEW_STATE.DONE }],
      ['b', { status: PREVIEW_STATE.MAKING }],
      ['c', { status: PREVIEW_STATE.WAITING }],
      ['d', { status: PREVIEW_STATE.FAILED }],
    ]);
    expect(passProgress(states, { done: 3, total: 6 })).toEqual({ done: 2, total: 4, pct: 63 });
    states.get('b').status = PREVIEW_STATE.DONE;
    states.get('c').status = PREVIEW_STATE.DONE;
    expect(passProgress(states)).toBeNull();
  });

  it('makes each take once, one at a time, a HUD pair of rows once per stream', async () => {
    const calls = [];
    const thumb = vi.fn(async (take, stream) => {
      calls.push(`${take}|${stream}`);
      return { uri: `data:${stream}` };
    });
    const preview = createTakePreview({ thumb, sheet: vi.fn(), cancel: vi.fn(async () => {}), getFps: () => 300, onChange: () => {} });
    preview.sync([job(), job({ id: '1' }), job({ id: '2', stream_folder: 'hudColor' })]);
    preview.sync([job(), job({ id: '1' }), job({ id: '2', stream_folder: 'hudColor' })]);
    await settle();
    expect(calls).toEqual(['D:/caps/s/chain_01_b0/take0000|all', 'D:/caps/s/chain_01_b0/take0000|hudColor']);
    expect(thumb).toHaveBeenCalledWith('D:/caps/s/chain_01_b0/take0000', 'all', 300);
    expect(preview.thumbFor(previewKey(job()))).toBe('data:all');
    expect(preview.progress()).toBeNull();
  });

  it('a pause cancels the take being made and makes it again on resume', async () => {
    let fail = true;
    const cancel = vi.fn(async () => {});
    const thumb = vi.fn(async () => {
      if (fail) {
        fail = false;
        throw 'cancelled';
      }
      return { uri: 'data:x' };
    });
    const preview = createTakePreview({ thumb, sheet: vi.fn(), cancel, getFps: () => null, onChange: () => {} });
    preview.sync([job()]);
    preview.pause();
    expect(cancel).toHaveBeenCalledTimes(1);
    await settle();
    expect(preview.thumbFor(previewKey(job()))).toBe('');
    preview.resume();
    await settle();
    expect(thumb).toHaveBeenCalledTimes(2);
    expect(preview.thumbFor(previewKey(job()))).toBe('data:x');
  });

  it('a take FFmpeg fails on says why, and the pass goes on', async () => {
    const thumb = vi.fn(async (take) => {
      if (take === 'bad') throw 'FFmpeg made no picture';
      return { uri: 'data:ok' };
    });
    const preview = createTakePreview({ thumb, sheet: vi.fn(), cancel: vi.fn(async () => {}), getFps: () => null, onChange: () => {} });
    preview.sync([job({ take_folder: 'bad' }), job({ id: '1', take_folder: 'good' })]);
    await settle();
    await settle();
    expect(preview.stateFor(previewKey(job({ take_folder: 'bad' })))).toMatchObject({
      status: PREVIEW_STATE.FAILED,
      error: 'FFmpeg made no picture',
    });
    expect(preview.thumbFor(previewKey(job({ take_folder: 'good' })))).toBe('data:ok');
  });

  it('a take re-captured into the same row gets its new picture, the old one staying up meanwhile', async () => {
    let clock = 1000;
    let uri = 'data:old';
    const thumb = vi.fn(async () => ({ uri }));
    const cells = [];
    const preview = createTakePreview({
      thumb, sheet: vi.fn(), cancel: vi.fn(async () => {}), getFps: () => null, now: () => clock,
      onChange: () => cells.push(preview.stateFor(previewKey(job()))?.status),
    });
    preview.sync([job()]);
    await settle();
    expect(preview.thumbFor(previewKey(job()))).toBe('data:old');
    // Soon after: still trusted, nothing is asked again.
    clock += RECHECK_MS - 1;
    preview.sync([job()]);
    await settle();
    expect(thumb).toHaveBeenCalledTimes(1);
    // The take is re-captured; the next refresh after the wait asks again.
    uri = 'data:new';
    clock += 1;
    cells.length = 0;
    preview.sync([job()]);
    expect(preview.stateFor(previewKey(job())).status).toBe(PREVIEW_STATE.DONE);
    await settle();
    expect(thumb).toHaveBeenCalledTimes(2);
    expect(preview.thumbFor(previewKey(job()))).toBe('data:new');
    expect(cells.every((s) => s === PREVIEW_STATE.DONE)).toBe(true);
    // A take being rendered is left alone.
    clock += RECHECK_MS;
    preview.sync([job({ status: 'Rendering' })]);
    await settle();
    expect(thumb).toHaveBeenCalledTimes(2);
  });

  it('a failed picture is tried again after a wait that grows, never in a storm', async () => {
    let clock = 0;
    let works = false;
    const thumb = vi.fn(async () => {
      if (!works) throw 'FFmpeg made no picture';
      return { uri: 'data:ok' };
    });
    const preview = createTakePreview({ thumb, sheet: vi.fn(), cancel: vi.fn(async () => {}), getFps: () => null, now: () => clock, onChange: () => {} });
    const key = previewKey(job());
    preview.sync([job()]);
    await settle();
    for (let i = 0; i < 20; i++) preview.sync([job()]);
    await settle();
    expect(thumb).toHaveBeenCalledTimes(1);
    clock += RETRY_MS;
    preview.sync([job()]);
    await settle();
    expect(thumb).toHaveBeenCalledTimes(2);
    // The second failure waits twice as long.
    clock += RETRY_MS;
    preview.sync([job()]);
    await settle();
    expect(thumb).toHaveBeenCalledTimes(2);
    works = true;
    clock += RETRY_MS;
    preview.sync([job()]);
    await settle();
    expect(thumb).toHaveBeenCalledTimes(3);
    expect(preview.stateFor(key)).toMatchObject({ status: PREVIEW_STATE.DONE, uri: 'data:ok', failures: 0 });
  });
});

describe('a take\'s picture from the keyboard (part of #2273)', () => {
  it('is reached with Tab and named after its take', async () => {
    const attributes = {};
    const picture = { dataset: {}, setAttribute: (name, value) => { attributes[name] = value; } };
    vi.stubGlobal('document', { createElement: () => picture });
    const preview = createTakePreview({ thumb: async () => ({ uri: 'data:x' }), sheet: vi.fn(), cancel: vi.fn(), getFps: () => 300, onChange: () => {} });
    preview.sync([job()]);
    await settle();
    preview.fillCell({ dataset: {}, replaceChildren: () => {}, appendChild: () => {} }, job({ name: 'anzio triple' }));
    expect(picture.tabIndex).toBe(0);
    expect(attributes).toEqual({ role: 'button', 'aria-label': 'Take pictures: anzio triple' });
    vi.unstubAllGlobals();
  });

  it('opens on Enter and Space, once for a held key, and on no other key or place', () => {
    const img = { click: vi.fn() };
    const press = (key, extra = {}) => {
      const e = { key, repeat: false, target: { closest: () => img }, preventDefault: vi.fn(), ...extra };
      openOnKey(e);
      return e.preventDefault.mock.calls.length > 0;
    };
    expect([press('Enter'), press(' '), press('Enter', { repeat: true })]).toEqual([true, true, true]);
    expect(img.click).toHaveBeenCalledTimes(2);
    expect([press('Tab'), press('Enter', { target: { closest: () => null } })]).toEqual([false, false]);
    expect(img.click).toHaveBeenCalledTimes(2);
  });
});
