// The new look's highlights side with a demo of each kind, for new-highlights-side.spec.js.
// Mocked IPC only; every demo, player and clip is made up.
import { bootList } from './new-demos-list-data.js';

const DAY_MS = 86_400_000;
const NOW = Date.UTC(2026, 11, 20, 18, 0);
const RECORDER = 2;

/** A highlight at `at` seconds; `kills` are `[seconds after the first, weapon]`. */
function streak(at, kills, more = {}) {
  const times = kills.map(([after]) => at + after);
  return {
    kills: kills.map(([, weapon], i) => [Math.round(times[i] * 100), times[i], weapon]), viewdemo_times: times,
    start_tick: Math.round(times[0] * 100), end_tick: Math.round(times.at(-1) * 100), start_index: 0, end_index: kills.length - 1,
    kill_count: kills.length, target_player: 'm00cat', player_index: RECORDER, headshots: kills.map(() => 'no'), flag_tags: kills.map(() => []), victims: [],
    timeline_string: kills.map(([after, weapon], i) => (i ? `(+0:${String(Math.round(after - kills[i - 1][0])).padStart(2, '0')}) ${weapon}` : weapon)).join(', '),
    recorded_this_demo: true, steam_id: '76561198000000001', selected: false, ...more,
  };
}

function demo(name, { map, mins }, streaks, more = {}) {
  return {
    path: `D:/demos/${name}`, name, map_name: map, tickrate: 100, playback_frames: mins * 6000, is_pov: true, local_player_index: RECORDER,
    streaks, file_key: name, modified_unix_secs: 1_790_000_000, peak_packet_entities: 100, no_camera_data: false, damage: null,
    recorder_id: '76561198000000001', recorder_name: 'm00cat', teams: [], signon_maps: [map], highlights_version: 99, ...more,
  };
}

export const NAMES = {
  AVALANCHE: '2026-09-28_scrim_avalanche.dem',
  HLTV: '2026-09-21_match_donner_the_whole_evening_second_half_hltv.dem',
  DAMAGED: '2026-09-14_match_kalt.dem',
  NONE: '2026-09-07_pug_flash.dem',
};
export const PLAYERS = ['stealth', 'xX_ProSniperKillerOfDoom_Xx', '[CLAN]=TheExtremelyLongPlayerName=[CLAN]'];

const lone = { zoomed: false, quiet_before: 10, quiet_after: 10, distance: 1200 };

export const makeDemos = () => [
  demo(NAMES.AVALANCHE, { map: 'dod_avalanche', mins: 24.5 }, [
    streak(200, [[0, 'Thompson'], [2.1, 'Thompson'], [3.4, 'Thompson'], [6, 'Thompson']], { curation: 'Keep', status: 'Rendered', clipName: 'avalanche_opening_4k' }),
    streak(410, [[0, 'Scoped K98'], [0, 'Scoped K98'], [6.2, 'Scoped K98']], {
      curation: 'Keep', status: 'Captured', selected: true, headshots: ['yes', 'no', 'yes'], shots: [lone, lone, { ...lone, zoomed: true }], through: ['wall', null, null],
      notes: 'Through the doorway, then the flag',
    }),
    streak(570, [[0, 'MP40'], [1.1, 'MP40'], [2.3, 'MP40'], [3.2, 'Luger']], { curation: 'Maybe', headshots: ['no', 'yes', 'no', 'no'] }),
    streak(665, [[0, 'K98'], [3.5, 'Stick'], [3.5, 'Stick'], [9, 'Spade'], [12.2, 'Luger'], [16, 'K98'], [16, 'K98']], {
      status: 'Pending', headshots: ['yes', 'no', 'no', 'no', 'yes', 'yes', 'no'], flag_tags: [[], ['cleared_flag'], ['cleared_flag'], [], ['while_capping'], [], []],
    }),
    streak(888, [[0, 'Garand'], [8, 'Garand']]),
    streak(1051, [[0, 'K98'], [4, 'K98'], [7.9, 'Luger']], { curation: 'Skip' }),
  ]),
  demo(NAMES.HLTV, { map: 'dod_donner', mins: 45 }, PLAYERS.map((target_player, i) => streak(300 + i * 90, [[0, 'BAR'], [1, 'BAR'], [2, 'Knife']], {
    target_player, player_index: 4 + i, selected: i === 1,
  })), { is_pov: false, local_player_index: null, recorder_id: null, recorder_name: null }),
  demo(NAMES.DAMAGED, { map: 'dod_kalt', mins: 38 }, [streak(100, [[0, 'Bren'], [3, 'Bren']])], { damage: { read_up_to_secs: 600 } }),
  demo(NAMES.NONE, { map: '', mins: 20 }, []),
];

