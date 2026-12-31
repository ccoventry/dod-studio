// A take that doesn't say its rate is read at the Source FPS box's, the same by its
// render, its pictures and its checks, and an empty box is 300 for all three.
import { expect, it, vi } from 'vitest';

const started = vi.hoisted(() => ({}));
vi.mock('@tauri-apps/api/event', () => ({ listen: async () => () => {} }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: async () => undefined }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./take_preview.js', async (real) => ({ ...await real(), startTakePreview: (deps) => { started.pictures = deps; } }));
vi.mock('./take_checks.js', async (real) => ({ ...await real(), startTakeChecks: (deps) => { started.checks = deps; } }));

const el = () => Object.assign(new EventTarget(), {
  value: '', style: {}, dataset: {}, options: [], classList: { add() {}, remove() {}, toggle() {} }, closest: () => null, removeAttribute() {}, setAttribute() {},
});
const fps = el();
globalThis.document = { querySelector: (selector) => (selector === '#render-fps-input' ? fps : null), querySelectorAll: () => [], getElementById: () => null, addEventListener() {} };
globalThis.window = { addEventListener() {} };

const { initRenderUI } = await import('./render_pane.js');
const { scanPayload } = await import('./render_scan_payload.js');
initRenderUI(() => [], () => [], () => {}, { getTakeIndex: () => ({}), getAllDemos: () => [] });

it.each([['', 300], ['60', 60]])('a Source FPS box of "%s" is %i everywhere', (typed, rate) => {
  fps.value = typed;
  const render = scanPayload([], { exportDirs: [], takeIndex: {}, demos: [], projectTeams: {} });
  expect([render.fps, started.pictures.getFps(), started.checks.getFps()]).toEqual([rate, rate, rate]);
});
