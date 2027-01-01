// Rows of the Summary tab (analyzer_report.js, which Studio and the web
// analyzer share): File path, and Demo duration from a payload where the playback length and the server clock the demo ends
// on differ: test-fixtures/ci_fixture.dem as analyze_demo_full reports it.
import { describe, it, expect, beforeEach, afterEach } from 'vitest';
import { STRINGS } from './strings.js';
import { durationText } from './time_format.js';
import { showReport } from './analyzer_report.js';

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

describe('Summary File path', () => {
  it("shows the demo's folder", () => {
    showReport(fixtureReport(308.7));
    expect(container.innerHTML).toContain(STRINGS.ANALYZER.FILE_PATH_LABEL);
    expect(container.innerHTML).toContain('test-fixtures');
  });

  it('has no row for a file dropped on the web analyzer, which has no folder', () => {
    const { file_dir: _dir, ...dropped } = fixtureReport(308.7);
    showReport(dropped);
    expect(container.innerHTML).not.toContain(STRINGS.ANALYZER.FILE_PATH_LABEL);
  });
});

describe('Summary Demo duration', () => {
  it('shows how long the frames play, not the server clock the demo ends on', () => {
    showReport(fixtureReport(308.7));
    expect(durationCell()).toBe(durationText(308.7));
    expect(durationCell()).not.toBe(durationText(612.23));
  });

  it('shows a dash when the frames carry no time', () => {
    showReport(fixtureReport(0.001));
    expect(durationCell()).toBe(STRINGS.ANALYZER.EMPTY_DASH);
  });
});