/** One half recorded in two parts, which Studio asks to group. */
export const makeHalf = () => [
  demo('half_part_1.dem', { map: 'dod_flash', mins: 12 }, [streak(100, [[0, 'K98'], [4, 'K98']]), streak(300, [[0, 'MP40'], [2, 'MP40']])]),
  demo('half_part_2.dem', { map: 'dod_flash', mins: 8 }, [streak(150, [[0, 'Garand'], [5, 'Garand']])]),
];

const uid = (d, s) => `${d.path}#${s.player_index}#${s.kills[0][0]}#${s.kills.at(-1)[0]}`;

/** The project's file: every captured or rendered highlight has a take. */
function makeProject(demos) {
  const takes = demos.flatMap((d) => d.streaks.filter((s) => ['Captured', 'Rendered'].includes(s.status)).map((s, i) => {
    const key = `session_1/take${String(i + 1).padStart(4, '0')}`;
    return [key, { uid: uid(d, s), folder: `H:/captures/${key}`, at: NOW - i * DAY_MS }];
  }));
  const each = (value) => Object.fromEntries(takes.map(([key, take]) => [key, value(take)]));
  return JSON.stringify({
    version: '1', demos, takeIndex: each((take) => [take.uid]),
    takeCaptures: each((take) => ({ captured_at: take.at, capture_mode: 'obs', capture_fps: 120, take_folder: take.folder })),
  });
}

/** Boots the shell in the new look with a project of `demos` open and its demo `name` opened.
 *  `outside`: a demo that isn't in the project, a copy of the first of them, that nobody scanned
 *  yet; `driveGone`: its drive isn't there. `match`: the one demo there is of every
 *  other one's match, not in the project. `scanned`: they have all that a scan now reads, so Studio doesn't offer to scan them again. */
export async function bootSide(page, { demos = makeDemos(), name = NAMES.AVALANCHE, scanned = false, outside = null, driveGone = false, match = null } = {}) {
  await bootList(page, { demos: [] });
  await page.evaluate(([json, other, away, hltv]) => {
    window.__reviews = [];
    Object.assign(window.__mockInvokeHandlers, {
      'plugin:dialog|open': () => 'D:/projects/WSOD.dodstudio',
      load_project_session: () => json,
      // All but a repair: none was saved next to the damaged demo, which would offer Add its repair too.
      files_exist: ({ paths }) => paths.map((path) => !/_repaired(-\d+)?\.dem$/.test(path)),
      other_demo_copies: ({ demos: asked }) => asked.map(({ path }) => (other && path !== other.path
        ? [{ path: other.path, size: 200_000_000, lengthSecs: other.playback_frames / other.tickrate, maps: other.signon_maps, scan: null, driveGone: away }] : [])),
      match_demos_of: ({ path }) => (hltv && path !== hltv.path ? [{ path: hltv.path, files: [hltv.path] }] : []),
      ...(hltv && { scan_directory: () => ({ demos: [hltv], unchanged: 0, copies: [], cancelled: false }) }),
      ...(other && { scan_directory: () => ({ demos: [other], unchanged: 0, copies: [], cancelled: false }) }),
      take_capture_states: ({ takeFolders }) => takeFolders.map(() => ({ exists: true, renders: [] })),
      locate_rendered_videos: ({ paths }) => paths,
      check_running_game: () => ({ state: 'match', pid: 1 }),
      check_engine_processes: () => true,
      start_highlight_review: ({ highlights }) => {
        window.__reviews.push(highlights.length);
        return { count: highlights.length, launched: false, pid: 1 };
      },
    });
    document.querySelector('#load-project-btn').click();
  }, [makeProject(demos), outside, driveGone, match]);
  // The offer to scan the project's demos again.
  if (!scanned) await page.locator('#themed-confirm-cancel-btn').click();
  await page.locator('#master-demo-table-body .demo-card').nth(demos.length - 1).waitFor();
  await openDemo(page, name);
}

export const openDemo = (page, name) => page.locator('#master-demo-table-body .demo-card').filter({ hasText: name }).locator('.demo-card-file').click();

/** The damaged demo and a whole copy of it on another drive, both as this version scans them. */
export function makeCopies() {
  const read = { victims: ['a', 'b', 'c'], spectated: [], shots: [], through: [] };
  const kills = [[0, 'Bren'], [3, 'Bren'], [5, 'Bren']];
  const more = { file_key: '200000000-1', lost_directory: false };
  const damaged = demo(NAMES.DAMAGED, { map: 'dod_kalt', mins: 10 }, [streak(100, kills, { ...read, curation: 'Keep', notes: 'Three on the bridge' })], {
    ...more, damage: { read_up_to_secs: 600, bytes_unread: 90_000_000, reason: 'a gap' },
  });
  const whole = demo('kalt_full.dem', { map: 'dod_kalt', mins: 38 }, [streak(100, kills, read), streak(1500, [[0, 'Garand'], [4, 'Garand']], read)], more);
  return [damaged, { ...whole, path: 'E:/old league/kalt_full.dem' }];
}
