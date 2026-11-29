// The Summary tab's Demo duration row, rendered by both the desktop report
// (analyzer_report.js) and the web analyzer's copy (web-analyzer/www/render.js),
// from a payload where the playback length and the server clock the demo ends
// on differ: test-fixtures/ci_fixture.dem as analyze_demo_full reports it.
import { describe, it, expect, beforeEach, afterEach } from 'vitest';
import { STRINGS } from './strings.js';
import { durationText } from './time_format.js';
import { showReport } from './analyzer_report.js';
import { setReport, renderActiveTab } from '../../web-analyzer/www/render.js';

function fixtureReport(playbackTime) {
  return {
    file_name: 'ci_fixture.dem',
    file_dir: 'test-fixtures',
    file_size_mb: 1,
    file_created_unix_secs: 0,
    demo_info: {
      game_directory: 'dod', map_name: 'dod_anzio', map_checksum: 1, demo_type: 'POV',
      demo_protocol: 5, network_protocol: 48, peak_packet_entities: 100,
      playback_time: playbackTime,
    },
    state: {
      players: [], rounds: [],
      current_time: { real_offset: { secs: 308, nanos: 0 }, viewdemo_offset: { secs: 612, nanos: 230000000 }, frame_index: 1 },
    },
  };
}

let container;
let savedDocument;
beforeEach(() => {
  container = { innerHTML: '' };
  savedDocument = globalThis.document;
  globalThis.document = { querySelector: (sel) => (sel === '#analyzer-tab-content' ? container : null) };
});
afterEach(() => { globalThis.document = savedDocument; });

/** The text of the Demo duration row in what the Summary tab drew. */
function durationCell() {
  const label = STRINGS.ANALYZER.DEMO_DURATION_LABEL;
  const m = container.innerHTML.match(new RegExp(`${label}</td><td class="kv-value">([^<]*)</td>`));
  return m && m[1];
}

const builds = {
  'desktop report': (r) => showReport(r),
  'web analyzer': (r) => { setReport(r); renderActiveTab(); },
};

describe.each(Object.entries(builds))('%s: Summary Demo duration', (_name, render) => {
  it('shows how long the frames play, not the server clock the demo ends on', () => {
    render(fixtureReport(308.7));
    expect(durationCell()).toBe(durationText(308.7));
    expect(durationCell()).not.toBe(durationText(612.23));
  });

  it('shows a dash when the frames carry no time', () => {
    render(fixtureReport(0.001));
    expect(durationCell()).toBe(STRINGS.ANALYZER.EMPTY_DASH);
  });
});
