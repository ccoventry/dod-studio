// The new look's Clips page with a clip in each state, for new-clips-page.spec.js.
// Mocked IPC only; every demo, player and clip is made up.
import { expect } from './fixtures.js';
import { pressMenuButton } from './menu_press.js';
import { bootList } from './new-demos-list-data.js';

const DAY_MS = 86_400_000;
const NOW = Date.UTC(2026, 11, 20, 18, 0);

/** A highlight at `at` seconds with a kill by each of `weapons`, 4 seconds apart. */
function streak(at, weapons, more = {}) {
  const kills = weapons.map((weapon, i) => [at * 100 + i * 400, at + i * 4, weapon]);
  return {
    start_tick: kills[0][0], end_tick: kills.at(-1)[0], target_player: 'm00cat', player_index: 2, kill_count: kills.length,
    kills, viewdemo_times: kills.map(([, time]) => time), headshots: [], victims: [], timeline_string: weapons.join(', '),
    recorded_this_demo: true, steam_id: '76561198000000001', selected: false, ...more,
  };
}

function demo(name, map_name, streaks, more = {}) {
  return {
    path: `D:/demos/${name}.dem`, name: `${name}.dem`, map_name, tickrate: 100, playback_frames: 200_000, is_pov: true, local_player_index: 2,
    streaks, file_key: name, modified_unix_secs: 1_790_000_000, peak_packet_entities: 100, no_camera_data: false, damage: null,
    recorder_id: '76561198000000001', recorder_name: 'm00cat', teams: [], signon_maps: [map_name], highlights_version: 99, ...more,
  };
}

const keep = { curation: 'Keep' };
const of = (weapon, n) => Array(n).fill(weapon);

/** One clip of each kind the page draws. */
export const makeDemos = () => [
  demo('2026-09-28_scrim_avalanche', 'dod_avalanche', [
    streak(852, [...of('Thompson', 4), 'Grenade', 'Colt'], { ...keep, status: 'Rendered', clipName: 'avalanche_opening_6k' }),
    streak(291, [...of('K98', 3), 'Luger'], { ...keep, status: 'Captured' }),
    // No clip: nothing was decided about it.
    streak(400, of('K98', 2)),
  ]),
  demo('2026-09-28_scrim_anzio', 'dod_anzio', [
    streak(782, [...of('BAR', 4), 'Colt'], { ...keep, status: 'Captured', notes: 'Through the window, then the flag' }),
    streak(1075, of('Garand', 3), keep),
  ]),
  demo('2026-09-21_pug_flash_the_whole_evening_second_half_part_two', 'dod_flash', [
    streak(665, of('MP40', 5), { ...keep, selected: true }),
    streak(200, of('Thompson', 4), { curation: 'Maybe', status: 'Captured' }),
    streak(1200, of('MP40', 3), { curation: 'Skip', status: 'Captured' }),
  ].map((s) => ({ ...s, target_player: 'Brain' })), { recorder_id: '76561198000000002', recorder_name: 'Brain' }),
  demo('2026-09-14_match_kalt', 'dod_kalt', [
    streak(1300, of('Spring', 6), { ...keep, start_index: 1, end_index: 5, kill_count: 5, status: 'Captured', target_player: 'stealth' }),
  ], { is_pov: false, local_player_index: null, recorder_id: null, recorder_name: null }),
];

/** A highlight's id, as take_index.js makes it. */
export const uid = (d, s) => `${d.path}#${s.player_index}#${s.kills[0][0]}#${s.kills.at(-1)[0]}`;

/** Every captured or rendered highlight's take: `session_1/take0001` and up. */
function takesOf(demos) {
  const taken = demos.flatMap((d) => d.streaks.filter((s) => ['Captured', 'Rendered'].includes(s.status)).map((s) => [d, s]));
  return taken.map(([d, s], i) => {
    const key = `session_1/take${String(i + 1).padStart(4, '0')}`;
    return { key, uid: uid(d, s), folder: `H:/captures/${key}`, at: NOW - i * DAY_MS, rendered: s.status === 'Rendered' };
  });
}

/** Older takes of the clip that has take0003 (new-clips-page.spec.js's): one with two
 *  videos, the last of them lost, and one whose folder is deleted. */
export function makeOlderTakes(demos = makeDemos()) {
  const { uid: clip } = takesOf(demos).find(({ key }) => key === 'session_1/take0003');
  const of = (n, more) => ({ key: `session_0/take${n}`, uid: clip, folder: `H:/captures/session_0/take${n}`, ...more });
  const settings = (width, height) => ({ width, height, fov: 90, hook: 'bundled', before: 5, after: 1, lines: ['hud_draw 0'], commands: [], hash: 'v1', app_version: '0.3.0' });
  const render = (at, name) => ({ started_unix_ms: at, stream: 'all', codec: 'prores_422', fps: 120, output_path: `E:/clips/${name}.mov`, output_size_bytes: 1_520_000_000 });
  return [
    of('0007', { at: NOW - 12 * DAY_MS, settings: settings(1920, 1080), renders: [render(NOW - 11 * DAY_MS, 'anzio_5k_lost'), render(NOW - 10 * DAY_MS, 'anzio_5k_v2')] }),
    of('0001', { at: NOW - 20 * DAY_MS, mode: 'frame_sequence', fps: 300 }),
  ];
}

