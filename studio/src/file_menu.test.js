import { describe, it, expect, vi } from 'vitest';
import { fileMenuItems, markFile } from './file_menu.js';

const labels = (path) => fileMenuItems(path, {}).filter(Boolean).map((item) => item.label);

describe('fileMenuItems', () => {
  it('plays a video, and only that', () => {
    ['MOV', 'mp4', 'avi', 'mkv', 'm4v'].forEach((type) => expect(labels(`D:\\out\\clip.${type}`)).toEqual(['Play', 'Show in folder', 'Copy Path']));
    expect(fileMenuItems('D:\\out\\clip.mov', {})[0].title).toMatch(/ProRes file may not play smoothly/);
    expect(labels('D:\\out\\dod_anzio.bmp')).toEqual(['Show in folder', 'Copy Path']);
    expect(labels('D:\\captures\\take0001')).toEqual(['Show in folder', 'Copy Path']);
  });
  it('is about the path it was made for', () => {
    const act = { play: vi.fn(), reveal: vi.fn(), copy: vi.fn() };
    fileMenuItems('D:\\out\\clip.mp4', act).forEach((item) => item.onSelect());
    expect(Object.values(act).map((f) => f.mock.calls)).toEqual([[['D:\\out\\clip.mp4']], [['D:\\out\\clip.mp4']], [['D:\\out\\clip.mp4']]]);
  });
});

describe('markFile', () => {
  it('unmarks what no longer names a file', () => {
    const node = { dataset: {}, removeAttribute() { delete node.tabIndex; } };
    markFile(node, 'D:\\a.bmp', { isTabStop: true });
    expect(node).toMatchObject({ dataset: { filePath: 'D:\\a.bmp' }, tabIndex: 0 });
    markFile(node, '', { isTabStop: true });
    expect(node.dataset).toEqual({});
    expect(node.tabIndex).toBeUndefined();
  });
});
