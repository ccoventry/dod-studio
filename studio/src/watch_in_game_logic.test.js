import { describe, it, expect, afterEach } from 'vitest';
import {
  recordingOnlyCommands, watchPayload, testCapturePayload, testSessionId, watchStep, landedTestTake,
  tryButtonHint, setTryHintSource, isTryBusy, setTryBusy, TEST_HALF_WINDOW_SECONDS,
} from './watch_in_game_logic.js';

const settings = { hlae_path: 'C:/hlae.exe', game_path: 'C:/hl.exe', capture_mode: 'direct_to_video', record_start_lead: 5, record_stop_trail: 5, init_commands: ['mirv_fov 100'] };
const streak = { source_demo: 'D:/a.dem', start_index: 1, end_index: 3, kills: [[1, 1, 'k'], [2, 2, 'k'], [3, 3, 'k'], [4, 4, 'k']], kill_count: 4 };

describe('Watch in Game payload', () => {
  it('is the capture settings with one highlight, unchanged', () => {
    const p = watchPayload(settings, streak);
    expect(p.streaks).toEqual([streak]);
    expect(p.init_commands).toEqual(['mirv_fov 100']);
    expect(p.record_start_lead).toBe(5);
    expect(p.reuse_game_pid).toBe(null);
  });
});

describe('Test Capture payload', () => {
  const when = new Date(2026, 11, 17, 3, 4, 5);

  it('records 1 s at the kill range first kill, in a test session of its own', () => {
    const p = testCapturePayload(settings, streak, when);
    expect(p.streaks).toHaveLength(1);
    expect(p.streaks[0].start_index).toBe(1);
    expect(p.streaks[0].end_index).toBe(1);
    expect(p.record_start_lead + p.record_stop_trail).toBe(1);
    expect(p.record_start_lead).toBe(TEST_HALF_WINDOW_SECONDS);
    expect(p.session_id).toBe('test_capture_20261217_030405');
    // Never mapped back to the highlight or the project.
    expect(p.streak_uids).toEqual([]);
    expect(p.project_path).toBe(null);
    // The highlight itself is left alone.
    expect(streak.end_index).toBe(3);
  });

  it('starts at the first kill when the kill range was never set', () => {
    const p = testCapturePayload(settings, { ...streak, start_index: undefined }, when);
    expect(p.streaks[0].end_index).toBe(0);
  });

  it('names its session with a stamp the backend takes as a test capture', () => {
    expect(testSessionId(new Date(2026, 0, 2, 13, 0, 9))).toBe('test_capture_20260102_130009');
    expect(testSessionId()).toMatch(/^test_capture_\d{8}_\d{6}$/);
  });

  it('finds the take that landed, or none', () => {
    expect(landedTestTake({ blocks: [{ captured: false, take_folder: 'a' }, { captured: true, take_folder: 'b' }] })).toBe('b');
    expect(landedTestTake({ blocks: [{ captured: false, take_folder: 'a' }] })).toBe(null);
    expect(landedTestTake(null)).toBe(null);
  });
});

describe('Watch in Game steps', () => {
  it('fills the bar step by step and ends at the pre-roll', () => {
    const steps = ['planning', 'sending', 'loading', 'seeking'].map((stage) => watchStep({ stage }));
    const done = steps.map((s) => s.done);
    expect(done).toEqual([...done].sort((a, b) => a - b));
    expect(steps.every((s) => !s.ended)).toBe(true);
    const end = watchStep({ stage: 'at_pre_roll', seconds: 12.34 });
    expect(end.ended).toBe(true);
    expect(end.done).toBe(end.total);
    expect(end.text).toContain('12.3 s');
    expect(end.text).toContain('pauses at the clip\'s end');
    expect(end.text).not.toContain('keeps playing');
  });

  it('ends on a problem, a failure, a timeout, a closed game or another user, saying which', () => {
    expect(watchStep({ stage: 'problem', why: 'demo 1 of 1 skipped: x' }).text).toContain('demo 1 of 1 skipped: x');
    expect(watchStep({ stage: 'failed', why: 'no hook' })).toMatchObject({ ended: true, kind: 'error' });
    expect(watchStep({ stage: 'gave_up' })).toMatchObject({ ended: true, kind: 'warning' });
    expect(watchStep({ stage: 'game_closed' })).toMatchObject({ ended: true, kind: 'warning' });
    expect(watchStep({ stage: 'stopped' })).toMatchObject({ ended: true, kind: null });
    expect(watchStep({ stage: 'nonsense' })).toBe(null);
  });
});

describe('Watch hint', () => {
  afterEach(() => setTryHintSource(null));

  it('names each recording-only command once, Scheduled ones too', () => {
    expect(recordingOnlyCommands(
      ['mirv_fov 100', 'mirv_movie_splitstreams 3', ' mirv_matte_entities add 10'],
      [{ command: 'mirv_movie_splitstreams 3' }, { command: 'mirv_matte_xray 1' }, { command: 'hud_deathnotice_time 555' }],
    )).toEqual(['mirv_movie_splitstreams 3', 'mirv_matte_entities add 10', 'mirv_matte_xray 1']);
    expect(recordingOnlyCommands()).toEqual([]);
  });

  it('reads the Capture tab through its source, and says nothing without one', () => {
    expect(tryButtonHint()).toEqual({ recordingOnly: [], obsMode: false });
    setTryHintSource(() => ({ initCommands: ['mirv_matte_xray 1'], customCommands: [], captureMode: 'obs' }));
    expect(tryButtonHint()).toEqual({ recordingOnly: ['mirv_matte_xray 1'], obsMode: true });
  });

  it('keeps the busy flag', () => {
    setTryBusy(true);
    expect(isTryBusy()).toBe(true);
    setTryBusy(false);
    expect(isTryBusy()).toBe(false);
  });
});
