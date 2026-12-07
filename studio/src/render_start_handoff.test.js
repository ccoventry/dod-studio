// The wiring of #1868: only Render While Capturing's Start says `handoff`, so
// a running batch takes its clip while any other Start is still refused.
import { describe, it, expect, vi } from 'vitest';

const handlers = {};
const invoke = vi.fn(() => Promise.resolve());
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...args) => invoke(...args) }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn((name, handler) => { handlers[name] = handler; return Promise.resolve(() => {}); }),
}));

vi.mock('./finish_clips.js', () => ({ renderPayloadFor: vi.fn(() => ({ payload: { takes: ['T:/take_a'] } })) }));
vi.mock('./capture_pane.js', () => ({ markClipCaptured: vi.fn(), showCaptureRoomLine: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));

globalThis.document = { querySelector: () => null };

const { startQueuedRender } = await import('./ipc_bridge.js');
const { initRenderWhileCapturing } = await import('./render_while_capturing.js');

describe('start_queued_render hand-off flag (#1868)', () => {
  it('a plain Start sends handoff false', async () => {
    invoke.mockClear();
    await startQueuedRender();
    expect(invoke).toHaveBeenCalledWith('start_queued_render', { handoff: false });
  });

  it('a clip Render While Capturing queues starts with handoff true', async () => {
    invoke.mockClear();
    initRenderWhileCapturing();
    await handlers.capture_clip_ready({ payload: { take_folder: 'T:/take_a' } });
    await vi.waitFor(() => {
      expect(invoke).toHaveBeenCalledWith('start_queued_render', { handoff: true });
    });
  });
});
