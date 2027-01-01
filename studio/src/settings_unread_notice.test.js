import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

const ipc = vi.hoisted(() => ({ unreadSettingsPaths: vi.fn(), takeSettingsResetNotice: vi.fn(async () => false) }));
vi.mock('./ipc_bridge.js', () => ipc);
const toast = vi.hoisted(() => ({ showToast: vi.fn() }));
vi.mock('./toast.js', () => toast);

import { settingName, startUnreadSettingsNotice, unreadSettingsLine } from './settings_unread_notice.js';

describe('the toast for settings kept unread (#1623)', () => {
  it('names a setting from its path in the file', () => {
    expect(settingName('/some_unmapped_key')).toBe('some unmapped key');
    expect(settingName('/players/crosshair_fallback')).toBe('players crosshair fallback');
  });

  it('uses the label of the control for a setting that has one, and unescapes a key', () => {
    expect(settingName('/render_codec')).toBe('Render codec');
    expect(settingName('/pick_folders/config~1x~0y')).toBe('pick folders config/x~y');
  });

  it('says nothing when every value was read', () => {
    expect(unreadSettingsLine([])).toBeNull();
    expect(unreadSettingsLine(undefined)).toBeNull();
  });

  it('names the settings, the first three and a count of the rest', () => {
    expect(unreadSettingsLine(['/render_codec'])).toContain('Render codec');
    const many = unreadSettingsLine(['/a', '/b', '/c', '/d', '/e']);
    expect(many).toContain('a, b, c and 2 more');
    expect(many).not.toContain('d,');
  });
});

describe('the toast shows once per set of unread settings (#1706)', () => {
  /** One start of Studio with these settings unread: the toasts it shows. */
  async function start(paths) {
    toast.showToast.mockClear();
    ipc.unreadSettingsPaths.mockResolvedValueOnce(paths);
    startUnreadSettingsNotice();
    await new Promise((resolve) => { setTimeout(resolve, 0); });
    return toast.showToast.mock.calls.map(([text]) => text);
  }

  beforeEach(() => {
    const kept = new Map();
    vi.stubGlobal('localStorage', {
      getItem: (key) => kept.get(key) ?? null,
      setItem: (key, value) => { kept.set(key, String(value)); },
    });
  });
  afterEach(() => { vi.unstubAllGlobals(); });

  it('is quiet at the next start with the same settings, in any order', async () => {
    expect(await start(['/render_codec', '/update_channel'])).toEqual([unreadSettingsLine(['/render_codec', '/update_channel'])]);
    expect(await start(['/render_codec', '/update_channel'])).toEqual([]);
    expect(await start(['/update_channel', '/render_codec'])).toEqual([]);
  });

  it('shows again when the set changes, by one more or one fewer', async () => {
    await start(['/render_codec']);
    expect(await start(['/render_codec', '/update_channel'])).toHaveLength(1);
    expect(await start(['/render_codec'])).toHaveLength(1);
  });

  it('shows again for a setting that was fine in between, and never for none', async () => {
    await start(['/render_codec']);
    expect(await start([])).toEqual([]);
    expect(await start(['/render_codec'])).toHaveLength(1);
  });

  it('a start that could not ask keeps the set it remembered', async () => {
    await start(['/render_codec']);
    expect(await start(null)).toEqual([]);
    expect(await start(['/render_codec'])).toEqual([]);
  });

  it('still shows when nothing can be stored', async () => {
    const refuse = () => { throw new Error('denied'); };
    vi.stubGlobal('localStorage', { getItem: refuse, setItem: refuse });
    expect(await start(['/render_codec'])).toHaveLength(1);
    expect(await start(['/render_codec'])).toHaveLength(1);
  });
});