/** The project's file. `older` are takes besides each clip's own (makeOlderTakes()). */
export function makeProject(demos = makeDemos(), older = []) {
  const takes = [...takesOf(demos), ...older];
  const each = (value) => Object.fromEntries(takes.map((take) => [take.key, value(take)]));
  return JSON.stringify({
    version: '1', demos,
    takeIndex: each((take) => [take.uid]),
    takeCaptures: each((take) => ({ captured_at: take.at, capture_mode: take.mode ?? 'obs', capture_fps: take.fps ?? 120, take_folder: take.folder, settings: take.settings })),
    takeRenders: Object.fromEntries(takes.filter((take) => take.rendered || take.renders)
      .map((take) => [take.key, take.renders ?? [{ started_unix_ms: take.at, stream: 'all', codec: 'prores_422', fps: 120, output_path: `E:/clips/${take.key}.mov` }]])),
  });
}

/** A row of the render list for the take `n` of makeProject(). */
export const job = (n, more = {}) => ({
  id: String(n), name: `take000${n}`, stream: 'all', stream_folder: 'all', frames: 1200, date: '2026-12-20', status: 'Queued', speed: '', progress: 0,
  error_log: null, settings_summary: 'ProRes @ 120fps', output_path: '', output_size_bytes: null, take_folder: `H:/captures/session_1/take000${n}`,
  take_key: `session_1/take000${n}`, codec_id: 'prores_422', custom_codec_args: '', skip_available: false, history: [], ...more,
});

/** Boots the shell in the new look with a project open, on its Clips page. `jobs` are the
 *  render list's rows; `gameRuns`: a game may still capture a batch from before;
 *  `settings` and `exportDir` ('' for none) what is set; `gone` the take folders and
 *  videos that aren't on the disk. */
export async function bootClips(page, { project = makeProject(), jobs = [], gameRuns = false, settings = {}, exportDir = 'E:/clips', gone = [] } = {}) {
  await bootList(page, { demos: [], gameRuns, settings });
  await page.evaluate(([json, clipFolder, lost]) => {
    // The backend's list: a take queued by its folder is in it from then on.
    const list = [];
    Object.assign(window.__mockInvokeHandlers, {
      'plugin:dialog|open': () => 'D:/projects/WSOD.dodstudio',
      load_project_session: () => json,
      files_exist: ({ paths }) => paths.map(() => true),
      take_capture_states: ({ takeFolders }) => takeFolders.map((folder) => ({ exists: !lost.includes(folder), renders: [] })),
      take_folder_sizes: ({ takeFolders }) => takeFolders.map((folder) => (lost.includes(folder) ? null : 7.5 * 1024 ** 3)),
      changed_demos: () => [],
      locate_missing_demos: () => [],
      steam_state: () => 'ready',
      locate_rendered_videos: ({ videos }) => videos.map((video) => (lost.includes(video.path) ? null : video.path)),
      get_render_jobs: () => list,
      queue_render_batch: ({ payload }) => {
        payload.render_directories.forEach((folder) => {
          list.push({ id: `q${list.length}`, status: 'Queued', take_folder: folder, take_key: folder.split('/').slice(-2).join('/') });
        });
        return { total: payload.render_directories.length, clears: 0, batches_ended: 0, cancels: 0 };
      },
      diagnose_capture_output_paths: ({ paths }) => paths.map((path) => ({ path, usable: true, status: 'ok' })),
    });
    if (clipFolder) {
      document.querySelector('#render-export-dir-input').value = clipFolder;
      document.querySelector('#add-render-export-dir-btn').click();
    }
    document.querySelector('#load-project-btn').click();
  }, [project, exportDir, gone]);
  // The offer to scan the project's demos again.
  await page.locator('#themed-confirm-cancel-btn').click();
  if (jobs.length) await sendJobs(page, jobs);
  await page.locator('.shell-sidebar .shell-item[data-page="clips"]').click();
  await expect(page.locator('.clips-page')).toBeVisible();
}

/** The backend's word on the render list, which it sends at each change. */
export const sendJobs = (page, jobs) => page.evaluate((list) => window.__mockEmit('render_jobs_snapshot', list), jobs);

/** Opens a clip's ⋯ menu. */
export const openMenu = (clip) => pressMenuButton(clip.locator('.clip-more'));
