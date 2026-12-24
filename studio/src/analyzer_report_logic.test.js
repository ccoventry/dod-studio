import { describe, it, expect } from 'vitest';
import { STRINGS } from './strings.js';
import {
  teamColor, teamLabel, durSecs, formatGameTime, formatDuration, demoPlaybackSecs,
  isConnected, playerClientId, mortalityLifespans, groupConsecutiveWeapons,
} from './analyzer_report_logic.js';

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
