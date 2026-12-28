import { describe, it, expect, vi } from 'vitest';

const tableReads = vi.fn();
const find = vi.fn(() => ({ get rows() { tableReads(); return []; } }));
const clipView = vi.fn(() => ({}));
vi.mock('./shell_nodes.js', () => ({ find }));
vi.mock('./clip_view.js', () => ({ clipView }));
vi.mock('./clip_name.js', () => ({ clipNameFor: () => ({ name: 'clip' }) }));
vi.mock('./clip_name_ui.js', () => ({ getClipNameTemplate: () => '' }));
vi.mock('./master_pane.js', () => ({ queueRecorderOf: () => null }));
vi.mock('./render_pane.js', () => ({ isRenderBatchRunning: () => false, isTakeStarting: () => false, renderJobs: () => [] }));

const { createClipsSource } = await import('./clips_source.js');

const streak = (n, more = {}) => ({ uid: `d#${n}`, kills: [[n, n, 'Weapon::Garand']], curation: 'Keep', ...more });

function sourceOf(streaks) {
  const source = createClipsSource({ getDemos: () => [{ path: 'd', name: 'd.dem', streaks }], getTakeIndex: () => ({}), getProjectTeams: () => null, batch: { spotOf: () => null, troubleOf: () => null } });
  source.collect();
  return source;
}

describe("the page's clips", () => {
  it("a draw reads the render table once and makes each clip's view once", () => {
    const source = sourceOf([streak(1), streak(2), streak(3)]);
    for (let draw = 1; draw <= 2; draw += 1) {
      source.readRenders();
      // The list, the tick bar and the main button each ask.
      for (let i = 0; i < 3; i += 1) source.all().forEach(source.viewOf);
      expect(tableReads).toHaveBeenCalledTimes(draw);
      expect(clipView).toHaveBeenCalledTimes(3 * draw);
    }
  });

  it('a skipped one is never one the next batch takes', () => {
    const source = sourceOf([streak(1, { selected: true }), streak(2, { selected: true, curation: 'Skip' })]);
    expect(source.ticked().map(({ uid }) => uid)).toEqual(['d#1']);
  });
});
