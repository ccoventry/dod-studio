// settings_page_rows.js
// What the new look's Settings page holds, in order: each section, its rows, and which
// of today's Configuration controls each row shows. No DOM (settings_page.js draws it).
//
// A row is `{ id, nodes }`: `id` names its text (strings/settings_page.js) and `nodes`
// are today's elements, moved whole, each a selector or `[selector, closest]` for the
// line around a control. Today's label is left off a row, since the page writes its own.
// - `field`: the control the row's label belongs to
// - `keepLabels`: today's labels stay (two fields on one line, or a sentence)
// - `keep`: today's labels that stay, for a second field on the row
// - `leaveOff`: anything else of today's that the page's own text replaces
// - `long`: a path or a template needs the row's whole width: `always`, or `narrow` for
//   one that fits beside its name in a wide window (settings_page.css)
// - `shownWith`: today's groups that come and go with other settings; the row shows
//   while one of them does

const INPUT_ROW = '.input-row';
const GROUP = '.control-group';
const STACKED = '.control-group-stacked';
const LINE = '.inline-controls';

/** A row of Clip length: today's own hint, which says the same, is left off. */
const seconds = (id, field, more = {}) => ({ id, field, nodes: [[field, STACKED]], leaveOff: [`${STACKED}:has(${field}) .setting-hint`], ...more });

const GAME = [
  { id: 'halfLife', long: 'narrow', field: '#hl-install-choice', nodes: [['#hl-install-choice', INPUT_ROW], '#hl-path-warning', '#hl-build-warning'] },
  { id: 'gameFolder', field: '#config-game-folder', nodes: [['#config-game-folder', INPUT_ROW], '#config-game-folder-warning'] },
  { id: 'hlae', long: 'narrow', field: '#hlae-path-input', nodes: [['#hlae-path-input', INPUT_ROW], '#hlae-path-warning'] },
  { id: 'ffmpeg', long: 'narrow', field: '#ffmpeg-override-path-input', nodes: [['#ffmpeg-override-path-input', INPUT_ROW], '#ffmpeg-path-warning'] },
  { id: 'hlaeFfmpeg', nodes: [['#hlae-ffmpeg-status', INPUT_ROW]] },
  { id: 'gameBehind', field: '#config-keep-game-behind', nodes: [['#config-keep-game-behind', GROUP]] },
  { id: 'menuSize', field: '#config-menu-scale', nodes: ['#config-menu-scale-row'], shownWith: ['#config-menu-scale-row'] },
];

const FILES = [
  { id: 'captureFolders', long: 'always', field: '#drive-path-input', nodes: ['#target-drive-list', '#target-drive-same-warning', ['#drive-path-input', INPUT_ROW]] },
  { id: 'clipFolders', long: 'always', field: '#render-export-dir-input', nodes: ['#render-export-dir-list', '#render-export-dir-same-warning', ['#render-export-dir-input', INPUT_ROW], ['#render-export-pool-free', INPUT_ROW]] },
  { id: 'afterFinish', field: '#config-take-after-finish', nodes: [['#config-take-after-finish', GROUP], ['#config-take-delete-when-needed', GROUP], '#config-take-after-finish-hint'], keep: ['label[for="config-take-delete-when-needed"]'] },
  { id: 'windowsDrive', field: '#config-windows-drive-keep-free', nodes: [['#config-windows-drive-keep-free', GROUP]] },
];

const OBS = [
  { id: 'obsPath', long: 'narrow', field: '#config-obs-exe-path', nodes: [['#config-obs-exe-path', GROUP]] },
  { id: 'obsAddress', nodes: [['#config-obs-host', GROUP]], keepLabels: true },
  { id: 'obsPassword', field: '#config-obs-password', nodes: [['#config-obs-password', GROUP], '#obs-status'] },
  { id: 'obsRate', field: '#config-obs-capture-fps', nodes: [['#config-obs-capture-fps', GROUP], '[data-str="CAPTURE_CONFIG.OBS_CAPTURE_FPS_WARNING"]'] },
  { id: 'obsQuality', field: '#config-obs-recording-quality', nodes: [['#config-obs-recording-quality', GROUP]] },
  { id: 'obsTest', nodes: ['.obs-test-controls', '.obs-test-demo-row', '#obs-test-panel'] },
];

const APP = [
  { id: 'notifications', nodes: ['#tab-notifications .notification-settings-grid'] },
  { id: 'demFiles', field: '#config-dem-open-with', nodes: [['#config-dem-open-with', GROUP], '#config-dem-open-with-note'] },
  { id: 'demTarget', field: '#config-dem-open-target', nodes: [['#config-dem-open-target', INPUT_ROW]] },
  { id: 'updates', field: '#config-update-channel', nodes: [['#config-update-channel', INPUT_ROW], '#update-check-btn'] },
  { id: 'updateChecks', nodes: ['#update-modal .notification-settings-grid'] },
  { id: 'log', nodes: ['#view-logs-btn'] },
  { id: 'clearLogs', field: '#config-auto-clear-logs', nodes: [['#config-auto-clear-logs', GROUP]] },
  { id: 'highlightTags', nodes: ['#config-highlight-tags'], keepLabels: true, leaveOff: ['.highlight-tag-boxes-row > span'] },
  { id: 'setupUse', field: '#config-setup-use', nodes: ['#setup-use-row'] },
  { id: 'newLook', field: '#config-new-ui', nodes: ['#new-ui-row'] },
];

