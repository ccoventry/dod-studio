import { describe, it, expect, vi, beforeEach } from 'vitest';
import { createVegasNewScriptNotice } from './vegas_new_script_notice.js';
import { STRINGS } from './strings.js';

const row = (id, installed, oldCopies = []) => ({ id, file_name: `[DoD Studio] ${id}.cs`, installed, old_copies: oldCopies });

/** A localStorage stand-in: getItem / setItem over a Map. */
function fakeStorage(initial = {}) {
  const items = new Map(Object.entries(initial));
  return {
    getItem: (k) => (items.has(k) ? items.get(k) : null),
    setItem: (k, v) => { items.set(k, String(v)); },
  };
}

const KEY = 'dodstudio.vegasScripts.knownIds';
const S = STRINGS.VEGAS_SCRIPTS;

let toast;
let openWindow;
beforeEach(() => {
  toast = vi.fn();
  openWindow = vi.fn();
});

const make = (storage) => createVegasNewScriptNotice({ storage, toast, openWindow });

describe('the new VEGAS script notice (#2310)', () => {
  it("toasts once, sticky, naming the new script, for someone with Studio's scripts", () => {
    const notice = make(fakeStorage());
    const rows = [row('nameplates', 'current'), row('relink_clips', 'current'), row('kill_markers', 'missing')];
    notice.pointOut(rows);
    expect(toast).toHaveBeenCalledTimes(1);
    const [text, type, , options] = toast.mock.calls[0];
    expect(text).toBe("This update adds a VEGAS script you don't have yet: Kill Markers.");
    expect(type).toBe('info');
    expect(options.sticky).toBe(true);
    expect(options.action.label).toBe('Show scripts');
    notice.pointOut(rows);
    expect(toast).toHaveBeenCalledTimes(1);
  });

  it('names a script with no title in the strings catalogue by its file', () => {
    make(fakeStorage()).pointOut([row('nameplates', 'current'), row('untitled', 'missing')]);
    expect(toast.mock.calls[0][0]).toBe("This update adds a VEGAS script you don't have yet: [DoD Studio] untitled.cs.");
  });

  it("its button opens the window with the new scripts' ids", () => {
    make(fakeStorage()).pointOut([row('nameplates', 'current'), row('a', 'missing'), row('b', 'missing')]);
    toast.mock.calls[0][3].action.onClick();
    expect(openWindow).toHaveBeenCalledWith(['a', 'b']);
  });

  it('names several new scripts in one toast, by their titles', () => {
    expect(S.newScriptsNotice(['Kill Markers', 'Check My Movie', 'Fill Custom Bins']))
      .toBe("This update adds 3 VEGAS scripts you don't have yet: Kill Markers, Check My Movie and Fill Custom Bins.");
    expect(S.newScriptsNotice(['Kill Markers', 'Check My Movie']))
      .toBe("This update adds 2 VEGAS scripts you don't have yet: Kill Markers and Check My Movie.");
    expect(S.newScriptsNotice(['Kill Markers']))
      .toBe("This update adds a VEGAS script you don't have yet: Kill Markers.");
  });

  it('uses the title from the strings catalogue when it has one', () => {
    make(fakeStorage({ [KEY]: '["nameplates"]' })).pointOut([row('nameplates', 'current'), row('relink_clips', 'missing')]);
    expect(toast.mock.calls[0][0]).toBe("This update adds a VEGAS script you don't have yet: Relink Clips.");
  });

  it('says nothing about the two older scripts when nothing is stored yet', () => {
    make(fakeStorage()).pointOut([row('nameplates', 'current'), row('relink_clips', 'missing')]);
    expect(toast).not.toHaveBeenCalled();
  });

  it("says nothing to someone with none of Studio's scripts, and later scripts aren't new to them", () => {
    const storage = fakeStorage();
    make(storage).pointOut([row('nameplates', 'missing'), row('kill_markers', 'missing')]);
    expect(toast).not.toHaveBeenCalled();
    expect(JSON.parse(storage.getItem(KEY))).toEqual(['nameplates', 'relink_clips', 'kill_markers']);
  });

  it('a script listed in the window is not pointed out after it', () => {
    const storage = fakeStorage();
    const rows = [row('nameplates', 'current'), row('kill_markers', 'missing')];
    make(storage).rememberAll(rows);
    make(storage).pointOut(rows);
    expect(toast).not.toHaveBeenCalled();
  });

  it('points a new script out once more when storage cannot be written, rather than failing', () => {
    const storage = { getItem: () => null, setItem: () => { throw new Error('quota'); } };
    const rows = [row('nameplates', 'current'), row('kill_markers', 'missing')];
    const notice = make(storage);
    notice.pointOut(rows);
    notice.pointOut(rows);
    expect(toast).toHaveBeenCalledTimes(2);
  });

  it('falls back to the older scripts when the stored list is not a list', () => {
    make(fakeStorage({ [KEY]: '{not json' })).pointOut([row('nameplates', 'current'), row('relink_clips', 'missing')]);
    expect(toast).not.toHaveBeenCalled();
  });
});
