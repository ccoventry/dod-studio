import { describe, it, expect } from 'vitest';
import { STRINGS } from './strings.js';
import {
  teamColor, teamLabel, durSecs, recordingBegan, clockSpan, formatGameTime, formatDuration, demoPlaybackSecs,
  isConnected, playerClientId, mortalityLifespans, groupConsecutiveWeapons,
} from './analyzer_report_logic.js';

describe('recordingBegan and clockSpan', () => {
  const secs = (n) => ({ secs: Math.floor(n), nanos: Math.round((n % 1) * 1e9) });
  const at = (server, recorded) => ({ viewdemo_offset: secs(server), real_offset: secs(recorded) });
  const round = (start, end) => ({ Completed: { start_time: start, end_time: end } });
  const span = (r, state) => clockSpan(r.Completed.start_time, r.Completed.end_time, recordingBegan(state));

  it("starts a round replayed from before the recording at the recording's own start", () => {
    // test-fixtures/ci_fixture.dem's: joined at 43.7 s of the map, recorded from 303.5 s.
    const first = round(at(43.7, 22.66), at(598.98, 295.47));
    const state = { rounds: [first], team_scores: { timeline: [[at(304.99, 1.48), 'Allies', 1]] }, current_time: at(612.23, 308.7) };
    const { startSecs, lengthSecs } = span(first, state);
    expect(startSecs).toBeCloseTo(303.53, 1);
    expect(lengthSecs).toBeCloseTo(295.45, 1);
  });

  it("isn't misled by the closing frame of an older Studio's repair, recorded at 0 s", () => {
    const [first, last] = [round(at(43.7, 22.66), at(598.98, 295.47)), round(at(604, 300.5), at(612.23, 0))];
    const state = { rounds: [first, last], team_scores: { timeline: [[at(304.99, 1.48), 'Allies', 1]] }, current_time: at(612.23, 0) };
    expect(span(first, state).startSecs).toBeCloseTo(303.51, 1);
    expect(span(last, state).lengthSecs).toBeCloseTo(8.23, 1);
  });

  it("starts a round opened before the demo told the server's clock there too", () => {
    const only = round(at(0, 0), at(1210, 40));
    expect(span(only, { rounds: [only], current_time: at(1210, 40) })).toEqual({ startSecs: 1170, lengthSecs: 40 });
  });

  it("leaves a pause out, for the server's clock stands still: one round's and the whole match's length agree", () => {
    // Recorded from 19:00, with a 3-minute pause in the second of two 5-minute rounds.
    const first = round(at(0, 0), at(1440, 300));
    const second = round(at(1440, 300), at(1740, 780));
    const state = { rounds: [first, second], current_time: at(1745, 785) };
    expect(span(first, state)).toEqual({ startSecs: 1140, lengthSecs: 300 });
    expect(span(second, state)).toEqual({ startSecs: 1440, lengthSecs: 300 });
    expect(clockSpan(at(0, 0), at(1740, 780), recordingBegan(state)).lengthSecs).toBe(600);
  });

  it("goes by the server's clock alone when the frames carry no time", () => {
    const only = round(at(0, 0), at(1210, 0));
    expect(span(only, { rounds: [only], current_time: at(1210, 0) })).toEqual({ startSecs: 0, lengthSecs: 1210 });
  });

  it('is never below zero, and reads a report with no times', () => {
    expect(clockSpan(at(300, 10), at(200, 5), 0).lengthSecs).toBe(0);
    expect(recordingBegan({ rounds: [] })).toBe(0);
  });
});

describe('team colours and labels', () => {
  it('colours known teams and falls back to white', () => {
    expect(teamColor('Allies')).toBe('#4caf50');
    expect(teamColor('Axis')).toBe('#e05252');
    expect(teamColor('Nobody')).toBe('#ffffff');
  });

  it('labels Allies as British when the match is', () => {
    const A = STRINGS.ANALYZER;
    expect(teamLabel('Allies', true)).toBe(A.BRITISH_LABEL);
    expect(teamLabel('British', false)).toBe(A.ALLIES_LABEL);
    expect(teamLabel('Axis', false)).toBe(A.AXIS_LABEL);
    expect(teamLabel('Spectators', false)).toBe(A.SPECTATORS_LABEL);
    expect(teamLabel('???', false)).toBe(A.UNASSIGNED_LABEL);
  });
});

