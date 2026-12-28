import { describe, it, expect } from 'vitest';
import { CLIP_ACTION, clipView } from './clip_view.js';
import { jobsByTake } from './clips_page_logic.js';
import { recordTake } from './take_index.js';
import { formatWhen } from './render_history.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CLIPS_PAGE;
const AT = new Date(2026, 11, 3, 14, 5).getTime();

/** The row of one captured clip, with `streak`'s fields and the render list's `jobs`. */
function view(streak = {}, jobs = [], { take = true, warningOf = () => null } = {}) {
  const takeIndex = {};
  if (take) recordTake(takeIndex, 's/take0015', ['u'], { captured_at: AT, take_folder: 'D:/take0015' });
  const clip = {
    demo: { path: 'd', name: 'd.dem' }, keys: take ? ['s/take0015'] : [], name: 'flash_4k', player: 'Ace', mapName: 'dod_flash', time: '3:20',
    streak: { kill_count: 4, status: 'Captured', ...streak },
  };
  return clipView(clip, { takeIndex, byTake: jobsByTake(jobs.map((job) => ({ take_key: 's/take0015', take_folder: 'D:/take0015', ...job }))), warningOf });
}

describe("a clip's row", () => {
  it('names the clip, who it is of, its map and a Maybe', () => {
    expect(view().about).toBe('Ace · dod_flash');
    expect(view({ curation: 'Maybe' }).about).toBe('Ace · dod_flash · Maybe');
    expect(view({ notes: ' nice ' }).note).toBe('nice');
  });

  it('offers what comes next', () => {
    expect(view({ status: 'Pending' }, [], { take: false }).action).toBe(null);
    expect(view().action).toEqual({ id: CLIP_ACTION.RENDER, label: S.RENDER });
    expect(view({}, [{ status: 'Queued' }]).action.id).toBe(CLIP_ACTION.CANCEL);
    expect(view({}, [{ status: 'Error' }]).action).toEqual({ id: CLIP_ACTION.RENDER, label: S.RENDER_AGAIN });
    expect(view({ status: 'Rendered' }, [{ status: 'Finished', output_path: 'E:/a.mov' }]).action.id).toBe(CLIP_ACTION.VIDEO);
    // Rendered by hand: there is no video to show.
    expect(view({ status: 'Rendered' }).action).toBe(null);
    // Captured by hand: there is no take to render.
    expect(view({}, [], { take: false }).action).toBe(null);
  });

  it('says what its render is doing, else which take it has', () => {
    expect(view().line).toEqual({ text: 'take0015 · 2026-12-03', title: formatWhen(AT) });
    expect(view({}, [{ status: 'Rendering', progress: 45 }]).line).toEqual({ text: 'Rendering, 45%' });
    expect(view({}, [{ status: 'Queued' }]).line).toEqual({ text: S.WAITING });
    expect(view({}, [{ status: 'Error' }]).line).toEqual({ text: S.RENDER_FAILED, problem: true });
    expect(view({}, [], { take: false }).line).toBe(null);
  });

  it('marks what is wrong with the take once, however many rows say so', () => {
    const jobs = [{ status: 'Finished', has_no_sound: true, partial: { why: 'salvaged' } }, { status: 'Finished', has_no_sound: true }];
    const labels = view({}, jobs, { warningOf: () => ({ label: '2 warnings', title: 'black' }) }).problems.map((p) => p.label);
    expect(labels).toEqual([STRINGS.RENDER.PARTIAL_TAKE_LABEL, STRINGS.RENDER.NO_SOUND_LABEL, '2 warnings']);
    expect(view().problems).toEqual([]);
  });
});
