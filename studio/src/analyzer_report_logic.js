// analyzer_report_logic.js
// Pure helpers of the Demo Analyzer's report tabs: team colours and labels,
// durations, clock text, mortality spans. No DOM, no Tauri: the web
// analyzer shares them (#238) and Vitest pins their output.

import { ANALYZER_STRINGS as STRINGS } from './strings/analyzer.js';
import { durationText } from './time_format.js';

const TEAM_COLORS = {
  Allies: '#4caf50',
  British: '#daa520',
  Axis: '#e05252',
  Spectators: '#cccc33',
  Unassigned: '#aaaaaa',
};

// ── Small formatting helpers ─────────────────────────────────────────────────

export function teamColor(team) { return TEAM_COLORS[team] || '#ffffff'; }

export function teamLabel(team, alliesAreBritish) {
  if (team === 'Allies' || team === 'British') return alliesAreBritish ? STRINGS.ANALYZER.BRITISH_LABEL : STRINGS.ANALYZER.ALLIES_LABEL;
  if (team === 'Axis') return STRINGS.ANALYZER.AXIS_LABEL;
  if (team === 'Spectators') return STRINGS.ANALYZER.SPECTATORS_LABEL;
  return STRINGS.ANALYZER.UNASSIGNED_LABEL;
}

export function durSecs(d) { return d ? (d.secs || 0) + (d.nanos || 0) / 1e9 : 0; }

export function formatDuration(totalSecs) {
  return durationText(totalSecs);
}

/** Playback shorter than this is a damaged copy's frames (all ~0 s), not a
 *  length: no real demo plays under a second. */
const MIN_PLAYBACK_SECS = 1;

/** How long the demo plays in the game's demo player, in seconds, or null
 *  when its frames carry no time (a damaged copy whose frame times are all
 *  ~0). It is `demo_info.playback_time`, the frames' own clock, never the
 *  server clock (`svc_time`) the demo ends on: that one counts from the map's
 *  start, so it overshoots by however long the server ran before the
 *  recording began (37:43 for a 36:45 scrim), and a demo that spans a map
 *  change or reconnect ends on the new map's clock (0:52 for a 21:32 POV
 *  demo). */
export function demoPlaybackSecs(demoInfo) {
  const secs = demoInfo && demoInfo.playback_time;
  return Number.isFinite(secs) && secs >= MIN_PLAYBACK_SECS ? secs : null;
}

export function formatGameTime(totalSecs) {
  totalSecs = Math.max(0, totalSecs || 0);
  const m = Math.floor(totalSecs / 60);
  const s = Math.floor(totalSecs % 60);
  const cc = Math.floor((totalSecs - Math.floor(totalSecs)) * 100);
  return `${m}:${String(s).padStart(2, '0')}:${String(cc).padStart(2, '0')}`;
}

export function isConnected(player) {
  return player.connection && typeof player.connection === 'object' && 'Connected' in player.connection;
}

export function playerClientId(player) {
  return isConnected(player) ? player.connection.Connected.client_id : null;
}

/**
 * Each life's length in seconds, from a player's cached `mortality` changes:
 * each death is paired with the spawn before it. The rules are the analyzer's
 * (`tally_lives` in analysis/src/mortality.rs), so Studio's report and
 * dod-studio-cli agree (#2251): a second spawn before a death keeps the first,
 * a death with no spawn starts no life, and a death stamped before its spawn
 * is left out. The analyzer's list alternates Alive and Dead today, so these
 * rules keep the two implementations in step rather than changing any report.
 */
export function mortalityLifespans(mortality) {
  if (!mortality || mortality.length === 0) return [];
  const spans = [];
  let aliveAt = null;
  for (const change of mortality) {
    const [time, state] = change;
    const secs = durSecs(time.viewdemo_offset);
    if (state === 'Alive') aliveAt ??= secs;
    else if (state === 'Dead' && aliveAt !== null) {
      if (secs >= aliveAt) spans.push(secs - aliveAt);
      aliveAt = null;
    }
  }
  return spans;
}

export function groupConsecutiveWeapons(names) {
  const parts = [];
  let i = 0;
  while (i < names.length) {
    let j = i;
    while (j + 1 < names.length && names[j + 1] === names[i]) j++;
    const count = j - i + 1;
    parts.push(count > 1 ? `${names[i]} x${count}` : names[i]);
    i = j + 1;
  }
  return parts.join(', ');
}
