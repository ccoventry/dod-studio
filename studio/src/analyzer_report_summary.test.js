// Rows of the Summary tab (analyzer_report.js, which Studio and the web
// analyzer share): File path, Match duration, and Demo duration from a payload where the playback length and the server clock the demo ends
// on differ: test-fixtures/ci_fixture.dem as analyze_demo_full reports it.
import { describe, it, expect, beforeEach, afterEach } from 'vitest';
import { STRINGS } from './strings.js';
import { durationText } from './time_format.js';
import { initReportTabs, showReport } from './analyzer_report.js';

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

/** The text of the Demo duration row, or of another one, in what the Summary tab drew. */
function durationCell(label = STRINGS.ANALYZER.DEMO_DURATION_LABEL) {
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

describe('Summary Match duration', () => {
  it("leaves out the time the server's map ran before the recording began", () => {
    const recorded = fixtureReport(40);
    const at = (server, secs) => ({ viewdemo_offset: { secs: server, nanos: 0 }, real_offset: { secs, nanos: 0 }, frame_index: 1 });
    recorded.state.rounds = [{ Completed: { start_time: at(0, 0), end_time: at(1210, 40), winner_stats: null } }];
    showReport(recorded);
    expect(durationCell(STRINGS.ANALYZER.MATCH_DURATION_LABEL)).toBe(durationText(40));
  });
});

describe('the Rounds tab', () => {
  /** Makes the report show `subtab`, as a press on its button does. */
  function press(subtab) {
    let onClick;
    const button = { dataset: { subtab }, classList: { add() {}, remove() {} }, addEventListener: (_type, fn) => { onClick = fn; } };
    globalThis.document.querySelectorAll = () => [button];
    initReportTabs();
    onClick();
  }
  afterEach(() => { press('summary'); });

  it("starts the first round where the recording began, and adds up to Summary's Match duration", () => {
    const recorded = fixtureReport(40);
    const at = (server, secs) => ({ viewdemo_offset: { secs: server, nanos: 0 }, real_offset: { secs, nanos: 0 }, frame_index: 1 });
    recorded.state.rounds = [{ Completed: { start_time: at(43, 0), end_time: at(1210, 40), winner_stats: null } }];
    showReport(recorded);
    const inSummary = durationCell(STRINGS.ANALYZER.MATCH_DURATION_LABEL);
    press('rounds');
    const cells = [...container.innerHTML.matchAll(/<td>([^<]*)<\/td>/g)].map((m) => m[1]).filter(Boolean);
    expect(cells).toEqual(['1', durationText(1170), durationText(40), durationText(40)]);
    expect(inSummary).toBe(durationText(40));
  });
});
