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

/** Boots the real shell with the new look on, or `on: false`, and `demos` queued. */
export async function bootList(page, { demos = makeList(), on = true } = {}) {
  await page.addInitScript(([list, newUi]) => {
    window.__mockInvokeHandlers = {
      // Set up, so no setup card takes the list's room.
      get_settings: () => ({
        pinned_folders: [], setup_dismissed: true, target_drives: ['D:/captures'], render_export_dirs: [],
        hl_path: 'C:/Games/Half-Life/hl.exe', hlae_path: 'C:/HLAE/hlae.exe', new_ui: newUi,
      }),
      diagnose_executable_paths: ({ paths }) => paths.map(() => 'ok'),
      hook_dll_override_allowed: () => true,
      check_hlae_ffmpeg: () => ({ state: {}, can_link: false }),
      blender_status: () => ({ blender: { exe: null, scripts: false }, maps: [], styles: [] }),
      'plugin:dialog|open': () => 'D:/demos',
      scan_directory: () => ({ demos: list, unchanged: 0, copies: [], cancelled: false }),
      queue_match_groups: () => ({ demos: [], matches: [] }),
      scan_demo_folders: () => [],
      crash_map_warnings: ({ demoPaths }) => demoPaths.filter((path) => path.includes('donner')).map((path) => ({
        demo_name: path, map: 'dod_donner', cause: 'Too many models.', build: 'pre-Anniversary', count: 2, last_unix_secs: 1_790_000_000,
      })),
    };
  }, [demos, on]);
  await page.goto('/index.html');
  await waitForBoot(page);
  if (!demos.length) return;
  await page.evaluate(() => document.querySelector('#add-folder-btn').click());
  await page.locator('#master-demo-table-body tr').nth(demos.length - 1).waitFor();
}
