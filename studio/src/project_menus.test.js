import { describe, it, expect, vi } from 'vitest';
import { STRINGS } from './strings.js';

vi.mock('./demo_menu_actions.js', () => ({ copyOfDemo: vi.fn(), createDemoFileActions: vi.fn() }));
vi.mock('./row_menu.js', () => ({ startRowMenu: vi.fn() }));
vi.mock('./ipc_bridge.js', () => ({ filesExist: vi.fn(), logFrontendEvent: vi.fn() }));
const { projectFileItems } = await import('./project_menus.js');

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
