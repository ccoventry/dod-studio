// The new look's Demos list with a demo of each kind, for new-demos-list.spec.js.
// Mocked IPC only; every demo is made up.
import { waitForBoot } from './fixtures.js';
import { makeStreak } from './sizing-data.js';

const DAY = 86_400;
const keep = { curation: 'Keep' };
const seen = { curation: 'Skip' };

/** One demo of `mins` minutes at 100 frames a second, with a highlight per entry of `marks`. */
function demo(n, name, { map_name, mins }, marks, extra = {}) {
  const path = `D:/demos/${name}`;
  return {
    path, name, map_name, tickrate: 100, playback_frames: mins * 6000, is_pov: true, local_player_index: 2,
    streaks: marks.map((mark, i) => ({ ...makeStreak(i, path), start_index: 0, end_index: 2, player_index: 2, ...mark })),
    file_key: `k${n}`, modified_unix_secs: 1_790_000_000 - n * DAY, peak_packet_entities: 100, no_camera_data: false,
    damage: null, recorder_id: '1', recorder_name: 'm00cat', teams: [], signon_maps: [map_name], highlights_version: 99,
    ...extra,
  };
}

export const NAMES = {
  AVALANCHE: '2026-09-28_scrim_avalanche.dem',
  LONG: '2026-09-21_pug_donner_the_whole_evening_second_half_part_two.dem',
  HLTV: '2026-09-14_match_kalt.dem',
  MISSING: '2026-09-07_match_lennon2.dem',
  TWO_MAPS: '2026-09-01_cup_two_maps.dem',
  SINGLES: '2026-08-30_public_flash.dem',
};

export const makeList = () => [
  demo(0, NAMES.AVALANCHE, { map_name: 'dod_avalanche', mins: 24.5 }, [
    { status: 'Captured', ...keep }, { status: 'Rendered', ...keep }, { headshots: ['no', 'yes'] }, {}, seen,
  ]),
  demo(1, NAMES.LONG, { map_name: 'dod_donner', mins: 20 }, [{ selected: true }, {}, {}], { recorder_id: '2', recorder_name: 'Brain' }),
  demo(2, NAMES.HLTV, { map_name: 'dod_kalt', mins: 75 }, [keep, {}], { is_pov: false, local_player_index: null, recorder_id: null, recorder_name: null }),
  demo(3, NAMES.MISSING, { map_name: 'dod_lennon2', mins: 38 }, [{}, {}], { missing: true }),
  demo(4, NAMES.TWO_MAPS, { map_name: 'dod_anzio', mins: 55 }, [{ ...seen }], { signon_maps: ['dod_anzio', 'dod_lennon'], damage: { read_up_to_secs: 600 } }),
  demo(5, NAMES.SINGLES, { map_name: 'dod_flash', mins: 18 }, [{ kill_count: 1 }]),
];

/** One half recorded in two parts, which Studio asks to group. */
export const makeHalf = () => [
  demo(0, 'half_part_1.dem', { map_name: 'dod_flash', mins: 12 }, [{}, {}]),
  demo(1, 'half_part_2.dem', { map_name: 'dod_flash', mins: 8 }, [{}]),
];

/** Boots the real shell with the new look on and `demos` queued; `half` offers
 *  them as one half in parts, `free` is the capture folders' free bytes, and
 *  `vegasScripts` the rows of the Add Scripts to VEGAS… window. */
export async function bootList(page, { demos = makeList(), half = false, free = 512_000_000_000, gameRuns = false, vegasScripts = [] } = {}) {
  await page.addInitScript(([list, oneHalf, freeBytes, waits, scripts]) => {
    window.__mockInvokeHandlers = {
      // Set up, so no setup card takes the list's room.
      get_settings: () => ({
        pinned_folders: [], setup_dismissed: true, target_drives: ['D:/captures'], render_export_dirs: [],
        hl_path: 'C:/Games/Half-Life/hl.exe', hlae_path: 'C:/HLAE/hlae.exe', new_ui: true,
      }),
      diagnose_executable_paths: ({ paths }) => paths.map(() => 'ok'),
      hook_dll_override_allowed: () => true,
      check_hlae_ffmpeg: () => ({ state: {}, can_link: false }),
      blender_status: () => ({ blender: { exe: null, scripts: false }, maps: [], styles: [] }),
      'plugin:dialog|open': () => 'D:/demos',
      scan_directory: () => ({ demos: list, unchanged: 0, copies: [], cancelled: false }),
      calculate_export_pool_space: () => freeBytes,
      queue_match_groups: () => ({
        demos: [], matches: [],
        split_halves: oneHalf ? [{
          paths: list.map((d) => d.path), map: 'dod_flash', recorder: '1', recorder_name: 'm00cat', server: 'A server', confidence: 'Strong', reason: 'test',
        }] : [],
      }),
      scan_demo_folders: () => [],
      vegas_scripts_status: () => ({ folder: 'D:/Docs/Vegas Script Menu', scripts }),
      catch_up_unwatched_batches: () => ({ batches: [], waiting_for_game: waits }),
      crash_map_warnings: ({ demoPaths }) => demoPaths.filter((path) => path.includes('donner')).map((path) => ({
        demo_name: path, map: 'dod_donner', cause: 'Too many models.', build: 'pre-Anniversary', count: 2, last_unix_secs: 1_790_000_000,
      })),
    };
  }, [demos, half, free, gameRuns, vegasScripts]);
  await page.goto('/index.html');
  await waitForBoot(page);
  if (!demos.length) return;
  await page.evaluate(() => document.querySelector('#add-folder-btn').click());
  await page.locator('#master-demo-table-body tr').nth(demos.length - 1).waitFor();
}
