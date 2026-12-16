import { describe, it, expect, vi } from 'vitest';
import { skippedLine, startSkippedDemosLine } from './skipped_demos_line.js';

const WHY = 'the demo did not load in three minutes, so its load was stopped';

describe('a demo the game skipped (#2025)', () => {
  it('names the demo and the reason, or only the reason', () => {
    expect(skippedLine({ demo: 'a.dem', why: WHY })).toContain('a.dem');
    expect(skippedLine({ demo: 'a.dem', why: WHY })).toContain(WHY);
    expect(skippedLine({ demo: null, why: 'the batch has no demos' })).toContain('the batch has no demos');
    expect(skippedLine({ demo: 'a.dem', why: ' ' })).toBe('');
    expect(skippedLine(undefined)).toBe('');
  });

  it('shows one line per skipped demo, keeps them after the batch, clears them at the next start', () => {
    const handlers = {};
    const listen = vi.fn((name, fn) => {
      handlers[name] = fn;
      return Promise.resolve(() => {});
    });
    const el = { hidden: true, textContent: '', title: '' };
    const toast = vi.fn();
    startSkippedDemosLine({ el, listen, toast });
    startSkippedDemosLine({ el, listen, toast });
    expect(listen).toHaveBeenCalledTimes(2);

    handlers.capture_status({ payload: { running: true } });
    handlers.capture_demo_skipped({ payload: { demo: 'a.dem', why: WHY } });
    handlers.capture_demo_skipped({ payload: { demo: 'b.dem', why: 'the demo stopped playing' } });
    expect(el.hidden).toBe(false);
    expect(el.textContent.split('\n')).toHaveLength(2);
    expect(el.textContent).toContain('b.dem');
    expect(el.title).not.toBe('');
    expect(toast).toHaveBeenCalledTimes(2);

    // Back from an overnight batch: the lines are still there.
    handlers.capture_status({ payload: { running: false } });
    expect(el.hidden).toBe(false);

    // The next batch starts clean.
    handlers.capture_status({ payload: { running: true } });
    expect(el.hidden).toBe(true);
    expect(el.textContent).toBe('');
  });

  it('shows two same-named demos apart, and toasts the first in full and the rest once', () => {
    vi.resetModules();
    return import('./skipped_demos_line.js').then(({ startSkippedDemosLine: start }) => {
      const handlers = {};
      const listen = (name, fn) => {
        handlers[name] = fn;
        return Promise.resolve(() => {});
      };
      const el = { hidden: true, textContent: '', title: '' };
      const toast = vi.fn();
      start({ el, listen, toast });
      handlers.capture_status({ payload: { running: true } });
      handlers.capture_demo_skipped({ payload: { demo: 'match.dem', number: 1, why: WHY } });
      handlers.capture_demo_skipped({ payload: { demo: 'match.dem', number: 2, why: WHY } });
      handlers.capture_demo_skipped({ payload: { demo: 'match.dem', number: 2, why: WHY } });
      handlers.capture_demo_skipped({ payload: { demo: 'other.dem', number: 3, why: WHY } });
      expect(el.textContent.split('\n')).toHaveLength(3);
      expect(toast).toHaveBeenCalledTimes(2);
      expect(toast.mock.calls[0][0]).toContain('match.dem');
    });
  });
});
