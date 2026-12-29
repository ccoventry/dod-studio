import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve()) }));
vi.mock('./ipc_bridge.js', () => ({
  getRenderJobs: vi.fn(async () => []),
  queueRenderBatch: vi.fn(async () => ({ total: 1 })),
  removeRenderJobs: vi.fn(),
  logFrontendEvent: vi.fn(),
  renderFfmpegFound: vi.fn(async () => true),
  startQueuedRender: vi.fn(async () => {}),
}));
vi.mock('./capture_pane.js', () => ({ markClipCaptured: vi.fn(), showCaptureRoomLine: vi.fn() }));
vi.mock('./capture_summary_ui.js', () => ({ renderCaptureSummary: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));

const { listen } = await import('@tauri-apps/api/event');
const { logFrontendEvent, queueRenderBatch } = await import('./ipc_bridge.js');
const { initFinishClips, keepRenderSettings, requestFinishClips } = await import('./finish_clips.js');
const { showToast } = await import('./toast.js');
const { initRenderWhileCapturing } = await import('./render_while_capturing.js');
const { createBatchRenderSettings } = await import('./batch_render_settings.js');

describe('createBatchRenderSettings', () => {
  const page = { codecs: { codec: 'prores' }, renderFps: 300, maxConcurrent: 2 };
  const make = () => {
    let now = page;
    const log = vi.fn();
    const batches = createBatchRenderSettings({ read: () => now, codecOf: ({ codecs }) => ({ customArgs: '', ...codecs }), log });
    return { batches, log, set: (changed) => { now = { ...now, ...changed }; } };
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

  describe('when its renders fail', () => {
    const row = (status, codec = 'h264_nvenc', more = {}) => ({ take_key: 'a/b0', stream: 'all', status, codec_id: codec, custom_codec_args: '', ...more });
    /** Batch `a` started with NVENC, its first clip handed over, `rows` come of it, and the page's codec changed since. */
    const changedAfter = (...rows) => {
      const made = make();
      made.set({ codecs: { codec: 'h264_nvenc' } });
      made.batches.keep('a');
      made.batches.of('a', 'obs');
      rows.forEach((list) => made.batches.onJobs(list));
      made.set({ codecs: { codec: 'h264' } });
      return { ...made, next: () => made.batches.of('a', 'obs').codecs.codec };
    };

    it('takes the changed codec, says so in the activity log, and keeps it once one has finished', () => {
      const { batches, log, set, next } = changedAfter([row('Error')]);
      expect(next()).toBe('h264');
      expect(log.mock.calls).toEqual([[expect.stringMatching(/^Batch a: .*h264_nvenc failed.* render with h264,/)]]);
      batches.onJobs([row('Error'), row('Finished', 'h264')]);
      set({ codecs: { codec: 'dnxhr' } });
      expect(next()).toBe('h264');
    });

    it('takes a changed codec again when that one fails too', () => {
      const { batches, set, next } = changedAfter([row('Error')]);
      next();
      batches.onJobs([row('Error'), row('Error', 'h264')]);
      set({ codecs: { codec: 'dnxhr' } });
      expect(next()).toBe('dnxhr');
    });

    it('stays with its own once one has finished, its row since cleared', () => {
      const { log, next } = changedAfter([row('Finished')], [row('Error')]);
      expect(next()).toBe('h264_nvenc');
      expect(log).not.toHaveBeenCalled();
    });

    it('stays with its own while another of its renders may still finish', () => {
      const { batches, next } = changedAfter([row('Error'), row('Rendering')]);
      expect(next()).toBe('h264_nvenc');
      batches.onJobs([row('Error'), row('Error')]);
      expect(next()).toBe('h264');
    });

    it('is not held to a codec that failed by its HUD video, a row retried in another codec or another batch', () => {
      expect(changedAfter([row('Error'), row('Finished', 'h264_nvenc', { stream: 'HUD ONLY' })]).next()).toBe('h264');
      expect(changedAfter([row('Error')], [row('Finished', 'dnxhr')]).next()).toBe('h264');
      expect(changedAfter([row('Error'), row('Finished', 'h264_nvenc', { take_key: 'ab/b0' })]).next()).toBe('h264');
    });

    it('tells the Custom codec\'s arguments apart', () => {
      const { batches, set } = make();
      const custom = (customArgs) => set({ codecs: { codec: 'custom', customArgs } });
      custom('-c:v h26');
      batches.keep('a');
      batches.of('a', 'obs');
      batches.onJobs([row('Error', 'custom', { custom_codec_args: '-c:v h26' })]);
      custom('-c:v h264');
      expect(batches.of('a', 'obs').codecs.customArgs).toBe('-c:v h264');
      // Nothing to put it right with: its own are used, and fail as rows to retry.
      batches.onJobs([row('Error', 'custom', { custom_codec_args: '-c:v h264' })]);
      custom('');
      expect(batches.of('a', 'obs').codecs.customArgs).toBe('-c:v h264');
    });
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

  it('renders the next clips with a codec put right once the first one\'s render failed', async () => {
    keepRenderSettings('s4');
    await clipReady('s4', 'D:\\s4\\b0');
    const list = (rows) => listen.mock.calls.filter(([name]) => name === 'render_jobs_snapshot').forEach(([, heard]) => heard({ payload: rows }));
    const row = { id: '1', take_key: 's4/b0', take_folder: 'D:\\s4\\b0', stream: 'all', codec_id: 'prores_422', custom_codec_args: '' };
    list([{ ...row, status: 'Error' }]);
    fields['#render-codec-select'] = 'h264';
    expect(await clipReady('s4', 'D:\\s4\\b1')).toMatchObject({ codec: 'h264' });
    expect(logFrontendEvent).toHaveBeenCalledWith(expect.stringContaining('Batch s4'));
  });

  it('does not keep custom arguments that are half typed as a clip lands', async () => {
    const box = { value: '', on: {}, addEventListener(name, heard) { this.on[name] = heard; } };
    const { querySelector } = document;
    vi.stubGlobal('document', { activeElement: box, querySelector: (id) => (id === '#render-custom-codec-input' ? box : querySelector(id)) });
    fields['#render-codec-select'] = 'custom';
    initFinishClips({ getExportDirs: () => ['E:\\out'] });
    keepRenderSettings('s5');
    box.value = '-c:v libx264 -crf 2';
    box.on.input();
    const [, onReady] = listen.mock.calls.find(([name]) => name === 'capture_clip_ready');
    onReady({ payload: { session_id: 's5', take_folder: 'D:\\s5\\b0', capture_mode: 'direct_to_video' } });
    await vi.waitFor(() => expect(showToast).toHaveBeenCalled());
    expect(queueRenderBatch).not.toHaveBeenCalled();
    box.value = '-c:v libx264 -crf 23';
    box.on.change();
    expect(await clipReady('s5', 'D:\\s5\\b1')).toMatchObject({ codec: 'custom', custom_codec_args: '-c:v libx264 -crf 23' });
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
