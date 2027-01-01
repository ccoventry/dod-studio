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

/** Playback shorter than this is a damaged copy's frames (all ~0 s), not a
 *  length: no real demo plays under a second. */
const MIN_PLAYBACK_SECS = 1;

/** Where on the server's clock (`viewdemo_offset`) the recording began, in
 *  seconds: 0 when the frames carry no time to tell it by.
 *
 *  Each time in the report has both clocks, and the server's less the
 *  recording's own (`real_offset`) is that moment. In a POV demo a pause stops
 *  the server's clock while the recording runs on, and a round replayed from
 *  before the recording has the clock of that earlier moment: both only come
 *  out lower, so the highest is right. A time recorded in the first second
 *  tells nothing: the frame that closes an older Studio's repair is at 0 s
 *  with the server's clock of the end. `recording_began` in analysis/src/round.rs is the
 *  same rule, for the CLI. */
export function recordingBegan(state) {
  const times = [
    state.current_time,
    ...(state.chat_messages || []).map((m) => m.time),
    ...(state.team_scores?.timeline || []).map(([time]) => time),
    ...(state.rounds || []).flatMap((r) => (r.Completed ? [r.Completed.start_time, r.Completed.end_time] : [r.Active?.start_time])),
  ].filter((t) => t && durSecs(t.real_offset) >= MIN_PLAYBACK_SECS);
  return times.reduce((began, t) => Math.max(began, durSecs(t.viewdemo_offset) - durSecs(t.real_offset)), 0);
}

/** Where a stretch between two of the analysis's times (`GameTime`) starts on
 *  the server's clock, and how long it is, in seconds. What came before
 *  `began` (recordingBegan) isn't in the recording and doesn't count: the
 *  first round's own start is 0, or the moment the recorder joined. */
export function clockSpan(start, end, began) {
  const endSecs = durSecs(end.viewdemo_offset);
  const startSecs = Math.min(endSecs, Math.max(began, durSecs(start.viewdemo_offset)));
  return { startSecs, lengthSecs: endSecs - startSecs };
}

export function formatDuration(totalSecs) {
  return durationText(totalSecs);
}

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
