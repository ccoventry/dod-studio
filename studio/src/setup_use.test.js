import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn() }));

import { applyClipSettings, applySetupUse, kindOfUse, readSetupUse, savedSetupUse, setSetupUse } from './setup_use.js';
import { questionHtml } from './setup_question.js';

let page;
const field = (value) => ({ value, dispatchEvent: vi.fn() });

beforeEach(() => {
  page = {
    '#config-setup-use': field('capture'),
    '#render-codec-select': field('prores_422'),
    '#config-capture-fps': field('120'),
  };
  vi.stubGlobal('document', { querySelector: (s) => page[s] ?? null });
});
afterEach(() => vi.unstubAllGlobals());

const clips = () => [page['#render-codec-select'].value, page['#config-capture-fps'].value];

describe('what Studio is used for', () => {
  it('counts a settings file without an answer as someone who already used Studio', () => {
    applySetupUse(undefined);
    expect([readSetupUse(), savedSetupUse()]).toEqual(['capture', 'capture']);
  });

  it('keeps the question open on a fresh install', () => {
    applySetupUse('');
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
    applySetupUse('streaming');
    expect([readSetupUse(), savedSetupUse()]).toEqual(['capture', 'streaming']);
  });
});

describe('the codec and frame rate that go with an answer', () => {
  it('are the ones the pick names, and what listens to the fields hears it', () => {
    applyClipSettings('sharing', { before: 'editing', forClips: true });
    expect(clips()).toEqual(['h264', '60']);
    expect(page['#render-codec-select'].dispatchEvent).toHaveBeenCalledTimes(1);
    applyClipSettings('editing', { before: 'sharing', forClips: true });
    expect(clips()).toEqual(['prores_422', '120']);
  });

  it('stay as they are for any other answer', () => {
    page['#render-codec-select'].value = 'dnxhr';
    for (const use of ['commands', 'demos', 'editing']) applyClipSettings(use, { before: '', forClips: false });
    expect(clips()).toEqual(['dnxhr', '120']);
  });

  it('go back when Watching and sharing is taken back, unless they were changed since', () => {
    applyClipSettings('sharing', { before: 'editing', forClips: true });
    applyClipSettings('commands', { before: 'sharing', forClips: false });
    expect(clips()).toEqual(['prores_422', '120']);
    applyClipSettings('sharing', { before: 'commands', forClips: true });
    page['#config-capture-fps'].value = '30';
    applyClipSettings('demos', { before: 'sharing', forClips: false });
    expect(clips()).toEqual(['h264', '30']);
  });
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
