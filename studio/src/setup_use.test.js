import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn(), setProjectFolders: vi.fn(async () => {}), renameProject: vi.fn(async () => {}) }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));

import { applyClipSettings, applySetupUseSettings, closeSetup, isSetupClosed, kindOfUse, onSetupUsePicked, readSetupUse, setSetupUse, setupUseSettings } from './setup_use.js';
import { questionHtml } from './setup_question.js';
import { createProjectSettings, effectiveSetting, noteFormSaved, setFormReader } from './project_settings.js';

let page;
const field = (value) => ({
  value,
  heard: [],
  dispatchEvent(e) { this.heard.push(e.type); },
  addEventListener(_type, fn) { this.pick = (now) => { this.value = now; fn(); }; },
});

beforeEach(() => {
  page = {
    '#config-setup-use': field('capture'),
    '#render-codec-select': field('prores_422'),
    '#config-capture-fps': field('120'),
  };
  vi.stubGlobal('document', { querySelector: (s) => page[s] ?? null });
  applySetupUseSettings({});
});
afterEach(() => vi.unstubAllGlobals());

const clips = () => [page['#render-codec-select'].value, page['#config-capture-fps'].value];

describe('what Studio is used for', () => {
  it('counts a settings file without an answer as someone who already used Studio', () => {
    expect(readSetupUse()).toBe('capture');
    expect(setupUseSettings()).toEqual({ setup_use: 'capture', setup_closed: false });
  });

  it('keeps the question open on a fresh install', () => {
    applySetupUseSettings({ setup_use: '' });
    expect([readSetupUse(), kindOfUse(readSetupUse())]).toEqual(['', 'capture']);
  });

  it('shows one of three answers in Settings', () => {
    const shown = ['editing', 'sharing', 'commands', 'demos'].map((use) => {
      setSetupUse(use);
      return page['#config-setup-use'].value;
    });
    expect(shown).toEqual(['capture', 'capture', 'commands', 'demos']);
  });

  it("saves a newer Studio's answer back as it came, and asks for every step", () => {
    applySetupUseSettings({ setup_use: 'streaming', setup_closed: true });
    expect(readSetupUse()).toBe('capture');
    expect(setupUseSettings()).toEqual({ setup_use: 'streaming', setup_closed: true });
  });

  it('remembers that the new look is done opening Setup', () => {
    closeSetup();
    expect([isSetupClosed(), setupUseSettings().setup_closed]).toEqual([true, true]);
  });

  it('goes by the codec and frame rate when Settings says capture and render', () => {
    const run = vi.fn();
    onSetupUsePicked(run);
    page['#config-setup-use'].pick('demos');
    page['#config-setup-use'].pick('capture');
    page['#render-codec-select'].value = 'h264';
    page['#config-capture-fps'].value = '60';
    page['#config-setup-use'].pick('capture');
    expect(run.mock.calls).toEqual([['demos'], ['editing'], ['sharing']]);
  });
});

describe('the codec and frame rate that go with an answer', () => {
  it('are the ones the pick names, and what listens to the fields hears it', () => {
    applyClipSettings('sharing', { before: 'editing', forClips: true });
    expect(clips()).toEqual(['h264', '60']);
    // The Start guard listens for a number field's input, the save for its change.
    expect(page['#config-capture-fps'].heard).toEqual(['input', 'change']);
    expect(page['#render-codec-select'].heard).toContain('change');
    applyClipSettings('editing', { before: 'sharing', forClips: true });
    expect(clips()).toEqual(['prores_422', '120']);
  });

  it('stay as they are for any other answer', () => {
    page['#render-codec-select'].value = 'dnxhr';
    for (const use of ['commands', 'demos', 'editing']) applyClipSettings(use, { before: '', forClips: false });
    expect(clips()).toEqual(['dnxhr', '120']);
  });

  it('go back to what they were when Watching and sharing is taken back, unless changed since', () => {
    page['#render-codec-select'].value = 'dnxhr';
    page['#config-capture-fps'].value = '300';
    applyClipSettings('sharing', { before: 'editing', forClips: true });
    applyClipSettings('commands', { before: 'sharing', forClips: false });
    expect(clips()).toEqual(['dnxhr', '300']);
    applyClipSettings('sharing', { before: 'commands', forClips: true });
    page['#config-capture-fps'].value = '30';
    applyClipSettings('demos', { before: 'sharing', forClips: false });
    expect(clips()).toEqual(['h264', '30']);
  });
});

