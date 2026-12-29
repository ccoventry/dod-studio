// Made-up settings and a boot for new-settings-pages.spec.js: a PC with everything set up.
import { waitForBoot } from './fixtures.js';
import { makeDemos } from './sizing-data.js';

export const NEW_LOOK_SETTINGS = {
  new_ui: true,
  setup_dismissed: true,
  pinned_folders: [],
  hl_path: 'D:/Games/Half-Life/hl.exe',
  game_folder: 'dod_movies',
  hlae_path: 'D:/HLAE/HLAE.exe',
  ffmpeg_path: 'D:/HLAE/ffmpeg/bin/ffmpeg.exe',
  target_drives: ['D:/captures', 'E:/captures'],
  render_export_dirs: ['F:/clips'],
  resolution_width: 2560,
  resolution_height: 1440,
  capture_mode: 'frame_sequence',
  init_commands: ['cl_drawhud 0', 'mirv_fov 90'],
  custom_commands: [{ command: 'host_timescale 0.5', relation: 'Before', offset_seconds: 1.5 }],
  finish_clips_after_batch: true,
};

/** Boots the shell in the new look with `demos` demos queued. */
export async function bootNewLook(page, { settings = {}, demos = 0 } = {}) {
  await page.addInitScript(([saved, queued]) => {
    window.__saved = [];
    window.__mockInvokeHandlers = {
      get_settings: () => saved,
      save_settings: ({ settings: now }) => { window.__saved.push(now); },
      hook_dll_override_allowed: () => true,
      diagnose_executable_paths: ({ paths }) => paths.map((p) => (p ? 'ok' : 'empty')),
      diagnose_capture_output_paths: ({ paths }) => paths.map((path) => ({ path, status: 'ok', usable: true })),
      list_game_folders: () => ['dod', 'dod_movies'],
      game_folder_language_file: () => null,
      check_hlae_ffmpeg: () => ({ state: { state: 'bundled', path: 'D:/HLAE/ffmpeg/bin/ffmpeg.exe' }, usable: true, can_link: false, app_ffmpeg: 'D:/HLAE/ffmpeg/bin/ffmpeg.exe' }),
      calculate_export_pool_space: () => 1.2e12,
      get_export_pool_free_gb: () => 1117.6,
      blender_status: () => ({ blender: { exe: null, scripts: false }, maps: [], styles: [] }),
      'plugin:dialog|open': () => 'D:/demos',
      scan_directory: () => ({ demos: queued, unchanged: 0, copies: [], cancelled: false }),
      queue_match_groups: () => ({ demos: [], matches: [] }),
      scan_demo_folders: () => [],
      check_engine_processes: () => false,
      steam_state: () => 'ready',
    };
  }, [{ ...NEW_LOOK_SETTINGS, ...settings }, makeDemos(demos)]);
  await page.goto('/index.html');
  await waitForBoot(page);
  if (!demos) return;
  await page.evaluate(() => document.querySelector('#add-folder-btn').click());
  await page.locator('#master-demo-table-body tr').nth(demos - 1).waitFor();
}
