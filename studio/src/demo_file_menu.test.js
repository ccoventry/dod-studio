import { describe, it, expect, vi } from 'vitest';
import { STRINGS } from './strings.js';

vi.mock('./demo_menu_actions.js', () => ({ copyOfDemo: vi.fn(), createDemoFileActions: vi.fn() }));
vi.mock('./row_menu.js', () => ({ startRowMenu: vi.fn() }));
vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn() }));
const { demoFileMenuItems } = await import('./demo_file_menu.js');

const F = STRINGS.DEMO_FILE_MENU;
const act = { openInAnalyzer: vi.fn(), add: vi.fn(), openFolder: vi.fn(), copyName: vi.fn(), copyPath: vi.fn() };
const items = (where = {}) => demoFileMenuItems({ queued: false, inAnalyzer: false, ...where }, act).filter(Boolean);
const labels = (list) => list.map((item) => (item.separator ? '-' : item.label));

describe('demoFileMenuItems', () => {
  it('opens first, then adds, then copies', () => {
    expect(labels(items())).toEqual([
      'Open in Demo Analyzer', 'Add to Queue', 'Open Folder in Explorer', '-', 'Copy Demo Name', 'Copy Path',
    ]);
  });
  it('dims the add with the reason for a demo that is there already', () => {
    const add = (where) => items(where).find((item) => item.label === F.ADD);
    expect(add().disabled).toBe(false);
    expect(add({ queued: true }).disabled).toBe(F.ALREADY_ADDED);
  });
  it("leaves the Analyzer out of its own list, where a click opens a demo", () => {
    expect(labels(items({ inAnalyzer: true }))[0]).toBe('Add to Queue');
  });
});
