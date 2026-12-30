import { describe, it, expect, vi } from 'vitest';
import { problemLines, startGameProblemsLine } from './game_problems_line.js';

const SPRAY = 'Spray a.png not used -- it is not a PNG';

describe("problems in the batch's game (#1602)", () => {
  it('lists a few in the words of the game and counts the rest', () => {
    expect(problemLines([])).toBe('');
    expect(problemLines([SPRAY])).toContain(SPRAY);
    const lines = problemLines(['1', '2', '3', '4', '5', '6', '7']).split('\n');
    expect(lines).toHaveLength(6);
    expect(lines[4]).toContain('5');
    expect(lines[5]).toContain('2 more');
  });

  it('shows each once, keeps them after the batch, clears them at the next start', () => {
    const handlers = {};
    const listen = vi.fn((name, fn) => {
      handlers[name] = fn;
      return Promise.resolve(() => {});
    });
    const el = { hidden: true, textContent: '', title: '' };
    startGameProblemsLine({ el, listen });
    startGameProblemsLine({ el, listen });
    expect(listen).toHaveBeenCalledTimes(2);

    handlers.capture_status({ payload: { running: true } });
    for (const payload of [SPRAY, SPRAY, 'another', '', null, { text: 'x' }]) {
      handlers.capture_game_problem({ payload });
    }
    expect(el.hidden).toBe(false);
    expect(el.textContent.split('\n')).toHaveLength(2);
    expect(el.title).not.toBe('');

    // Back from an overnight batch: the lines are still there.
    handlers.capture_status({ payload: { running: false } });
    expect(el.hidden).toBe(false);

    handlers.capture_status({ payload: { running: true } });
    expect(el.hidden).toBe(true);
    expect(el.textContent).toBe('');
  });
});
