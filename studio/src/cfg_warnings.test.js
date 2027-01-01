import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ scanGameConfigs: vi.fn() }));

import { scanGameConfigs } from './ipc_bridge.js';
import { batchSeeks, describeSource, refreshCfgWarnings, separateHudOn } from './cfg_warnings.js';
import { STRINGS } from './strings.js';

// No DOM in these tests: just enough of one for the banners to land in.
let elements;
beforeEach(() => {
  elements = {};
  globalThis.document = {
    querySelector: (sel) => (elements[sel] ??= { hidden: true, innerHTML: '', style: {} }),
  };
});

const initBanner = () => elements['#init-commands-warning-banner'].innerHTML;

describe('Initial Commands that exec a file', () => {
  it("names the exec'd file as where a conflicting value comes from", async () => {
    scanGameConfigs.mockResolvedValue({
      conflicts: [{
        cvar: 'hud_deathnotice_time',
        values: [
          { value: '6', kind: 'config', file: 'config.cfg', line: 3 },
          { value: '12', kind: 'exec', file: 'wsod.cfg', line: 1 },
          { value: '4', kind: 'initial' },
        ],
        effective: { value: '4', kind: 'initial' },
        scheduled: false,
      }],
    });
    await refreshCfgWarnings('C:/Games/Half-Life/hl.exe', ['exec wsod.cfg', 'hud_deathnotice_time 4']);

    expect(initBanner()).toContain(STRINGS.CFG.sourceExec('wsod.cfg', 1));
  });

  it("lists an exec whose file the game won't find", async () => {
    scanGameConfigs.mockResolvedValue({ missingExec: ['exec nope.cfg'] });
    await refreshCfgWarnings('C:/Games/Half-Life/hl.exe', ['exec nope.cfg']);

    expect(initBanner()).toContain(STRINGS.CFG.MISSING_EXEC_TITLE);
    expect(initBanner()).toContain('exec nope.cfg');
  });

  it("says why the demo filter applies when a batch in this game can't seek", async () => {
    scanGameConfigs.mockResolvedValue({
      filteredInit: [{ command: 'exec wsod.cfg', rule: 'lineContains', pattern: 'exec' }],
      filterApplies: true,
    });
    await refreshCfgWarnings('C:/Games/Half-Life/hl.exe', ['exec wsod.cfg']);

    expect(initBanner()).toContain(STRINGS.CFG.FILTERED_TITLE);
    expect(initBanner()).toContain('patched copies of your demos');
  });

  it('knows from the scan whether a batch in this game seeks', async () => {
    scanGameConfigs.mockResolvedValue({ filterApplies: true });
    await refreshCfgWarnings('C:/Games/Half-Life/hl.exe');
    expect(batchSeeks()).toBe(false);

    scanGameConfigs.mockResolvedValue({ filterApplies: false });
    await refreshCfgWarnings('C:/Games/Half-Life/hl.exe');
    expect(batchSeeks()).toBe(true);

    // No game chosen: nothing says it can't.
    await refreshCfgWarnings('');
    expect(batchSeeks()).toBe(true);
  });
});

describe('Launch Preview', () => {
  it("says a preview doesn't run Initial or Scheduled Commands", () => {
    expect(STRINGS.HIGHLIGHTS.LAUNCH_PREVIEW_TITLE).toContain("Initial and Scheduled Commands don't run");
    expect(STRINGS.CAPTURE_CONFIG.INIT_COMMANDS_INFO_TITLE).toContain("Launch Preview and Launch Game don't");
  });
});

