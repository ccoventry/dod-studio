import { describe, it, expect, vi } from 'vitest';
import { projectFileItems } from './project_menus.js';
import { STRINGS } from './strings.js';

const act = { openFolder: vi.fn(), copyPath: vi.fn() };
const reasons = (items) => items.map((item) => item.disabled);

describe('projectFileItems', () => {
  it('shows the folder and copies the path of a saved project', () => {
    const items = projectFileItems('D:/p/wsod.dodstudio', false, act);
    expect(reasons(items)).toEqual([false, false]);
    items.forEach((item) => item.onSelect());
    expect(act.openFolder).toHaveBeenCalledWith('D:/p/wsod.dodstudio');
    expect(act.copyPath).toHaveBeenCalledWith('D:/p/wsod.dodstudio');
  });
  it('dims both while the project has no file', () => {
    expect(reasons(projectFileItems(null, false, act))).toEqual([STRINGS.NAV.PROJECT_NOT_SAVED, STRINGS.NAV.PROJECT_NOT_SAVED]);
  });
  it('still copies the path of a file that is gone', () => {
    expect(reasons(projectFileItems('D:/p/gone.dodstudio', 'gone', act))).toEqual(['gone', false]);
  });
});
