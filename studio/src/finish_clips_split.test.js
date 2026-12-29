import { describe, it, expect, vi, beforeAll, afterAll } from 'vitest';

vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));

const { initFinishClips, splitFinishedTakes } = await import('./finish_clips.js');
const { recordTake } = await import('./take_index.js');

describe('splitFinishedTakes (#1863)', () => {
  // A page with no settings on it: each goes by its default.
  beforeAll(() => {
    vi.stubGlobal('document', { querySelector: () => null, querySelectorAll: () => [], addEventListener: () => {} });
    initFinishClips({ getExportDirs: () => ['E:/out'] });
  });
  afterAll(() => vi.unstubAllGlobals());

  it('queues apart only the takes that were recorded finished', () => {
    const takeIndex = {};
    recordTake(takeIndex, 's/finished', ['a'], { settings: { codec: 'hevc_nvenc' } });
    recordTake(takeIndex, 's/lossless', ['b'], { settings: { codec: 'utvideo' } });
    const takes = ['finished', 'lossless', 'unknown'].map((name) => ({ key: `s/${name}`, folder: `D:/${name}` }));
    const folders = takes.map(({ folder }) => folder);
    const { payload, rest } = splitFinishedTakes(folders, takes, takeIndex);
    expect(payload.render_directories).toEqual(['D:/finished']);
    expect(rest).toEqual(['D:/lossless', 'D:/unknown']);
    expect(splitFinishedTakes(rest, takes, takeIndex)).toEqual({ payload: null, rest });
  });
});