describe('time text', () => {
  it('reads a Duration as seconds', () => {
    expect(durSecs({ secs: 3, nanos: 500000000 })).toBe(3.5);
    expect(durSecs(null)).toBe(0);
  });

  it('formats the game clock as m:ss:cc, clamping negatives', () => {
    expect(formatGameTime(75.25)).toBe('1:15:25');
    expect(formatGameTime(-4)).toBe('0:00:00');
    expect(formatGameTime(undefined)).toBe('0:00:00');
  });

  it('formatDuration is the shared durationText', () => {
    expect(formatDuration(65)).toBe(formatDuration(65));
    expect(typeof formatDuration(3700)).toBe('string');
  });
});

describe('demo duration', () => {
  // test-fixtures/ci_fixture.dem as analyze_demo_full reports it: the frames
  // play 308.70 s, the server clock it ends on reads 612.23 s.
  const fixture = {
    demo_info: { playback_time: 308.7 },
    state: { current_time: { viewdemo_offset: { secs: 612, nanos: 230000000 } } },
  };

  it('is how long the frames play, not the server clock the demo ends on', () => {
    expect(demoPlaybackSecs(fixture.demo_info)).toBeCloseTo(308.7, 2);
    expect(formatDuration(demoPlaybackSecs(fixture.demo_info))).toBe(formatDuration(308.7));
  });

  it('is unknown when the frames carry no time', () => {
    // A damaged copy whose frame times are all ~0 (playback_time 0 or 0.001).
    expect(demoPlaybackSecs({ playback_time: 0 })).toBeNull();
    expect(demoPlaybackSecs({ playback_time: 0.001 })).toBeNull();
    expect(demoPlaybackSecs({ playback_time: NaN })).toBeNull();
    expect(demoPlaybackSecs({})).toBeNull();
    expect(demoPlaybackSecs(null)).toBeNull();
  });
});

describe('player connection', () => {
  it('reads a connected player id only', () => {
    const on = { connection: { Connected: { client_id: 7 } } };
    expect(isConnected(on)).toBe(true);
    expect(playerClientId(on)).toBe(7);
    expect(isConnected({ connection: 'Disconnected' })).toBe(false);
    expect(playerClientId({ connection: null })).toBe(null);
  });
});

describe('mortalityLifespans', () => {
  const at = (s) => ({ viewdemo_offset: { secs: s, nanos: 0 } });

  it('measures each Alive-to-Dead stretch', () => {
    const m = [[at(0), 'Alive'], [at(30), 'Dead'], [at(40), 'Alive'], [at(55), 'Dead']];
    expect(mortalityLifespans(m)).toEqual([30, 15]);
  });

  // The same sequence as mortality.rs's a_second_spawn_before_a_death_keeps_the_first,
  // so Studio's report and dod-studio-cli give the same lifespan (#2251).
  it('keeps the first of two spawns before a death, as the analyzer does', () => {
    const m = [[at(10), 'Alive'], [at(12), 'Alive'], [at(20), 'Dead']];
    expect(mortalityLifespans(m)).toEqual([10]);
  });

  it('leaves out a death stamped before its spawn and measures the next life', () => {
    const m = [[at(10), 'Alive'], [at(5), 'Dead'], [at(20), 'Alive'], [at(30), 'Dead']];
    expect(mortalityLifespans(m)).toEqual([10]);
  });

  // The same sequence as mortality.rs's a_death_with_no_spawn_starts_no_life (#2251).
  it('starts no life at a death with no spawn and measures the next one', () => {
    const m = [[at(5), 'Dead'], [at(10), 'Alive'], [at(15), 'Dead']];
    expect(mortalityLifespans(m)).toEqual([5]);
  });

  // tally_lives has no Rust test of its own for these two; both sides agree
  // today, and these keep the JS from drifting (#2251).
  it('pairs only the first of two deaths with the spawn before them', () => {
    const m = [[at(0), 'Alive'], [at(10), 'Dead'], [at(20), 'Dead']];
    expect(mortalityLifespans(m)).toEqual([10]);
  });

  it('counts no life for a spawn the list ends on', () => {
    const m = [[at(0), 'Alive'], [at(10), 'Dead'], [at(20), 'Alive']];
    expect(mortalityLifespans(m)).toEqual([10]);
  });

  it('ignores a death with no spawn and an empty list', () => {
    expect(mortalityLifespans([[at(5), 'Dead']])).toEqual([]);
    expect(mortalityLifespans(null)).toEqual([]);
  });
});

describe('groupConsecutiveWeapons', () => {
  it('collapses runs and keeps order', () => {
    expect(groupConsecutiveWeapons(['Garand', 'Garand', 'Kabar', 'Garand'])).toBe('Garand x2, Kabar, Garand');
    expect(groupConsecutiveWeapons([])).toBe('');
  });
});
