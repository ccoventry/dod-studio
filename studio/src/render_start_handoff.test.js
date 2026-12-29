// The wiring of #1868: a Start that follows its own queue says `handoff`, here Render
// While Capturing's, so a running batch takes its clip while the button's is still refused. It
// also passes on the Clear Queue count (#2011) and the batches-ended and
// cancel counts (#2024) its queue saw.
import { describe, it, expect, vi } from 'vitest';

const handlers = {};
// The queue's summary says how many Clear Queues and batch ends it had seen.
let summary = { added: 1, clears: 3, batches_ended: 5, cancels: 2 };
const invoke = vi.fn((cmd) => Promise.resolve(cmd === 'queue_render_batch' ? summary : undefined));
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
    expect(invoke).toHaveBeenCalledWith('start_queued_render', { handoff: false, clearsSeen: null, endsSeen: null, cancelsSeen: null });
  });

  it("a clip Render While Capturing queues starts with handoff true and its queue's counts", async () => {
    invoke.mockClear();
    initRenderWhileCapturing();
    await handlers.capture_clip_ready({ payload: { take_folder: 'T:/take_a' } });
    await vi.waitFor(() => {
      expect(invoke).toHaveBeenCalledWith('start_queued_render', { handoff: true, clearsSeen: 3, endsSeen: 5, cancelsSeen: 2 });
    });
  });

  // #2024: a queue that left none of its takes Queued names no batches-ended
  // count, and the Start passes that null on, not undefined or 0.
  it('a queue with no batches-ended count starts with endsSeen null', async () => {
    invoke.mockClear();
    summary = { added: 0, clears: 3, batches_ended: null, cancels: 2 };
    await handlers.capture_clip_ready({ payload: { take_folder: 'T:/take_b' } });
    await vi.waitFor(() => {
      expect(invoke).toHaveBeenCalledWith('start_queued_render', { handoff: true, clearsSeen: 3, endsSeen: null, cancelsSeen: 2 });
    });
  });
});
