import { describe, it, expect, vi } from 'vitest';
import { readFileSync } from 'node:fs';

vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn() }));
vi.mock('./master_pane.js', () => ({ getCheckedDemoPaths: () => [], setCheckedDemoPaths: () => {}, getVisibleDemos: () => [] }));
vi.mock('./themed_confirm.js', () => ({ themedConfirm: async () => true }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));

const { createQueueActions } = await import('./queue_actions.js');

describe('the Clear prompt names the project file (#1747)', () => {
  it('createQueueActions refuses to start without saveTargetLine, so a missing wire is loud', () => {
    expect(() => createQueueActions({ getDemos: () => [], replaceDemos: () => {}, saveProjectSession: async () => true }))
      .toThrow(/saveTargetLine/);
  });

  it("main.js wires the project session's line into it", () => {
    const main = readFileSync(new URL('./main.js', import.meta.url), 'utf8');
    expect(main).toMatch(/createQueueActions\(\{[^}]*saveTargetLine: \(\) => projectSession\.saveTargetLine\(\)/s);
  });
});
