// The Render tab's Custom FFmpeg args are saved as they are typed, like the boxes
// beside them, so a Studio that crashes doesn't lose them.
import { expect, it, vi } from 'vitest';

vi.mock('@tauri-apps/api/event', () => ({ listen: async () => () => {} }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: async () => undefined }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));

const box = () => {
  const el = new EventTarget();
  return Object.assign(el, { value: '', style: {}, dataset: {}, options: [], hidden: false, classList: { add() {}, remove() {}, toggle() {} }, closest: () => null, removeAttribute() {}, setAttribute() {} });
};
const boxes = { '#render-custom-codec-input': box(), '#render-fps-input': box() };
globalThis.document = { querySelector: (selector) => boxes[selector] ?? null, querySelectorAll: () => [], getElementById: () => null, addEventListener() {} };
globalThis.window = { addEventListener() {} };

const { initRenderUI } = await import('./render_pane.js');

it.each(Object.keys(boxes))('typing in %s saves the settings', (selector) => {
  const save = vi.fn();
  initRenderUI(() => [], () => [], save, { getTakeIndex: () => ({}), getAllDemos: () => [] });
  boxes[selector].dispatchEvent(new Event('input'));
  expect(save).toHaveBeenCalled();
});
