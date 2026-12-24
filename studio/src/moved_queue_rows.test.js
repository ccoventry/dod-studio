import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ consolidateRealPaths: vi.fn(), logFrontendEvent: vi.fn() }));
const { realPathsFor, followMovedRows, REAL_PATHS_WAIT_MS } = await import('./moved_queue_rows.js');
const { consolidateRealPaths, logFrontendEvent } = await import('./ipc_bridge.js');

const follow = (demos, pairs, real = new Map()) => followMovedRows(demos, pairs, real, (demo, to) => {
  const move = { from: demo.path, to };
  demo.path = to;
  return move;
});

describe('queue rows that follow a moved demo (#872)', () => {
  it('follows a row that names the demo through a mapped drive', async () => {
    const row = { path: 'Z:\\old\\a.dem' };
    const pairs = [{ from: '\\\\nas\\demos\\old\\a.dem', to: 'F:\\All\\a.dem' }];
    consolidateRealPaths.mockImplementationOnce(async (paths) => paths.map((p) => p.replace('Z:', '\\\\nas\\demos')));
    const real = await realPathsFor([row], pairs);
    expect(follow([row], pairs, real)).toEqual([{ from: 'Z:\\old\\a.dem', to: 'F:\\All\\a.dem' }]);
  });

  it('compares paths as written when they cannot be resolved', async () => {
    consolidateRealPaths.mockRejectedValueOnce(new Error('no'));
    const [a, b] = [{ path: 'C:/old/a.dem' }, { path: 'Z:\\b.dem' }];
    const pairs = [{ from: 'c:\\old\\A.dem', to: 'F:\\a.dem' }, { from: '\\\\nas\\demos\\b.dem', to: 'F:\\b.dem' }];
    expect(follow([a, b], pairs, await realPathsFor([a, b], pairs))).toHaveLength(1);
    expect([a.path, b.path]).toEqual(['F:\\a.dem', 'Z:\\b.dem']);
  });

  it('stops waiting for an offline network drive and compares paths as written', async () => {
    vi.useFakeTimers();
    try {
      consolidateRealPaths.mockReturnValueOnce(new Promise(() => {}));
      const row = { path: 'C:\\old\\a.dem' };
      const pairs = [{ from: 'C:\\old\\a.dem', to: 'F:\\a.dem' }];
      const asked = realPathsFor([row, { path: 'Z:\\b.dem' }], pairs);
      await vi.advanceTimersByTimeAsync(REAL_PATHS_WAIT_MS);
      expect(follow([row], pairs, await asked)).toHaveLength(1);
      expect(logFrontendEvent).toHaveBeenCalledOnce();
    } finally {
      vi.useRealTimers();
    }
  });

  it('never puts two rows on one file, by whatever path the other has it', () => {
    const [kept, copy] = [{ path: 'Z:\\a.dem' }, { path: 'E:\\copy.dem' }];
    const real = new Map([['Z:\\a.dem', '\\\\nas\\demos\\a.dem']]);
    expect(follow([kept, copy], [{ from: 'E:\\copy.dem', to: '\\\\nas\\demos\\a.dem' }], real)).toEqual([]);
    expect(copy.path).toBe('E:\\copy.dem');
  });

  it('a name one demo left is free for the next', () => {
    const [a, b] = [{ path: 'C:\\x\\a.dem' }, { path: 'C:\\y\\a.dem' }];
    const moves = follow([a, b], [{ from: 'C:\\x\\a.dem', to: 'C:\\z\\a.dem' }, { from: 'C:\\y\\a.dem', to: 'C:\\x\\a.dem' }]);
    expect(moves).toHaveLength(2);
    expect([a.path, b.path]).toEqual(['C:\\z\\a.dem', 'C:\\x\\a.dem']);
  });
});
