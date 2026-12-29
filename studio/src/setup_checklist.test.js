import { describe, it, expect, vi } from 'vitest';
import {
  setupChecklist,
  shouldOpenSetupAtLaunch,
  stepIndex,
  formatBytes,
  defaultDemoFolder,
  engineBuild,
  isSteamPlayInstall,
  usesPlayFolder,
  wrongExeName,
  EXE_NAMES,
  sameDriveFolders,
  folderDrives,
  folderSpaces,
  SETUP_STEPS,
  folderDrive,
} from './setup_checklist.js';

const complete = {
  hlPath: 'D:\\Games\\Half-Life - Movies\\hl.exe',
  hlState: 'ok',
  hlaePath: 'C:\\Programs\\HLAE\\HLAE.exe',
  hlaeState: 'ok',
  ffmpegUsable: true,
  targetDrives: [{ path: 'D:\\captures', freeBytes: 400 * 1024 ** 3 }],
  renderExportDirs: [{ path: 'E:\\clips', freeBytes: 1 }],
  demoCount: 3,
  pinnedFolders: [],
};

describe('setup checklist (#599)', () => {
  it('a fresh install has nothing done and opens Setup', () => {
    const c = setupChecklist({});
    expect(c.doneCount).toBe(0);
    expect(c.total).toBe(SETUP_STEPS.length);
    expect(c.requiredDone).toBe(0);
    expect(c.requiredTotal).toBe(3);
    expect(c.allRequiredDone).toBe(false);
    expect(c.nextIndex).toBe(0);
    expect(shouldOpenSetupAtLaunch(c, false)).toBe(true);
  });

  it('everything set counts every step done and keeps Setup closed', () => {
    const c = setupChecklist(complete);
    expect(c.doneCount).toBe(6);
    expect(c.allRequiredDone).toBe(true);
    expect(shouldOpenSetupAtLaunch(c, false)).toBe(false);
  });

  it('Skip setup keeps the window closed while something is missing', () => {
    const c = setupChecklist({ ...complete, hlaePath: '' });
    expect(c.allRequiredDone).toBe(false);
    expect(shouldOpenSetupAtLaunch(c, true)).toBe(false);
  });

  it('only Half-Life, HLAE and a capture folder are required', () => {
    const c = setupChecklist({ ...complete, ffmpegUsable: false, renderExportDirs: [], demoCount: 0 });
    expect(c.allRequiredDone).toBe(true);
    expect(c.requiredDone).toBe(3);
    expect(c.doneCount).toBe(3);
    expect(c.steps.filter((s) => s.required).map((s) => s.key)).toEqual(['hl', 'hlae', 'captures']);
  });

  it("FFmpeg is done only when DoD Studio finds one too, not just HLAE's own copy", () => {
    const ffmpegDone = (state) => setupChecklist({ ...complete, ...state }).steps.find((s) => s.key === 'ffmpeg').done;
    expect(ffmpegDone({ appFfmpeg: 'C:\\Programs\\FFmpeg\\ffmpeg.exe' })).toBe(true);
    expect(ffmpegDone({ appFfmpeg: '' })).toBe(false);
    expect(ffmpegDone({ appFfmpeg: 'C:\\Programs\\FFmpeg\\ffmpeg.exe', ffmpegUsable: false })).toBe(false);
  });

  it('a path the check says is missing is not done, whatever the box says', () => {
    const c = setupChecklist({ ...complete, hlState: 'not_found' });
    expect(c.steps.find((s) => s.key === 'hl').done).toBe(false);
    expect(c.nextIndex).toBe(0);
  });

  it('another program than hl.exe or HLAE.exe is not done (hlds.exe sits beside hl.exe)', () => {
    const c = setupChecklist({ ...complete, hlPath: 'D:\\Games\\Half-Life - Movies\\hlds.exe' });
    expect(c.steps.find((s) => s.key === 'hl').done).toBe(false);
    const hlae = setupChecklist({ ...complete, hlaePath: 'C:\\Programs\\HLAE\\AfxHookGoldSrc.exe' });
    expect(hlae.steps.find((s) => s.key === 'hlae').done).toBe(false);
    expect(wrongExeName('D:/x/HL.EXE', EXE_NAMES.hl)).toBe('');
    expect(wrongExeName('C:\\Programs\\HLAE\\hlae.exe', EXE_NAMES.hlae)).toBe('');
    expect(wrongExeName('D:\\x\\hlds.exe', EXE_NAMES.hl)).toBe('hlds.exe');
    expect(wrongExeName('', EXE_NAMES.hl)).toBe('');
  });

  it('names each capture folder after the first on its drive', () => {
    expect(sameDriveFolders([
      'C:\\DICEWSOD25\\02_HLAE_Raw', 'D:\\DICEWSOD25\\02_HLAE_Raw', 'c:\\Programs\\HLAE', '', 'C:\\x',
    ])).toEqual([
      { path: 'c:\\Programs\\HLAE', drive: 'C:', first: 'C:\\DICEWSOD25\\02_HLAE_Raw' },
      { path: 'C:\\x', drive: 'C:', first: 'C:\\DICEWSOD25\\02_HLAE_Raw' },
    ]);
    expect(sameDriveFolders(['C:\\a', 'D:\\b'])).toEqual([]);
    expect(sameDriveFolders(null)).toEqual([]);
  });

  // A folder behind a junction shares its target's free space, not the
  // drive holding the link (#2056), as the capture budget groups them.
  it('goes by the drive a folder lands on, past a junction', () => {
    expect(sameDriveFolders([{ path: 'G:\\Caps', drive: 'F:\\' }, { path: 'F:\\More', drive: 'F:\\' }]))
      .toEqual([{ path: 'F:\\More', drive: 'F:', first: 'G:\\Caps' }]);
    expect(sameDriveFolders([{ path: 'G:\\Caps', drive: 'F:\\' }, { path: 'G:\\Other', drive: 'G:\\' }])).toEqual([]);
    expect(sameDriveFolders([{ path: 'G:\\Caps', drive: null }, { path: 'g:\\Other' }]))
      .toEqual([{ path: 'g:\\Other', drive: 'G:', first: 'G:\\Caps' }]);
  });

  // The backend's two answers behind the Setup window's folder lines: the
  // drive each one lands on and its free space (setup_wiring.js, #2056).
  it("brings each folder's drive and free space, either answer failing alone", async () => {
    const drivesOf = vi.fn(async () => ['F:\\', 'D:\\']);
    const freeOf = vi.fn(async (path) => (path.startsWith('G') ? 518e9 : 2e12));
    expect(await folderSpaces(['G:\\Caps', '', 'D:\\Out'], { drivesOf, freeOf })).toEqual([
      { path: 'G:\\Caps', drive: 'F:\\', freeBytes: 518e9 },
      { path: 'D:\\Out', drive: 'D:\\', freeBytes: 2e12 },
    ]);
    expect(drivesOf).toHaveBeenCalledWith(['G:\\Caps', 'D:\\Out']);
    const noDrives = async () => { throw new Error('no answer'); };
    expect(await folderSpaces(['G:\\Caps'], { drivesOf: noDrives, freeOf })).toEqual([
      { path: 'G:\\Caps', drive: null, freeBytes: 518e9 },
    ]);
    const noFree = async (path) => { if (path.startsWith('G')) throw new Error('gone'); return 2e12; };
    expect(await folderSpaces(['G:\\Caps', 'D:\\Out'], { drivesOf, freeOf: noFree })).toEqual([
      { path: 'G:\\Caps', drive: 'F:\\' },
      { path: 'D:\\Out', drive: 'D:\\', freeBytes: 2e12 },
    ]);
    expect(await folderDrives(null, drivesOf)).toEqual([]);
  });

  it('a path not yet checked counts by its text alone', () => {
    const c = setupChecklist({ ...complete, hlState: undefined, hlaeState: undefined });
    expect(c.requiredDone).toBe(3);
  });

  it('capture folders on drives with no space do not count', () => {
    const c = setupChecklist({ ...complete, targetDrives: [{ path: 'Q:\\captures', freeBytes: 0 }] });
    expect(c.steps.find((s) => s.key === 'captures').done).toBe(false);
    const unmeasured = setupChecklist({ ...complete, targetDrives: [{ path: 'D:\\captures' }] });
    expect(unmeasured.steps.find((s) => s.key === 'captures').done).toBe(true);
  });

  it('the next step is the first required one missing, then the first optional one', () => {
    expect(setupChecklist({ ...complete, targetDrives: [], ffmpegUsable: false }).nextIndex).toBe(SETUP_STEPS.indexOf('captures'));
    expect(setupChecklist({ ...complete, ffmpegUsable: false }).nextIndex).toBe(SETUP_STEPS.indexOf('ffmpeg'));
    expect(setupChecklist(complete).nextIndex).toBe(0);
  });

  it('a remembered demo folder counts as demos added before a scan lands', () => {
    const c = setupChecklist({ ...complete, demoCount: 0, pinnedFolders: ['D:\\demos'] });
    expect(c.steps.find((s) => s.key === 'demos').done).toBe(true);
  });

  it('stepIndex falls back to the first step for an unknown key', () => {
    const { steps } = setupChecklist(complete);
    expect(stepIndex(steps, 'hlae')).toBe(1);
    expect(stepIndex(steps, 'nope')).toBe(0);
  });

  describe('by what Studio is used for', () => {
    const stepsOf = (use) => setupChecklist({ use }).steps.map((s) => s.key);

    it('asks each answer for the steps it needs, the question first', () => {
      for (const use of ['', 'editing', 'sharing']) expect(stepsOf(use)).toEqual(['use', ...SETUP_STEPS]);
      expect(stepsOf('commands')).toEqual(['use', 'hl', 'hlae']);
      expect(stepsOf('demos')).toEqual(['use', 'hl', 'hlae', 'demos']);
    });

    it('never puts the question to someone who already used Studio', () => {
      expect(stepsOf('capture')).toEqual(SETUP_STEPS);
      expect(stepsOf(undefined)).toEqual(SETUP_STEPS);
    });

    it('starts at the question while it has no answer', () => {
      const open = setupChecklist({ ...complete, use: '' });
      expect([open.allRequiredDone, open.nextIndex]).toEqual([false, 0]);
      expect(setupChecklist({ hlPath: complete.hlPath, use: 'commands' }).nextIndex).toBe(2);
    });

    it('is done without a capture folder for an answer that needs none', () => {
      const noFolders = { ...complete, targetDrives: [], renderExportDirs: [], demoCount: 0 };
      expect(setupChecklist({ ...noFolders, use: 'commands' }).allRequiredDone).toBe(true);
      expect(setupChecklist({ ...noFolders, use: 'demos' }).allRequiredDone).toBe(true);
      expect(setupChecklist({ ...noFolders, use: 'sharing' }).allRequiredDone).toBe(false);
    });
  });
});