const PICTURE = [
  { id: 'captureMode', field: '#config-capture-mode', nodes: [['#config-capture-mode', GROUP]] },
  { id: 'size', nodes: [['#config-res-width', GROUP], ['#config-res-height', GROUP]], keepLabels: true },
  { id: 'frameRate', nodes: ['#capture-fps-group', '#agr-fps-group'], keepLabels: true, shownWith: ['#capture-fps-group', '#agr-fps-group'] },
  { id: 'captureCodec', field: '#config-capture-codec', nodes: ['#capture-codec-group'], shownWith: ['#capture-codec-group'] },
];

const LENGTH = [
  { id: null, nodes: ['#roll-floor-banner'] },
  seconds('startLead', '#config-record-start-lead'),
  seconds('stopTrail', '#config-record-stop-trail'),
  { id: 'killGaps', long: 'narrow', nodes: [['#config-kill-gap-seconds', STACKED]], keepLabels: true },
  seconds('preRoll', '#config-pre-roll'),
  seconds('postRoll', '#config-post-roll'),
  seconds('initialDelay', '#config-initial-delay', { shownWith: ['#config-initial-delay-group'] }),
  { id: 'timeline', nodes: ['.timing-diagram'] },
];

const RENDER = [
  { id: 'codec', field: '#render-codec-select', nodes: [['#render-codec-select', GROUP], '#render-custom-codec-group'], keep: ['#render-custom-codec-group label'] },
  { id: 'sourceFps', field: '#render-fps-input', nodes: [['#render-fps-input', GROUP]] },
  { id: 'renderCount', field: '#render-max-concurrent-input', nodes: [['#render-max-concurrent-input', GROUP]] },
  { id: 'preset', field: '#render-preset-select', nodes: [['#render-preset-select', INPUT_ROW]] },
  { id: 'whenBatchEnds', field: '#config-finish-clips', nodes: [['#config-finish-clips', GROUP]] },
  { id: 'finishCodecs', nodes: [['#config-finish-codec-obs', LINE]], keepLabels: true },
  { id: 'whileCapturing', field: '#config-render-while-capturing', nodes: [['#config-render-while-capturing', GROUP], ['#config-renders-while-capturing', GROUP], '#config-render-while-capturing-hint'], keep: ['label[for="config-renders-while-capturing"]'] },
  { id: 'resumable', field: '#render-resumable-checkbox', nodes: [['#render-resumable-checkbox', GROUP]], leaveOff: ['#render-resumable-checkbox + span'] },
];

const NAMES = [
  { id: 'nameTemplate', long: 'narrow', field: '#config-clip-name-template', nodes: [['#config-clip-name-template', INPUT_ROW], '#config-clip-name-errors', '#config-clip-name-warnings', '#config-clip-name-preview', '#config-clip-name-chips'] },
];

const ADVANCED = [
  { id: 'decals', field: '#config-decal-flush', nodes: [['#config-decal-flush', GROUP]] },
  { id: 'seek', field: '#config-hook-runs-batch', nodes: [['#config-hook-runs-batch', GROUP]] },
  { id: 'scanWorkers', field: '#config-scan-workers', nodes: [['#config-scan-workers', INPUT_ROW]] },
  { id: 'tempDemos', field: '#config-auto-clear-temp-demos', nodes: [['#config-auto-clear-temp-demos', GROUP]] },
  { id: 'testDemos', field: '#config-show-test-demos', nodes: [['#config-show-test-demos', GROUP]] },
  { id: 'patchedCopy', field: '#config-save-local-patched', nodes: [['#config-save-local-patched', GROUP]] },
  { id: 'hookDll', long: 'narrow', field: '#goldsrc-hooks-dll-choice', nodes: ['#goldsrc-hooks-dll-row', '#goldsrc-hooks-path-warning'], shownWith: ['#goldsrc-hooks-dll-row'] },
];

/**
 * The page's groups, their sections and rows, in order. `shownWith` on a section works
 * as on a row, and `off` names the text that stands in for its rows meanwhile.
 */
export const SETTINGS_GROUPS = [
  {
    group: 'PC',
    sections: [
      { id: 'game', rows: GAME },
      { id: 'files', rows: FILES },
      { id: 'obs', rows: OBS, shownWith: ['#obs-settings-group'], off: 'OBS_NOT_USED' },
      { id: 'app', rows: APP },
    ],
  },
  {
    group: 'CLIPS',
    sections: [
      { id: 'picture', rows: PICTURE },
      { id: 'length', rows: LENGTH },
      { id: 'commands', rows: [{ id: null, nodes: ['#tab-custom-commands'], keepLabels: true }] },
      { id: 'render', rows: RENDER },
      { id: 'names', rows: NAMES },
    ],
  },
  { group: 'REST', sections: [{ id: 'advanced', rows: ADVANCED }] },
];

/** The section that took each of Configuration's tabs, for Studio's own jumps to one. */
const SECTION_OF_TAB = {
  'tab-path-routing': 'game',
  'tab-output-format': 'picture',
  'tab-timing-options': 'length',
  'tab-pipeline': 'advanced',
  'tab-custom-commands': 'commands',
  'tab-drive-overrides': 'files',
  'tab-render-output': 'render',
  'tab-notifications': 'app',
};

export const sectionOfTab = (tab) => SECTION_OF_TAB[tab] ?? null;

/** The tab whose place a section took, or null for one that was part of another tab. */
export const tabOfSection = (section) => Object.keys(SECTION_OF_TAB).find((tab) => SECTION_OF_TAB[tab] === section) ?? null;
