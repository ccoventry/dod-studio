// Demos for the tests of copies of one recording (#1963): scanned by this
// version, one highlight per entry of `ks`, each a number naming a run of
// three kills. The same number in two demos of one recorder is the same highlight.

import { HIGHLIGHTS_VERSION } from '../scan_version.js';

export const RECORDER = '76561197972576011';

export const highlightOf = (k, extra = {}) => {
  const secs = [100 * k, 100 * k + 4.5, 100 * k + 9.25];
  return {
    steam_id: RECORDER, target_player: 'm00cat', player_index: 4, status: 'None', selected: false,
    kills: secs.map((s) => [Math.round(s * 392), s, 'K98']),
    victims: secs.map((_, i) => `victim ${k}.${i}`),
    viewdemo_times: secs, spectated: [], headshots: [], flag_tags: [], shots: [], through: [],
    kill_count: 3, start_index: 0, end_index: 2, ...extra,
  };
};

export const demoOf = (name, ks, extra = {}) => ({
  path: `C:\\demos\\${name}.dem`, name: `${name}.dem`, file_key: `key-${name}`, is_pov: true, recorder_id: RECORDER,
  map_name: 'dod_anzio', signon_maps: ['dod_anzio'], teams: [], tickrate: 392, playback_frames: 100000,
  modified_unix_secs: 1700000000, no_camera_data: false, damage: null, lost_directory: false, highlights_version: HIGHLIGHTS_VERSION,
  streaks: ks.map((k) => (typeof k === 'number' ? highlightOf(k) : k)), ...extra,
});