describe('free space', () => {
  it('formats bytes at the scale a drive is talked about in', () => {
    expect(formatBytes(1.6 * 1024 ** 4)).toBe('1.6 TB');
    expect(formatBytes(412 * 1024 ** 3)).toBe('412 GB');
    expect(formatBytes(9.5 * 1024 ** 3)).toBe('9.5 GB');
    expect(formatBytes(512 * 1024 ** 2)).toBe('512 MB');
    expect(formatBytes(0)).toBe('0 MB');
    expect(formatBytes(null)).toBe('');
  });
});

// The PC test of #2419: a capture folder on G: that is a junction to F:
// read F:'s free space, and the Setup window said it was free on G:.
describe('the drive a free-space line names', () => {
  it('is the drive the files land on, past a junction', () => {
    expect(folderDrive({ path: 'G:\\Captures', drive: 'F:\\' })).toBe('F:');
    expect(folderDrive({ path: 'G:\\Captures', drive: 'f:\\' })).toBe('F:');
    expect(folderDrive({ path: 'G:\\Captures', drive: '\\\\?\\F:\\' })).toBe('F:');
  });

  it('is the folder a disk is mounted at, for one mounted in a folder', () => {
    expect(folderDrive({ path: 'D:\\Mount\\Caps', drive: 'D:\\Mount\\' })).toBe('D:\\Mount');
  });

  it("is the path's own drive when nothing better is known", () => {
    expect(folderDrive({ path: 'G:\\Captures', drive: null })).toBe('G:');
    expect(folderDrive({ path: 'G:\\Captures' })).toBe('G:');
    expect(folderDrive({ path: '\\\\nas\\caps\\a' })).toBe('\\\\nas\\caps');
  });
});

