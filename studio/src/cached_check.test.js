import { describe, it, expect, vi } from 'vitest';
import { createCachedCheck } from './cached_check.js';

const KEEP_MS = 3000;

/** A checker whose calls each wait for `answers[n](value)`, on a stopped clock. */
function held() {
  const answers = [];
  const ask = vi.fn(() => new Promise((resolve) => { answers.push(resolve); }));
  return { answers, ask, cached: createCachedCheck({ ask, keepMs: KEEP_MS, now: () => 0 }) };
}

describe('createCachedCheck', () => {
  it('finds an answer under either slash and any case, and asks with the path as given', async () => {
    const ask = vi.fn(async () => 'yes');
    const cached = createCachedCheck({ ask, keepMs: KEEP_MS, now: () => 0 });
    expect(await cached.check('C:/Demos/a.dem', 1)).toBe('yes');
    expect(await cached.check('c:\\demos\\A.dem', 1)).toBe('yes');
    expect(cached.last('c:\\demos\\A.dem')).toBe('yes');
    expect(ask.mock.calls).toEqual([['C:/Demos/a.dem', 1]]);
  });

  it('asks again after a forget, though the answer is fresh, and tells who shows it', async () => {
    const answers = ['no', 'yes'];
    const cached = createCachedCheck({ ask: async () => answers.shift(), keepMs: KEEP_MS, now: () => 0 });
    const heard = [];
    cached.onForgotten((key) => heard.push([key, cached.last(key)]));
    expect(await cached.check('C:/demos/a.dem')).toBe('no');
    cached.forget('c:\\demos\\a.dem');
    expect(heard).toEqual([['c:\\demos\\a.dem', null]]);
    expect(await cached.check('C:/demos/a.dem')).toBe('yes');
  });

  it('asks again after a drop too, and tells nobody', async () => {
    const answers = ['no', 'yes'];
    const cached = createCachedCheck({ ask: async () => answers.shift(), keepMs: KEEP_MS, now: () => 0 });
    const heard = vi.fn();
    cached.onForgotten(heard);
    expect(await cached.check('C:/demos/a.dem')).toBe('no');
    cached.drop('c:\\demos\\a.dem');
    expect(await cached.check('C:/demos/a.dem')).toBe('yes');
    expect(heard).not.toHaveBeenCalled();
  });

  it('a check under way at a forget is neither shared nor remembered', async () => {
    const { answers, ask, cached } = held();
    const before = cached.check('a.dem');
    await vi.waitFor(() => expect(ask).toHaveBeenCalledTimes(1));
    cached.forget('a.dem');
    const after = cached.check('a.dem');
    await vi.waitFor(() => expect(ask).toHaveBeenCalledTimes(2));
    answers[1]('yes');
    expect(await after).toBe('yes');
    answers[0]('no');
    expect(await before).toBe('no');
    expect(cached.last('a.dem')).toBe('yes');
  });
});
