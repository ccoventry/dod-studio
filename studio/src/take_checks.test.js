import { readFileSync } from 'node:fs';
import { describe, it, expect, vi } from 'vitest';
import {
  findingLine,
  findingLines,
  checkChip,
  checksProgress,
  createTakeChecks,
  CHECK_STATE,
  FREEZE_LONGEST,
  FREEZE_SLACK_SECS,
} from './take_checks.js';
import { RECHECK_MS, RETRY_MS } from './take_preview.js';
import { STRINGS } from './strings.js';

const job = (over = {}) => ({ id: '0', take_folder: 'D:/caps/s/chain_01_b0/take0000', stream_folder: 'all', ...over });

/** Resolves once every queued promise callback has run. */
const settle = () => new Promise((r) => setTimeout(r, 0));

const HOLDS = { check: 'holds', cause: 'demo', warn: false, at_secs: 7.43, secs: 0.34, count: 9 };
const BLACK = { check: 'black', cause: 'capture', warn: true, at_secs: 2, secs: 3.5 };

describe('take checks (#1084)', () => {
  it('says what each finding is, when, and whether capturing again helps', () => {
    expect(findingLine(BLACK)).toEqual({
      text: 'Black picture for 3.5 s from 2.0 s.',
      cause: 'Capturing again helps',
      warn: true,
    });
    const holds = findingLine(HOLDS);
    expect(holds.text).toContain('9 times (longest 0.3 s at 7.4 s)');
    expect(holds.cause).toContain('The demo itself');
    expect(holds.warn).toBe(false);
    expect(findingLine({ check: 'clipping', cause: 'capture', warn: true, share: 0.29 }).text).toContain('29.0%');
    expect(findingLine({ check: 'something_new' })).toBeNull();
  });

  it('says whether the demo or a game freeze held the picture still', () => {
    const still = { check: 'frozen', warn: true, at_secs: 4, secs: 21 };
    const demo = findingLine({ ...still, cause: 'demo' });
    expect(demo.text).toContain('no camera data');
    expect(demo.cause).toContain('The demo itself');
    const game = findingLine({ ...still, cause: 'capture' });
    expect(game.text).toBe("The picture doesn't move for 21.0 s from 4.0 s: the game froze while it was being captured.");
    expect(game.cause).toBe('Capturing again helps');
  });

  it('says a take far off its planned length is a capture problem, with both frame counts', () => {
    const line = findingLine({ check: 'length', cause: 'capture', warn: true, frames: 1500, planned_frames: 5700, secs: 5 });
    expect(line.text).toContain('1500 frames (5.0 s) but 5700 were planned');
    expect(line.cause).toBe('Capturing again helps');
    expect(line.warn).toBe(true);
  });

  // A clip of 10 s at 60 fps that OBS recorded across a 25 s freeze.
  const acrossAFreeze = { check: 'length', cause: 'capture', warn: true, frames: 2100, planned_frames: 600, secs: 35 };
  const lengthLine = (finding, frozenMs) => findingLines({ stream: '', findings: [finding], frozen_ms: frozenMs })[0].text;

  it('puts a take that is longer by a game freeze down to the freeze', () => {
    expect(lengthLine(acrossAFreeze, 25_400))
      .toBe('The take has 2100 frames (35.0 s) but 600 were planned: it is longer because the game froze for 25.4 s while it was being captured.');
  });

  it('blames no freeze for a take that is short, or longer by less or by much more than the freeze', () => {
    const plain = 'part of the clip is missing or it ran on too long.';
    expect(lengthLine(acrossAFreeze, null)).toContain(plain);
    expect(lengthLine(acrossAFreeze, 60_000)).toContain(plain);
    expect(lengthLine({ ...acrossAFreeze, frames: 300, secs: 5 }, 25_400)).toContain(plain);
    expect(lengthLine({ ...acrossAFreeze, frames: 7200, secs: 120 }, 25_400)).toContain(plain);
  });

  it("goes by the freeze lengths the backend puts a still picture down to", () => {
    const rust = readFileSync(new URL('../../native/src/hlcr/take_checks.rs', import.meta.url), 'utf8');
    expect(rust).toContain(`const GAME_FREEZE_SLACK_SECS: f64 = ${FREEZE_SLACK_SECS}.0;`);
    expect(rust).toContain(`- GAME_FREEZE_SLACK_SECS..=freeze * ${FREEZE_LONGEST}.0`);
  });

  it('says how many kills are outside the clip and where the first falls', () => {
    const one = findingLine({ check: 'kill_outside', cause: 'capture', warn: true, count: 1, at_secs: 12, secs: 8 });
    expect(one.text).toBe('A kill is not in the clip (it falls at 12.0 s of a 8.0 s clip).');
    const two = findingLine({ check: 'kill_outside', cause: 'capture', warn: true, count: 2, at_secs: -2.5, secs: 8 });
    expect(two.text).toContain('2 kills are not in the clip (the first falls at -2.5 s');
  });

  it('shows a take with no plan as OK with a note that its length and kills are unknown', () => {
    const chip = checkChip({ status: CHECK_STATE.DONE, result: { findings: [{ check: 'no_plan', cause: 'unknown', warn: false }] } });
    expect(chip.label).toBe('OK');
    expect(chip.title).toBe("The clip's length and kills weren't checked: this take has no plan recorded (captured before Studio kept one, or from a demo scanned before then).");
    expect(findingLine({ check: 'no_plan', cause: 'unknown', warn: false }).cause).toBe('');
  });

  it("says nothing about the picture of a take's HUD stream, which is mostly black and still", () => {
    const FROZEN = { check: 'frozen', cause: 'capture', warn: true, at_secs: 0, secs: 6 };
    const NO_SOUND = { check: 'no_sound', cause: 'capture', warn: true };
    const chip = (stream, findings) => checkChip({ status: CHECK_STATE.DONE, result: { stream, findings } });
    for (const stream of ['hudcolor', 'hudColor']) {
      expect(findingLines({ stream, findings: [BLACK, FROZEN, HOLDS] })).toEqual([]);
      for (const findings of [[BLACK], []]) {
        expect(chip(stream, findings)).toMatchObject({ label: 'OK', title: STRINGS.RENDER.TAKE_CHECK_HUD_GOOD });
      }
      expect(findingLines({ stream, findings: [BLACK, NO_SOUND] })).toEqual([findingLine(NO_SOUND)]);
    }
    expect(chip('all', [BLACK, FROZEN]).label).toBe('⚠ 2');
    expect(chip('all', []).title).toBe(STRINGS.RENDER.TAKE_CHECK_ALL_GOOD);
  });

  it('lists warnings before notes', () => {
    const lines = findingLines({ findings: [HOLDS, BLACK] });
    expect(lines.map((l) => l.warn)).toEqual([true, false]);
  });

  it('shows OK for a take with only notes, and the warning count otherwise', () => {
    const ok = checkChip({ status: CHECK_STATE.DONE, result: { findings: [HOLDS] } });
    expect(ok.label).toBe('OK');
    expect(ok.title).toContain('holds still briefly');
    const clean = checkChip({ status: CHECK_STATE.DONE, result: { findings: [] } });
    expect(clean.title).toBe('Picture, sound, length and kills look good.');
    const bad = checkChip({ status: CHECK_STATE.DONE, result: { findings: [BLACK, { check: 'no_sound', cause: 'capture', warn: true }, HOLDS] } });
    expect(bad.label).toBe('⚠ 2');
    expect(bad.cls).toBe('rj-check-warn');
    expect(bad.title.split('\n')).toHaveLength(3);
    expect(checkChip({ status: CHECK_STATE.FAILED, error: 'no FFmpeg' }).title).toBe("Couldn't check this take: no FFmpeg");
    // The backend gave nothing back: nothing to show.
    expect(checkChip({ status: CHECK_STATE.DONE, result: null })).toBeNull();
    expect(checkChip(null)).toBeNull();
  });

  it('counts the take being checked by how far through it is', () => {
    const states = new Map([
      ['a', { status: CHECK_STATE.DONE }],
      ['b', { status: CHECK_STATE.CHECKING }],
    ]);
    expect(checksProgress(states, { done: 5, total: 10 })).toEqual({ done: 1, total: 2, pct: 75 });
    states.get('b').status = CHECK_STATE.FAILED;
    expect(checksProgress(states)).toBeNull();
  });

  it('checks each take stream once, in turn, and waits while blocked', async () => {
    let blocked = true;
    const check = vi.fn(async () => ({ findings: [] }));
    const onChange = vi.fn();
    const checks = createTakeChecks({ check, cancel: vi.fn(async () => {}), getFps: () => 300, isBlocked: () => blocked, onChange });
    checks.sync([job(), job({ id: '1' }), job({ id: '2', stream_folder: 'hudColor' })]);
    await settle();
    expect(check).not.toHaveBeenCalled();
    blocked = false;
    checks.run();
    await settle();
    await settle();
    expect(check.mock.calls).toEqual([
      ['D:/caps/s/chain_01_b0/take0000', 'all', 300],
      ['D:/caps/s/chain_01_b0/take0000', 'hudColor', 300],
    ]);
    expect(checks.stateFor('D:/caps/s/chain_01_b0/take0000|all').status).toBe(CHECK_STATE.DONE);
    expect(checks.progress()).toBeNull();
  });

  it('a pause cancels the running check and it is checked again on resume', async () => {
    let release;
    const check = vi.fn()
      .mockImplementationOnce(() => new Promise((_, reject) => { release = () => reject('cancelled'); }))
      .mockImplementation(async () => ({ findings: [BLACK] }));
    const cancel = vi.fn(async () => { release(); });
    const checks = createTakeChecks({ check, cancel, getFps: () => null, onChange: () => {} });
    checks.sync([job()]);
    await settle();
    checks.pause();
    await settle();
    expect(cancel).toHaveBeenCalledTimes(1);
    expect(checks.stateFor('D:/caps/s/chain_01_b0/take0000|all').status).toBe(CHECK_STATE.WAITING);
    checks.resume();
    await settle();
    await settle();
    expect(check).toHaveBeenCalledTimes(2);
    expect(checks.stateFor('D:/caps/s/chain_01_b0/take0000|all').result.findings).toEqual([BLACK]);
  });

  it('a check that fails says why, and the pass goes on', async () => {
    const check = vi.fn()
      .mockImplementationOnce(async () => { throw 'FFmpeg failed'; })
      .mockImplementation(async () => ({ findings: [] }));
    const checks = createTakeChecks({ check, cancel: vi.fn(), getFps: () => null, onChange: () => {} });
    checks.sync([job(), job({ id: '1', take_folder: 'D:/caps/s/chain_02_b0/take0000' })]);
    await settle();
    await settle();
    const failed = checks.stateFor('D:/caps/s/chain_01_b0/take0000|all');
    expect(failed.status).toBe(CHECK_STATE.FAILED);
    expect(failed.error).toBe('FFmpeg failed');
    expect(checks.stateFor('D:/caps/s/chain_02_b0/take0000|all').status).toBe(CHECK_STATE.DONE);
  });

  describe('a take checked a while ago', () => {
    const KEY = 'D:/caps/s/chain_01_b0/take0000|all';

    /** One take, checked once at 0 ms; `t.check` is the second call's. */
    async function checkedOnce() {
      const t = { clock: 0, handlers: {}, onChange: vi.fn(), check: vi.fn(async () => ({ findings: [BLACK] })) };
      const check = vi.fn().mockImplementationOnce(async () => ({ findings: [] })).mockImplementation((...args) => t.check(...args));
      t.cancel = vi.fn(async () => {});
      t.checks = createTakeChecks({
        check, cancel: t.cancel, listen: (name, cb) => { t.handlers[name] = cb; },
        getFps: () => null, onChange: t.onChange, now: () => t.clock,
      });
      t.checks.sync([job()]);
      await settle();
      return t;
    }

    it('is asked about again on a later scan, so a replaced video gets its own result', async () => {
      const t = await checkedOnce();
      t.clock = RECHECK_MS - 1;
      t.checks.sync([job()]);
      await settle();
      expect(t.check).not.toHaveBeenCalled();
      t.clock = RECHECK_MS;
      t.checks.sync([job()]);
      await settle();
      expect(t.check).toHaveBeenCalledTimes(1);
      expect(t.checks.stateFor(KEY).result.findings).toEqual([BLACK]);
      // The wait starts again from there.
      t.clock = RECHECK_MS * 2 - 1;
      t.checks.sync([job()]);
      await settle();
      expect(t.check).toHaveBeenCalledTimes(1);
    });

    it('keeps its result while it is asked, and reads as being checked once the backend reads it', async () => {
      const t = await checkedOnce();
      let answer;
      t.check = vi.fn(() => new Promise((resolve) => { answer = resolve; }));
      t.clock = RECHECK_MS;
      t.checks.sync([job()]);
      await settle();
      expect(t.checks.stateFor(KEY).status).toBe(CHECK_STATE.DONE);
      expect(t.checks.progress()).toBeNull();
      t.handlers.take_checks_progress({ payload: { take_folder: job().take_folder, done: 1, total: 4 } });
      expect(t.checks.stateFor(KEY).status).toBe(CHECK_STATE.CHECKING);
      expect(t.checks.progress()).toEqual({ done: 0, total: 1, pct: 25 });
      answer({ findings: [BLACK] });
      await settle();
      expect(t.checks.stateFor(KEY).status).toBe(CHECK_STATE.DONE);
      expect(t.checks.progress()).toBeNull();
    });

    it('whose check then failed is tried again after a wait that grows, and shows its new result', async () => {
      const t = await checkedOnce();
      t.check = vi.fn(async () => { throw 'no stream'; });
      const syncAt = async (ms) => {
        t.clock = ms;
        t.checks.sync([job()]);
        await settle();
      };
      // The drive is gone, or the video is still being copied.
      const failedAt = RECHECK_MS;
      await syncAt(failedAt);
      expect(t.checks.stateFor(KEY).status).toBe(CHECK_STATE.FAILED);
      await syncAt(failedAt + RETRY_MS - 1);
      expect(t.check).toHaveBeenCalledTimes(1);
      await syncAt(failedAt + RETRY_MS);
      expect(t.check).toHaveBeenCalledTimes(2);
      // The second failure waits twice as long.
      await syncAt(failedAt + RETRY_MS * 3 - 1);
      expect(t.check).toHaveBeenCalledTimes(2);
      let answer;
      t.check = vi.fn(() => new Promise((resolve) => { answer = resolve; }));
      await syncAt(failedAt + RETRY_MS * 3);
      expect(t.checks.stateFor(KEY).status).toBe(CHECK_STATE.FAILED);
      t.handlers.take_checks_progress({ payload: { take_folder: job().take_folder, done: 1, total: 4 } });
      expect(t.checks.stateFor(KEY).status).toBe(CHECK_STATE.CHECKING);
      answer({ findings: [BLACK] });
      await settle();
      expect(t.checks.stateFor(KEY)).toMatchObject({ status: CHECK_STATE.DONE, error: '', failures: 0 });
      expect(t.checks.stateFor(KEY).result.findings).toEqual([BLACK]);
    });

    it('is asked again after a pause that stopped it', async () => {
      const t = await checkedOnce();
      let stop;
      t.check = vi.fn()
        .mockImplementationOnce(() => new Promise((_, reject) => { stop = () => reject('cancelled'); }))
        .mockImplementation(async () => ({ findings: [BLACK] }));
      t.cancel.mockImplementation(async () => { stop(); });
      t.clock = RECHECK_MS;
      t.checks.sync([job()]);
      await settle();
      t.handlers.take_checks_progress({ payload: { take_folder: job().take_folder, done: 1, total: 4 } });
      t.checks.pause();
      await settle();
      expect(t.checks.stateFor(KEY).status).toBe(CHECK_STATE.WAITING);
      t.checks.resume();
      await settle();
      expect(t.check).toHaveBeenCalledTimes(2);
      expect(t.checks.stateFor(KEY).result.findings).toEqual([BLACK]);
    });
  });

  it('a capture batch stops the running check, and the pass goes on when it ends', async () => {
    const handlers = {};
    const listen = (name, cb) => { handlers[name] = cb; };
    let release;
    const check = vi.fn()
      .mockImplementationOnce(() => new Promise((_, reject) => { release = () => reject('cancelled'); }))
      .mockImplementation(async () => ({ findings: [] }));
    const cancel = vi.fn(async () => { release?.(); });
    const checks = createTakeChecks({ check, cancel, listen, getFps: () => null, onChange: () => {} });
    checks.sync([job()]);
    await settle();
    handlers.capture_status({ payload: { running: true } });
    await settle();
    expect(cancel).toHaveBeenCalledTimes(1);
    expect(checks.isHeld()).toBe(true);
    // Progress reports during the batch don't start anything.
    handlers.capture_status({ payload: { running: true } });
    checks.sync([job()]);
    checks.run();
    await settle();
    expect(check).toHaveBeenCalledTimes(1);
    handlers.capture_status({ payload: { running: false } });
    await settle();
    await settle();
    expect(check).toHaveBeenCalledTimes(2);
    expect(checks.stateFor('D:/caps/s/chain_01_b0/take0000|all').status).toBe(CHECK_STATE.DONE);
  });

  it('a render starting stops the running check', async () => {
    let rendering = false;
    let release;
    const check = vi.fn(() => new Promise((_, reject) => { release = () => reject('cancelled'); }));
    const cancel = vi.fn(async () => { release?.(); });
    const checks = createTakeChecks({ check, cancel, getFps: () => null, isBlocked: () => rendering, mustStop: () => rendering, onChange: () => {} });
    checks.sync([job()]);
    await settle();
    rendering = true;
    checks.sync([job()]);
    await settle();
    expect(cancel).toHaveBeenCalled();
    expect(checks.isRunning()).toBe(false);
    expect(checks.stateFor('D:/caps/s/chain_01_b0/take0000|all').status).toBe(CHECK_STATE.WAITING);
  });

  it('a take dropped from the list stops being read and the next one is checked', async () => {
    let release;
    const check = vi.fn()
      .mockImplementationOnce(() => new Promise((_, reject) => { release = () => reject('cancelled'); }))
      .mockImplementation(async () => ({ findings: [] }));
    const cancel = vi.fn(async () => { release?.(); });
    const other = job({ id: '1', take_folder: 'D:/caps/s/chain_02_b0/take0000' });
    const checks = createTakeChecks({ check, cancel, getFps: () => null, onChange: () => {} });
    checks.sync([job(), other]);
    await settle();
    checks.sync([other]);
    await settle();
    await settle();
    expect(cancel).toHaveBeenCalledTimes(1);
    expect(check).toHaveBeenCalledTimes(2);
    expect(checks.stateFor('D:/caps/s/chain_02_b0/take0000|all').status).toBe(CHECK_STATE.DONE);
  });
});
