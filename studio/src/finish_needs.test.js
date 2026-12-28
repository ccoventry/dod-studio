import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ renderFfmpegFound: vi.fn() }));

const { renderFfmpegFound } = await import('./ipc_bridge.js');
const { finishNeeds, finishNeedsSetting, lookForFfmpeg, ffmpegLastFound } = await import('./finish_needs.js');

describe('finishNeeds', () => {
  const set = { codec: 'prores_422', exportDirs: ['E:\\out'], ffmpegFound: true };

  it('is null once FFmpeg and an export folder are there', () => {
    expect(finishNeeds(set)).toBeNull();
  });

  it('names each one missing', () => {
    expect(finishNeeds({ ...set, ffmpegFound: false })).toEqual({ ffmpeg: true, folder: false, copy: false });
    expect(finishNeeds({ ...set, exportDirs: [] })).toEqual({ ffmpeg: false, folder: true, copy: false });
    expect(finishNeeds({ ...set, exportDirs: [''], ffmpegFound: false })).toEqual({ ffmpeg: true, folder: true, copy: false });
    expect(finishNeeds({ ...set, exportDirs: undefined }).folder).toBe(true);
  });

  it('needs no FFmpeg to keep an OBS clip as captured, which is a copy', () => {
    const copy = { ...set, codec: 'source_copy', ffmpegFound: false };
    expect(finishNeeds(copy)).toBeNull();
    expect(finishNeeds({ ...copy, exportDirs: [] })).toEqual({ ffmpeg: false, folder: true, copy: true });
  });
});

describe('finishNeeds for clips recorded finished (#1863)', () => {
  it('needs FFmpeg to add their sound, though nothing is encoded', () => {
    const finished = { codec: 'source_copy', addsSound: true, exportDirs: ['E:\\out'] };
    expect(finishNeeds({ ...finished, ffmpegFound: true })).toBeNull();
    expect(finishNeeds({ ...finished, ffmpegFound: false })).toEqual({ ffmpeg: true, folder: false, copy: false });
  });
});

describe('finishNeedsSetting', () => {
  it('is the FFmpeg field first, then the export folder', () => {
    expect(finishNeedsSetting({ ffmpeg: true, folder: true }).field).toBe('#ffmpeg-override-path-input');
    expect(finishNeedsSetting({ ffmpeg: false, folder: true }).field).toBe('#render-export-dir-input');
  });
});

describe('lookForFfmpeg', () => {
  let typed;
  beforeEach(() => {
    typed = '';
    vi.stubGlobal('document', { querySelector: () => ({ value: typed }) });
  });
  afterEach(() => vi.unstubAllGlobals());

  it('asks about the override path, null when there is none', async () => {
    renderFfmpegFound.mockResolvedValue(true);
    await lookForFfmpeg();
    expect(renderFfmpegFound).toHaveBeenLastCalledWith(null);
    typed = ' C:/ffmpeg.exe ';
    await lookForFfmpeg();
    expect(renderFfmpegFound).toHaveBeenLastCalledWith('C:/ffmpeg.exe');
  });

  it('remembers the newest look, not the one that answered last', async () => {
    let answerOld;
    renderFfmpegFound.mockReturnValueOnce(new Promise((resolve) => { answerOld = resolve; }));
    const old = lookForFfmpeg();
    renderFfmpegFound.mockResolvedValueOnce(true);
    expect(await lookForFfmpeg()).toBe(true);
    answerOld(false);
    expect(await old).toBe(false);
    expect(ffmpegLastFound()).toBe(true);
    renderFfmpegFound.mockResolvedValueOnce(false);
    await lookForFfmpeg();
    expect(ffmpegLastFound()).toBe(false);
  });
});