// Config text and typed commands go into the banners as text (#2202).
describe('config text in the banners', () => {
  const MARKUP = '<b>x</b>&y';
  const SHOWN = '&lt;b&gt;x&lt;/b&gt;&amp;y';
  const schedBanner = () => elements['#scheduled-commands-warning-banner'].innerHTML;

  it.each([
    ['a conflicting value', { conflicts: [{ cvar: 'fps_max', values: [{ value: MARKUP, kind: 'config', file: 'a.cfg', line: 1 }, { value: '100', kind: 'initial' }], effective: { value: '100', kind: 'initial' }, scheduled: false }] }],
    ['a config file name', { conflicts: [{ cvar: 'fps_max', values: [{ value: '99', kind: 'config', file: MARKUP, line: 1 }, { value: '100', kind: 'initial' }], effective: { value: '100', kind: 'initial' }, scheduled: false }] }],
    ['a fatal value', { fatalCvars: [{ cvar: 'cl_lw', value: MARKUP, required: '1', file: 'config.cfg', line: 2 }] }],
    ['a banned command', { bannedInit: [{ command: `host_framerate ${MARKUP}` }] }],
    ['a command too long', { tooLongInit: [`echo ${MARKUP}`] }],
    ['an unseen cvar value', { unseen: [{ cvar: 'mirv_fov', value: MARKUP, file: 'movie.cfg', line: 4 }] }],
    ['an unseen cvar file', { unseen: [{ cvar: 'mirv_fov', value: '105', file: MARKUP, line: 4 }] }],
    ['an unseen cvar name', { unseen: [{ cvar: MARKUP, value: '1', file: 'movie.cfg', line: 4 }] }],
    ['a no-op command', { noopInit: [{ command: `mirv_movie_filename ${MARKUP}`, cvar: 'mirv_movie_filename', source: 'Initial Commands' }] }],
  ])('shows %s under Initial Commands as text', async (_, report) => {
    scanGameConfigs.mockResolvedValue(report);
    await refreshCfgWarnings('C:/Games/Half-Life/hl.exe', []);

    expect(initBanner()).toContain(SHOWN);
    expect(initBanner()).not.toContain('<b>');
  });

  it.each([
    ['a banned command', { bannedScheduled: [{ command: `dem_speed ${MARKUP}` }] }],
    ['a hazard command', { custom: [{ kind: 'hazard', command: `fps_max ${MARKUP}` }] }],
    ['an asymmetric value', { asymmetric: [{ cvar: 'fps_max', baseline: { value: '100', kind: 'initial' }, after: { value: MARKUP, kind: 'after', offsetSeconds: 1 } }] }],
  ])('shows %s under Scheduled Commands as text', async (_, report) => {
    scanGameConfigs.mockResolvedValue(report);
    await refreshCfgWarnings('C:/Games/Half-Life/hl.exe', []);

    expect(schedBanner()).toContain(SHOWN);
    expect(schedBanner()).not.toContain('<b>');
  });
});

// One typed line can run several commands; each row names its own (#2233).
describe('a line of several commands', () => {
  const schedBanner = () => elements['#scheduled-commands-warning-banner'].innerHTML;

  it("gives a refused command after a ; its own reason, not the first command's", async () => {
    const line = 'r_decals 64; host_framerate 1';
    scanGameConfigs.mockResolvedValue({ bannedInit: [{ cvar: 'host_framerate', command: line }] });
    await refreshCfgWarnings('C:/Games/Half-Life/hl.exe', [line]);

    expect(initBanner()).toContain(STRINGS.CFG.bannedRowDetailed(line, STRINGS.CFG.BANNED_REASONS.host_framerate));
  });

  it('gives each refused command of one line its own reason', async () => {
    const line = 'host_framerate 1; dem_speed 2';
    scanGameConfigs.mockResolvedValue({
      bannedScheduled: [
        { cvar: 'host_framerate', command: line },
        { cvar: 'dem_speed', command: line },
      ],
    });
    await refreshCfgWarnings('C:/Games/Half-Life/hl.exe', [], [line]);

    expect(schedBanner()).toContain(STRINGS.CFG.bannedRowDetailed(line, STRINGS.CFG.BANNED_REASONS.host_framerate));
    expect(schedBanner()).toContain(STRINGS.CFG.bannedRowDetailed(line, STRINGS.CFG.BANNED_REASONS.dem_speed));
  });

  it('still shows a hazard that shares its line with a refused command', async () => {
    const line = 'host_framerate 1; fps_max 60';
    scanGameConfigs.mockResolvedValue({
      bannedScheduled: [{ cvar: 'host_framerate', command: line }],
      custom: [
        { kind: 'hazard', cvar: 'host_framerate', command: line },
        { kind: 'hazard', cvar: 'fps_max', command: line },
      ],
    });
    await refreshCfgWarnings('C:/Games/Half-Life/hl.exe', [], [line]);

    expect(schedBanner()).toContain(STRINGS.CFG.HAZARD_TITLE);
    expect(schedBanner().split(STRINGS.CFG.hazardRow(line)).length - 1).toBe(1);
  });
});

describe("Studio's own sound export value", () => {
  it('names where the value comes from instead of an unknown setting (#2300)', () => {
    const text = describeSource({ value: '1', kind: 'app' }, 'mirv_movie_export_sound');
    expect(text).toBe(STRINGS.CFG.sourceApp(STRINGS.CFG.SETTING_FOR_CVAR.mirv_movie_export_sound));
    expect(text).not.toContain(STRINGS.CFG.UNKNOWN_SETTING);
  });
});

describe('separateHudOn', () => {
  it('follows the latest report, and is off when it says nothing', async () => {
    scanGameConfigs.mockResolvedValue({ separateHud: true });
    await refreshCfgWarnings('C:/Games/Half-Life/hl.exe', ['mirv_movie_separate_hud 1']);
    expect(separateHudOn()).toBe(true);

    scanGameConfigs.mockResolvedValue({});
    await refreshCfgWarnings('C:/Games/Half-Life/hl.exe', []);
    expect(separateHudOn()).toBe(false);
  });
});