describe('Half-Life install helpers', () => {
  it('proposes the dod folder beside hl.exe', () => {
    expect(defaultDemoFolder('D:\\HL Movies\\hl.exe')).toBe('D:\\HL Movies\\dod');
    expect(defaultDemoFolder('/games/hl/hl.exe')).toBe('/games/hl/dod');
    expect(defaultDemoFolder('hl.exe')).toBe('');
    expect(defaultDemoFolder('')).toBe('');
  });

  it("recognises Steam's own Half-Life folder, whatever the case or slashes", () => {
    expect(isSteamPlayInstall('C:\\Program Files (x86)\\Steam\\steamapps\\common\\Half-Life\\hl.exe')).toBe(true);
    expect(isSteamPlayInstall('c:/steam/STEAMAPPS/COMMON/half-life/HL.EXE')).toBe(true);
    expect(isSteamPlayInstall('C:\\Steam\\steamapps\\common\\Half-Life - PRE-Anniversary for Movies\\hl.exe')).toBe(false);
    expect(isSteamPlayInstall('')).toBe(false);
  });

  it("only Steam's own Half-Life with its own dod folder gets the movie-copy note", () => {
    const steam = 'C:\\Program Files (x86)\\Steam\\steamapps\\common\\Half-Life\\hl.exe';
    expect(usesPlayFolder(steam, 'dod')).toBe(true);
    expect(usesPlayFolder(steam, 'DOD')).toBe(true);
    expect(usesPlayFolder(steam, '')).toBe(true);
    expect(usesPlayFolder(steam, 'dod_movies')).toBe(false);
    expect(usesPlayFolder('D:\\Half-Life - Movies\\hl.exe', 'dod')).toBe(false);
  });

  it('names the engine build from its packet-entity limit', () => {
    expect(engineBuild(1024)).toBe('anniversary');
    expect(engineBuild(256)).toBe('pre_anniversary');
    expect(engineBuild(undefined)).toBe(null);
  });
});
