// An empty number box in Configuration counts as its default (index.html; Width
// 1280, Height 720, whatever the screen), for everything that reads the box: the batch, and what the
// screen says the batch will do. Each reader is run with the boxes empty and with
// those numbers typed in, and has to come to the same.
import { describe, expect, it, vi } from 'vitest';
import { readFileSync } from 'node:fs';

const calls = vi.hoisted(() => []);
vi.mock('@tauri-apps/api/event', () => ({ listen: async () => () => {} }));
vi.mock('@tauri-apps/api/core', () => ({
  invoke: async (name, args) => { calls.push([name, args]); return name === 'diagnose_capture_output_paths' ? [] : undefined; },
}));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));

const BOXES = [
  '#config-capture-fps', '#config-obs-capture-fps', '#config-res-width', '#config-res-height', '#config-record-start-lead',
  '#config-record-stop-trail', '#config-pre-roll', '#config-post-roll', '#config-initial-delay',
];
const html = readFileSync(new URL('../index.html', import.meta.url), 'utf8');
const shipped = Object.fromEntries(BOXES.map((box) => [box, html.match(new RegExp(`id="${box.slice(1)}" value="([^"]+)"`))[1]]));

const element = (value = '') => ({
  value, checked: false, textContent: '', innerHTML: '', title: '', style: {}, dataset: {}, options: [], children: [],
  classList: { add() {}, remove() {}, toggle() {} }, closest: () => null, setAttribute() {}, removeAttribute() {}, addEventListener() {},
  append(...nodes) { this.children.push(...nodes); }, appendChild(node) { this.children.push(node); }, replaceChildren(...nodes) { this.children = nodes; },
});
let page = {};
/** The page with `boxes` as the number boxes' values, in `mode`. */
function show(boxes, mode = 'frame_sequence') {
  page = Object.fromEntries(BOXES.map((box) => [box, element(boxes[box] ?? '')]));
  Object.assign(page, {
    '#config-capture-mode': element(mode), '#hlae-path-input': element('C:\\HLAE\\hlae.exe'), '#hl-path-input': element('C:\\Games\\hl.exe'),
    '#start-capture-btn': element(), '#init-commands-list': element(), '#custom-commands-list': element(), '#roll-floor-banner': element(), '#timing-diagram-events': element(), '#capture-summary-strip': element(),
  });
  page['#config-obs-recording-quality'] = element('standard');
}
globalThis.document = {
  querySelector: (selector) => page[selector] ?? null, querySelectorAll: () => [], getElementById: () => null, createElement: () => element(), createTextNode: () => element(), addEventListener() {},
};
globalThis.window = { addEventListener() {} };

const { batchSettingsPayload, configCheckRequest, initCaptureUI, refreshLaunchGuard } = await import('./capture_pane.js');
const { createSettingsSync } = await import('./settings_sync.js');
const { refreshRollFloors } = await import('./roll_floors.js');
const { renderTimingDiagram } = await import('./timing_diagram.js');

const demos = [{ path: 'C:\\demos\\a.dem', streaks: [{ selected: true, start_index: 0, end_index: 1, kills: [[9000, 90, 'K98'], [9300, 93, 'BAR']] }] }];
const state = { targetDrives: ['D:\\takes'], currentScannedDemos: demos };
const lastCall = (name) => calls.findLast(([called]) => called === name)?.[1];
const sync = createSettingsSync({ getState: () => state, currentCaptureMode: () => 'frame_sequence' });

show(shipped);
initCaptureUI(() => state);

/** What each reader of the boxes makes of the page as it is. */
const READERS = {
  'the batch': () => batchSettingsPayload(state),
  'the settings file': async () => { await sync.persistAppSettings(); return lastCall('save_settings'); },
  'the disk space the batch needs': async () => (await refreshLaunchGuard(state)).requiredBytes,
  'the summary strip': async () => { await refreshLaunchGuard(state); return page['#capture-summary-strip'].children.map((part) => part.textContent).join(' '); },
  'the config checks': () => configCheckRequest().context,
  'the roll check': async () => { await refreshRollFloors(); return lastCall('roll_floors'); },
  'the Timings diagram': () => { renderTimingDiagram(); return page['#timing-diagram-events'].innerHTML; },
};

describe('an empty number box counts as its default', () => {
  it.each(Object.entries(READERS))('for %s', async (_, read) => {
    for (const mode of ['frame_sequence', 'obs']) {
      show(shipped, mode);
      const typed = await read();
      show({}, mode);
      expect(typed).toBeTruthy();
      expect(await read()).toEqual(typed);
    }
  });
});
