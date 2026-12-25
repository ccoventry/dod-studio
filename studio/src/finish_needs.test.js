import { describe, it, expect } from 'vitest';
import { finishNeeds } from './finish_needs.js';

describe('finishNeeds', () => {
  const set = { codec: 'prores_422', exportDirs: ['E:\\out'], ffmpegFound: true };

  it('is null once FFmpeg and an export folder are there', () => {
    expect(finishNeeds(set)).toBeNull();
  });

  it('names each one missing', () => {
    expect(finishNeeds({ ...set, ffmpegFound: false })).toEqual({ ffmpeg: true, folder: false });
    expect(finishNeeds({ ...set, exportDirs: [] })).toEqual({ ffmpeg: false, folder: true });
    expect(finishNeeds({ ...set, exportDirs: [''], ffmpegFound: false })).toEqual({ ffmpeg: true, folder: true });
    expect(finishNeeds({ ...set, exportDirs: undefined }).folder).toBe(true);
  });

  it('needs no FFmpeg to keep an OBS clip as captured, which is a copy', () => {
    expect(finishNeeds({ ...set, codec: 'source_copy', ffmpegFound: false })).toBeNull();
    expect(finishNeeds({ ...set, codec: 'source_copy', ffmpegFound: false, exportDirs: [] })).toEqual({ ffmpeg: false, folder: true });
  });
});
