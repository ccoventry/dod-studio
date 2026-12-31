import { describe, it, expect, vi } from 'vitest';
import { STRINGS } from './strings.js';
import { isSaidElsewhere, isSaying, saidElsewhere, setStatusLine, uiStatusText } from './status_line.js';

describe('capture status line (#534)', () => {
  it("drops the engine's log-only pointers", () => {
    const fromEngine = 'Error: Capture Engine Aborted — hl.exe exited early — see [HLAE] lines above in this log for timing. (see View Logs for details)';
    expect(uiStatusText(fromEngine)).toBe('Error: Capture Engine Aborted — hl.exe exited early');
  });

  it('drops either one on its own', () => {
    expect(uiStatusText('Capture Engine Aborted — no hl.exe (see View Logs for details)'))
      .toBe('Capture Engine Aborted — no hl.exe');
    expect(uiStatusText('x — see [HLAE] lines above in this log for timing.')).toBe('x');
  });

  it('leaves everything else alone', () => {
    expect(uiStatusText('Status: Waiting...')).toBe('Status: Waiting...');
    expect(uiStatusText(undefined)).toBe('');
  });

  it('names a setting as the look that shows does, like the toast beside it', () => {
    vi.stubGlobal('document', { documentElement: { classList: { contains: () => true } } });
    const el = {};
    setStatusLine(el, STRINGS.CAPTURE.OBS_NOT_CONNECTED_WARNING);
    vi.unstubAllGlobals();
    expect(el.textContent).toContain('Settings, under OBS');
    expect(el.title).toBe(el.textContent);
  });

  it('still says a text once the other look renamed its places, and not once it says something else', () => {
    const el = {};
    setStatusLine(el, STRINGS.CAPTURE.OBS_NOT_CONNECTED_WARNING);
    vi.stubGlobal('document', { documentElement: { classList: { contains: () => true } } });
    expect(isSaying(el, STRINGS.CAPTURE.OBS_NOT_CONNECTED_WARNING)).toBe(true);
    // Said in the look that shows, the line has the renamed places in it.
    setStatusLine(el, STRINGS.CAPTURE.OBS_NOT_CONNECTED_WARNING);
    expect(isSaying(el, STRINGS.CAPTURE.OBS_NOT_CONNECTED_WARNING)).toBe(true);
    el.textContent = 'Something new';
    expect(isSaying(el, STRINGS.CAPTURE.OBS_NOT_CONNECTED_WARNING)).toBe(false);
    vi.unstubAllGlobals();
    expect(isSaying(null, 'x')).toBe(false);
  });

  it('a line marked as said elsewhere in today’s look still is once the new look renamed it', () => {
    const [today, renamed] = [STRINGS.FINISH.doneSummary(3, 1, 0), '3 clips ready, 1 failed — see the Clips page.'];
    const el = { dataset: {}, textContent: today };
    saidElsewhere(el);
    expect(isSaidElsewhere(el)).toBe(true);
    vi.stubGlobal('document', { documentElement: { classList: { contains: () => true } } });
    el.textContent = renamed;
    expect(isSaidElsewhere(el)).toBe(true);
    el.textContent = 'Something new';
    expect(isSaidElsewhere(el)).toBe(false);
    vi.unstubAllGlobals();
  });
});
