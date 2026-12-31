import { describe, expect, it } from 'vitest';
import { createOncePerInstall, installKey, unsupportedBuildText } from './engine_build_warning_logic.js';

// The shapes native::sys::engine_build::EngineCheck serializes to.
const unknownBuild = {
  status: 'unsupported',
  differing: ['hw.dll', 'GameUI.dll', 'FileSystem_Stdio.dll', 'vgui2.dll'],
  features: ['studio_window', 'load_demo_folders', 'engine_buttons', 'window_resizing', 'other_drive_demos', 'map_lighting'],
  exe_build: { number: 7000, date: 'Mar 1 2016' },
};

describe('unsupportedBuildText', () => {
  it('names the build, what stops working and the fix', () => {
    const text = unsupportedBuildText(unknownBuild);
    expect(text).toContain('(build 7000 from Mar 1 2016)');
    expect(text).toContain('the in-game DoD Studio window, folders in Load Demo, buttons in game windows that run commands');
    expect(text).toContain('playing a demo from another drive, the map lighting fixes.');
    expect(text).toContain('Half-Life → Properties → Betas → steam_legacy');
  });

  it('says which DLLs differ when hw.dll names no build', () => {
    const text = unsupportedBuildText({ ...unknownBuild, exe_build: null, differing: ['DemoPlayer.dll'], features: ['demo_seek'] });
    expect(text).toContain('(its DemoPlayer.dll differs from the supported builds)');
    expect(text).toContain("these won't work: jumping to each clip (a batch plays patched copies of your demos instead).");
  });

  it('leaves out a feature it has no words for', () => {
    const text = unsupportedBuildText({ ...unknownBuild, features: ['some_new_thing', 'studio_window'] });
    expect(text).toContain("these won't work: the in-game DoD Studio window.");
    expect(text).not.toContain('some_new_thing');
  });

  it('says nothing for a supported, unreadable or missing result', () => {
    expect(unsupportedBuildText({ status: 'supported' })).toBeNull();
    expect(unsupportedBuildText({ status: 'unreadable' })).toBeNull();
    expect(unsupportedBuildText(null)).toBeNull();
  });
});

describe('createOncePerInstall', () => {
  it('is true once per install, whatever the case or slashes', () => {
    const once = createOncePerInstall();
    expect(once.first('C:/Games/Half-Life/hl.exe')).toBe(true);
    expect(once.first('c:\\games\\half-life\\HL.EXE')).toBe(false);
    expect(once.first('D:/Other/hl.exe')).toBe(true);
  });

  it('is never true for no path', () => {
    const once = createOncePerInstall();
    expect(once.first('')).toBe(false);
    expect(once.first(null)).toBe(false);
    expect(installKey('  ')).toBe('');
  });
});