describe('with a project open that has its own frame rate (#1085)', () => {
  const projectFps = () => effectiveSetting('capture_fps', null);
  let session;
  beforeEach(() => {
    session = createProjectSettings({ markDirty: () => {} });
    session.setBlock({ picture: { captureFps: 300 } });
  });
  afterEach(() => session.clear());

  it('an answer reaches the project, though the field shows that rate already', () => {
    applyClipSettings('editing', { before: '', forClips: true });
    expect([clips()[1], projectFps()]).toEqual(['120', 120]);
  });

  it("the project gets its own rate back, and the app's settings theirs", () => {
    applyClipSettings('sharing', { before: 'editing', forClips: true });
    expect(projectFps()).toBe(60);
    applyClipSettings('commands', { before: 'sharing', forClips: false });
    expect([clips()[1], projectFps()]).toEqual(['120', 300]);
  });

  it('nothing is put back over a rate the project was given since', () => {
    applyClipSettings('sharing', { before: 'editing', forClips: true });
    session.setBlock({ picture: { captureFps: 240 } });
    applyClipSettings('commands', { before: 'sharing', forClips: false });
    expect([clips()[1], projectFps()]).toEqual(['120', 240]);
  });
});

describe('with another project opened between two answers (#1085)', () => {
  const projectFps = () => effectiveSetting('capture_fps', null);
  const withFps = (captureFps) => ({ schema: 3, picture: { captureFps } });
  const form = () => ({ capture_fps: Number(clips()[1]), render_codec: clips()[0] });
  let markDirty;
  let session;
  beforeEach(() => {
    markDirty = vi.fn();
    session = createProjectSettings({ markDirty });
    setFormReader(form);
    // As config_wiring.js does: a field saves the form inside its own change.
    for (const el of [page['#render-codec-select'], page['#config-capture-fps']]) {
      el.dispatchEvent = (e) => { if (e.type === 'change') noteFormSaved(form()); };
    }
  });
  afterEach(() => {
    session.clear();
    setFormReader(null);
  });

  it("the new one keeps its own 60 fps and stays saved, and the app's settings go back", async () => {
    await session.open(withFps(300), 'D:/p/a.dodstudio');
    applyClipSettings('sharing', { before: 'editing', forClips: true });
    expect(projectFps()).toBe(60);
    await session.open(withFps(60), 'D:/p/b.dodstudio');
    markDirty.mockClear();
    applyClipSettings('demos', { before: 'sharing', forClips: false });
    expect([...clips(), projectFps()]).toEqual(['prores_422', '120', 60]);
    expect(markDirty).not.toHaveBeenCalled();
  });

  it("the app's settings go back though the project has a rate of its own", async () => {
    applyClipSettings('sharing', { before: 'editing', forClips: true });
    await session.open(withFps(300), 'D:/p/a.dodstudio');
    applyClipSettings('demos', { before: 'sharing', forClips: false });
    expect([...clips(), projectFps()]).toEqual(['prores_422', '120', 300]);
    expect(markDirty).not.toHaveBeenCalled();
  });

  it('a project renamed since is still the same one, and gets its rate back', async () => {
    await session.open(withFps(300), 'D:/p/a.dodstudio');
    applyClipSettings('sharing', { before: 'editing', forClips: true });
    session.renamedTo('D:/p/b.dodstudio');
    applyClipSettings('demos', { before: 'sharing', forClips: false });
    expect([...clips(), projectFps()]).toEqual(['prores_422', '120', 300]);
  });
});

it('what was put back once is not put back again', () => {
  applyClipSettings('sharing', { before: 'editing', forClips: true });
  applyClipSettings('commands', { before: 'sharing', forClips: false });
  // Set by hand, which Settings then calls watching and sharing.
  page['#render-codec-select'].value = 'h264';
  page['#config-capture-fps'].value = '60';
  applyClipSettings('demos', { before: 'sharing', forClips: false });
  expect(clips()).toEqual(['h264', '60']);
});

it('an answer from an earlier start takes no codec with it', () => {
  applySetupUseSettings({ setup_use: 'sharing' });
  page['#render-codec-select'].value = 'h264';
  page['#config-capture-fps'].value = '60';
  applyClipSettings('demos', { before: 'sharing', forClips: false });
  expect(clips()).toEqual(['h264', '60']);
});

describe('the question', () => {
  const ticked = (use) => [...questionHtml(use).matchAll(/value="(\w+)" checked/g)].map((m) => m[1]);

  it('ticks the answer, and Editing before there is one', () => {
    expect(ticked('')).toEqual(['capture', 'editing']);
    expect(ticked('sharing')).toEqual(['capture', 'sharing']);
    expect(ticked('commands')).toEqual(['commands']);
  });

  it('asks what the clips are for only of someone who has Studio make them', () => {
    expect(questionHtml('demos')).not.toContain('setup-clips-for');
  });
});
