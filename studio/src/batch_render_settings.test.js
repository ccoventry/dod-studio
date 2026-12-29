import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve()) }));
vi.mock('./ipc_bridge.js', () => ({
  getRenderJobs: vi.fn(async () => []),
  queueRenderBatch: vi.fn(async () => ({ total: 1 })),
  removeRenderJobs: vi.fn(),
  renderFfmpegFound: vi.fn(async () => true),
  startQueuedRender: vi.fn(async () => {}),
}));
vi.mock('./capture_pane.js', () => ({ markClipCaptured: vi.fn(), showCaptureRoomLine: vi.fn() }));
vi.mock('./capture_summary_ui.js', () => ({ renderCaptureSummary: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));

const { listen } = await import('@tauri-apps/api/event');
const { queueRenderBatch } = await import('./ipc_bridge.js');
const { initFinishClips, keepRenderSettings, requestFinishClips } = await import('./finish_clips.js');
const { initRenderWhileCapturing } = await import('./render_while_capturing.js');
const { createBatchRenderSettings } = await import('./batch_render_settings.js');

describe('createBatchRenderSettings', () => {
  const page = { codecs: { codec: 'prores' }, renderFps: 300, maxConcurrent: 2 };
  const make = () => {
    let now = page;
    const batches = createBatchRenderSettings({ read: () => now, canRender: ({ codecs }) => codecs.codec !== 'custom' });
    return { batches, set: (changed) => { now = { ...now, ...changed }; } };
  };

  it('keeps what a video looks like from the batch\'s start, and reads the rest as it is', () => {
    const { batches, set } = make();
    batches.keep('a');
    set({ codecs: { codec: 'h264' }, renderFps: 60, maxConcurrent: 1 });
    expect(batches.of('a', 'obs')).toEqual({ codecs: { codec: 'prores' }, renderFps: 300, maxConcurrent: 1 });
  });

  it('gives each batch its own, and no batch the page\'s', () => {
    const { batches, set } = make();
    batches.keep('a');
    set({ codecs: { codec: 'h264' } });
    batches.keep('b');
    set({ codecs: { codec: 'dnxhr' } });
    const codecOf = (id) => batches.of(id, 'obs').codecs.codec;
    expect([codecOf('a'), codecOf('b'), codecOf(undefined)]).toEqual(['prores', 'h264', 'dnxhr']);
  });

  it('keeps the first settings a clip can render with when the batch started without', () => {
    const { batches, set } = make();
    set({ codecs: { codec: 'custom' } });
    batches.keep('a');
    set({ codecs: { codec: 'h264' } });
    expect(batches.of('a', 'obs').codecs.codec).toBe('h264');
    set({ codecs: { codec: 'dnxhr' } });
    expect(batches.of('a', 'obs').codecs.codec).toBe('h264');
  });

  it('keeps the first clip\'s settings for a batch it did not see start', () => {
    const { batches, set } = make();
    expect(batches.of('a', 'obs').codecs.codec).toBe('prores');
    set({ codecs: { codec: 'h264' } });
    expect(batches.of('a', 'obs').codecs.codec).toBe('prores');
  });
});

describe('a batch whose render settings change while it captures', () => {
  let fields;

  beforeEach(() => {
    queueRenderBatch.mockClear();
    listen.mockClear();
    fields = {
      '#config-finish-clips': 'finish',
      '#config-finish-codec-video': 'render_tab',
      '#render-codec-select': 'prores_422',
      '#render-custom-codec-input': '',
      '#render-fps-input': '300',
      '#render-max-concurrent-input': '2',
    };
    vi.stubGlobal('document', { querySelector: (id) => (id in fields ? { value: fields[id], addEventListener() {} } : null) });
    initFinishClips({ getExportDirs: () => ['E:\\out'] });
    initRenderWhileCapturing();
  });
  afterEach(() => vi.unstubAllGlobals());

  const clipReady = async (sessionId, folder) => {
    const [, onReady] = listen.mock.calls.find(([name]) => name === 'capture_clip_ready');
    onReady({ payload: { session_id: sessionId, take_folder: folder, capture_mode: 'direct_to_video' } });
    await vi.waitFor(() => expect(queueRenderBatch.mock.lastCall?.[0].render_directories).toEqual([folder]));
    return queueRenderBatch.mock.lastCall[0];
  };

  it('renders every clip as it lands with the settings the batch started with', async () => {
    keepRenderSettings('s1');
    expect(await clipReady('s1', 'D:\\s1\\b0')).toMatchObject({ codec: 'prores_422', fps: 300 });
    fields['#render-codec-select'] = 'h264';
    fields['#render-fps-input'] = '60';
    fields['#render-max-concurrent-input'] = '1';
    expect(await clipReady('s1', 'D:\\s1\\b1')).toMatchObject({ codec: 'prores_422', fps: 300, max_concurrent_renders: 1 });
    keepRenderSettings('s2');
    expect(await clipReady('s2', 'D:\\s2\\b0')).toMatchObject({ codec: 'h264', fps: 60 });
  });

  it('finishes its clips at the end with them too', async () => {
    keepRenderSettings('s3');
    fields['#config-finish-codec-video'] = 'h264';
    await requestFinishClips({
      session_id: 's3', outcome: 'complete', blocks: [{ take_folder: 'D:\\s3\\b0', renderable: true }],
    }, 'direct_to_video');
    await vi.waitFor(() => expect(queueRenderBatch).toHaveBeenCalled());
    expect(queueRenderBatch.mock.lastCall[0].codec).toBe('prores_422');
  });
});
