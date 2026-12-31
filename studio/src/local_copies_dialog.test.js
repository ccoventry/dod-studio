import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn() }));
vi.mock('./dialog_focus.js', async (original) => ({ ...(await original()), takeDialogFocus: vi.fn(), returnDialogFocus: vi.fn() }));

const { roomLine, progressText, askLocalCopies, ANSWER } = await import('./local_copies_dialog.js');
const { STRINGS } = await import('./strings.js');

const S = STRINGS.LOCAL_COPIES;
const MB = 1024 ** 2;
const GB = 1024 ** 3;
const room = (more = {}) => ({
  exists: true, on_google_drive: false, free_bytes: 10 * GB, needed_bytes: 240 * MB, headroom_bytes: GB, ...more,
});
const line = (more) => roomLine({ folder: 'C:\\Games\\dod', room: room(more) });

describe('the line under the folder the copies go to', () => {
  it('says what the copies need and what the drive has', () => {
    expect(line()).toEqual({ text: '240.0 MB to copy, 10.00 GB free.', canCopy: true, warn: false });
  });

  it('refuses a drive the copies would leave less than the spare space on', () => {
    const free = GB + 240 * MB;
    expect(line({ free_bytes: free }).canCopy).toBe(true);
    const short = line({ free_bytes: free - 1 });
    expect(short).toMatchObject({ canCopy: false, warn: true });
    expect(short.text).toContain('Not enough space');
    expect(short.text).toContain('(Studio leaves 1.00 GB spare)');
  });

  it('refuses a folder that is gone, on Google Drive itself, or not picked', () => {
    expect(line({ exists: false })).toEqual({ text: S.FOLDER_GONE, canCopy: false, warn: true });
    expect(line({ on_google_drive: true })).toEqual({ text: S.FOLDER_ON_DRIVE, canCopy: false, warn: true });
    expect(roomLine({ folder: '', room: null })).toEqual({ text: S.PICK_A_FOLDER, canCopy: false, warn: true });
  });

  it('waits for the look at the folder, and lets the copy try when the space is unknown', () => {
    expect(roomLine({ folder: 'C:\\a', room: null, checking: true }).canCopy).toBe(false);
    expect(roomLine({ folder: 'C:\\a', room: null }).canCopy).toBe(true);
    expect(line({ free_bytes: null })).toEqual({ text: '240.0 MB to copy.', canCopy: true, warn: false });
  });

  it('says so when the folder has the demos already', () => {
    expect(line({ needed_bytes: 0, free_bytes: 0 })).toEqual({ text: S.NOTHING_TO_COPY, canCopy: true, warn: false });
  });
});

describe('the progress line', () => {
  const at = (more = {}) => progressText({
    step: 'copying', file: 'carp.dem', demo: 2, demos: 3, done_bytes: 120 * MB, total_bytes: 240 * MB, ...more,
  });

  it('names the demo, its place among several, and the bytes', () => {
    expect(at()).toBe('carp.dem (2 of 3): 120.0 MB of 240.0 MB');
    expect(at({ demo: 1, demos: 1 })).toBe('carp.dem: 120.0 MB of 240.0 MB');
  });

  it('says when it compares a file that is there', () => {
    expect(at({ step: 'comparing' })).toBe('Checking the carp.dem that is already there: 120.0 MB of 240.0 MB');
  });
});

describe('Esc on the question', () => {
  // A page just big enough for the window: elements that hold children and
  // listeners, a body, and a window that takes key listeners.
  function fakeElement(tag) {
    const el = {
      tag, className: '', children: [], textContent: '', style: {}, removed: false,
      append(...kids) { el.children.push(...kids); },
      remove() { el.removed = true; },
      setAttribute() {},
      addEventListener() {},
      focus() {},
      isConnected: true,
      getClientRects: () => [{}],
      compareDocumentPosition: () => 2, // the other window comes before it in the page
    };
    return el;
  }
  let keys;
  let windows; // the app's `.modal` windows
  beforeEach(() => {
    keys = [];
    windows = [];
    vi.stubGlobal('document', { createElement: fakeElement, body: fakeElement('body'), querySelectorAll: () => windows });
    vi.stubGlobal('window', {
      addEventListener: (t, fn) => keys.push(fn),
      removeEventListener: (t, fn) => { keys = keys.filter((f) => f !== fn); },
    });
  });
  afterEach(() => vi.unstubAllGlobals());

  const esc = () => ({ key: 'Escape', stopImmediatePropagation: vi.fn() });
  const ask = () => askLocalCopies({
    demos: [{ path: 'G:\\My Drive\\a.dem', bytes: MB }],
    folder: 'C:\\Games\\dod',
    roomOf: async () => null,
    pickFolder: async () => null,
  });

  it('a held Esc\'s repeat leaves it open: the first press closed a box above it', async () => {
    const q = ask();
    let answered = false;
    q.then(() => { answered = true; });
    keys[0]({ key: 'Escape', repeat: true });
    await Promise.resolve();
    expect(answered).toBe(false);
    expect(document.body.children[0].removed).toBe(false);
    keys[0](esc());
    expect(await q).toEqual({ answer: ANSWER.CANCEL, folder: 'C:\\Games\\dod' });
    expect(keys).toHaveLength(0);
  });

  it('answers Cancel with another window open beneath it, which keeps no key of it (part of #2273)', async () => {
    const q = ask();
    windows = [{ isConnected: true, getClientRects: () => [{}], compareDocumentPosition: () => 4 }];
    const press = esc();
    keys[0](press);
    expect((await q).answer).toBe(ANSWER.CANCEL);
    expect(press.stopImmediatePropagation).toHaveBeenCalled();
  });
});
