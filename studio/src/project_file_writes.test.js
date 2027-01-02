// The saves of one project file wait in line, and another file's never do.

import { describe, it, expect } from 'vitest';
import { inFileTurn, isOwnText, isSavingProject, noteOwnWrite, savesAsked, savesEnded } from './project_file_writes.js';

describe('inFileTurn', () => {
  it("runs one file's work in the order asked, past a failed one", async () => {
    const path = 'D:/p/in_line.dodstudio';
    const ran = [];
    let release;
    const first = inFileTurn(path, () => new Promise((_, reject) => { release = () => reject(new Error('no disk')); }));
    const second = inFileTurn('d:\\P\\in_line.dodstudio', async () => { ran.push('second'); return 2; });
    await inFileTurn('D:/p/another.dodstudio', async () => { ran.push('another file'); });
    expect(ran).toEqual(['another file']);
    release();
    await expect(first).rejects.toThrow('no disk');
    expect(await second).toBe(2);
    expect(ran).toEqual(['another file', 'second']);
    expect(savesAsked(path)).toBe(2);
    await savesEnded(path);
  });
});

describe('isSavingProject', () => {
  it('holds while any file is being written, and not after, a failed save included', async () => {
    expect(isSavingProject()).toBe(false);
    let fail;
    const slow = inFileTurn('D:/p/slow.dodstudio', () => new Promise((_, reject) => { fail = () => reject(new Error('no disk')); }));
    await inFileTurn('D:/p/quick.dodstudio', async () => {});
    expect(isSavingProject()).toBe(true);
    fail();
    await expect(slow).rejects.toThrow('no disk');
    await savesEnded('D:/p/slow.dodstudio');
    expect(isSavingProject()).toBe(false);
  });
});

describe('isOwnText', () => {
  it('follows this window\'s own writes, and ends where they go round', () => {
    const path = 'D:/p/chain.dodstudio';
    noteOwnWrite(path, 'a', 'b');
    noteOwnWrite(path, 'b', 'c');
    expect(isOwnText(path, 'a', 'c')).toBe(true);
    expect(isOwnText('d:\\P\\chain.dodstudio', 'a', 'c')).toBe(true);
    expect(isOwnText(path, 'c', 'a')).toBe(false);
    expect(isOwnText('D:/p/another.dodstudio', 'a', 'b')).toBe(false);
    noteOwnWrite(path, 'c', 'a');
    expect(isOwnText(path, 'a', 'outside')).toBe(false);
  });
});
