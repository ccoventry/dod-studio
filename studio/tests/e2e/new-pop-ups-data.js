// Opens each of the app's windows in the new look, in the real app shell, for
// new-pop-ups.spec.js. A window that needs a game, a drive or a finished batch is
// opened through its own module, or filled in by hand where it only shows text.
// Every name and path is made up.
import { waitForBoot } from './fixtures.js';
import { makeDemos } from './sizing-data.js';

const GB = 1024 ** 3;

/** The queue: a two-map demo, a damaged one, one with no camera and two teams. */
function demos() {
  const [first, second, third] = makeDemos(3);
  const plain = { missing: false, damage: null, signon_maps: ['dod_anzio'] };
  return [
    { ...first, ...plain, name: 'scrim_anzio_h1.dem', path: 'D:/demos/scrim_anzio_h1.dem', signon_maps: ['dod_anzio', 'dod_flash'], teams: [{ tag: 'dicE', side: 'Allies' }, { tag: 'over', side: 'Axis' }] },
    { ...second, ...plain, name: 'scrim_avalanche.dem', path: 'D:/demos/scrim_avalanche.dem', damage: { read_up_to_secs: 507.4, frame_index: 1, byte_offset: 2433784, bytes_unread: 79927172, reason: 'a frame does not parse' }, teams: [{ tag: 'dicE', side: 'Axis' }] },
    { ...third, ...plain, name: 'pug_donner.dem', path: 'D:/demos/pug_donner.dem', no_camera_data: true, teams: [{ tag: 'jover', side: 'Allies' }] },
  ];
}

const REPORT_FILES = [
  { path: 'L/activity_20261130.md', name: 'activity_20261130.md', kind: 'activity_log', size_bytes: 4096, kept_bytes: null, modified_unix_secs: 2 },
  { path: 'D/hl.exe.5328.dmp', name: 'hl.exe.5328.dmp', kind: 'crash_dump', size_bytes: 46 * 1024 ** 2, kept_bytes: null, modified_unix_secs: 1 },
];

/** What Find by Player finds: a demo longer than an hour and one another player recorded, both
 *  of one match, and enough else to say that the line about it wraps in a small window. */
const FOUND = {
  matches: [
    { path: 'E:\\new\\final_hltv.dem', copies: [], key: '400-bbb', kind: 'inHltv', demoType: 'HLTV', map: 'dod_avalanche', lengthSecs: 7208, recorderName: null, hltvName: 'Philly HLTV', playerName: 'dicE m00cat', sameMatch: 1 },
    { path: 'E:\\new\\their_pov.dem', copies: [], key: '300-aaa', kind: 'inPov', demoType: 'POV', map: 'dod_anzio', lengthSecs: 3640, recorderName: 'jover', hltvName: null, playerName: 'm00cat', sameMatch: 1 },
    { path: 'E:\\new\\whole_hours.dem', copies: [], key: '200-ccc', kind: 'recorded', demoType: 'POV', map: 'dod_flash', lengthSecs: 7200, recorderName: 'm00cat', hltvName: null, playerName: 'm00cat' },
  ],
  demosFound: 1240, copiesSkipped: 31, fromCache: 1100, readNow: 109, inCloud: 14, unreadable: 3, unreadableExamples: [], cancelled: false, elapsedMs: 900,
};

const NOTES = '## New\n\n- **Highlight cards:** each highlight is a card with its tags. (#2370)\n- Demos on Google Drive can be copied to this PC first. (#1993)\n\n## Fixed\n\n- `ds_hud_deathmsg` keeps its size. (#710)';

const SETTING_VALUES = {
  live: true, pid: 4242, notLive: null, error: null, gameDirFound: true, defaultsOf: 'anniversary', notSettings: ['mirv_fov'],
  rows: [
    { name: 'fps_max', value: '250', protected: false, changedInGame: true, default: { value: '100.0', otherBuild: null }, differsFromDefault: true,
      stated: [{ value: '100', kind: 'config', file: 'config.cfg', line: 2 }], applies: null, batchSets: null, startSets: { value: '100', kind: 'config', file: 'config.cfg', line: 2 } },
    { name: 'volume', value: '0.8', protected: false, changedInGame: false, default: { value: '0.8', otherBuild: null }, differsFromDefault: false, stated: [], applies: null, batchSets: null },
  ],
};

/** Boots the shell with three demos queued. `on` is the new look's switch; `slow` is
 *  how many ms a command takes to answer, by its name; `project` the text of every
 *  project file, all of them on disk. */
export async function bootPopUps(page, { on = true, settings = {}, recovery = null, orphan = null, project = null, slow = {} } = {}) {
  await page.addInitScript(([list, options, reportFiles, notes, values, found]) => {
    window.__mockInvokeHandlers = {
      get_settings: () => ({
        pinned_folders: ['D:/demos'], pinned_folders_reviewed: true, setup_dismissed: true, target_drives: [], render_export_dirs: [], new_ui: options.on, ...options.settings,
      }),
      hook_dll_override_allowed: () => true,
      check_hlae_ffmpeg: () => ({ state: {}, can_link: false }),
      blender_status: () => ({ blender: { exe: null, scripts: false }, maps: [], styles: [] }),
      'plugin:dialog|open': () => 'D:/demos',
      scan_directory: () => ({ demos: list, unchanged: 0, copies: [], cancelled: false }),
      queue_match_groups: () => ({ demos: [], matches: [] }),
      scan_demo_folders: () => [],
      diagnose_executable_paths: ({ paths }) => paths.map((p) => (p ? 'ok' : 'empty')),
      check_engine_processes: () => false,
      find_installs: () => [],
      steam_state: () => 'ready',
      combine_plan: ({ clips }) => ({ stream_copy: true, total_secs: clips.length * 17, clips: clips.map((path) => ({ path, width: 2560, height: 1440, fps: '120' })) }),
      report_files: () => ({ files: reportFiles, desktop_dir: null }),
      report_versions: () => ({ studio: '0.2.1', channel: 'stable', engine: '25th Anniversary', hlae: '2.194.0', windows: 'Windows 11' }),
      setting_values: () => values,
      find_demos_by_player: () => found,
      report_check_files: ({ paths }) => ({ files: reportFiles.filter((f) => paths.includes(f.path)), missing: [] }),
      prepare_report: ({ request }) => ({ id: '3f2a9c1e00000000000000000000abcd', total_bytes: 420000, zip_path: 'R/dodstudio-report.zip', files: request.paths.map((p) => p.split('/').pop()), left_out: null }),
      discard_ready_report: () => null,
      release_history: () => ({ releases: [{ tag: 'v0.2.0', name: 'DoD Studio v0.2.0', prerelease: false, published_at: '2026-10-22T07:55:25Z', body: notes }], from_cache: false, error: null }),
      ...(options.recovery ? { check_render_autosave: () => options.recovery } : {}),
      ...(options.project ? { load_project_session: () => options.project, files_exist: ({ paths }) => paths.map(() => true) } : {}),
      ...(options.orphan ? { obs_check_orphan: () => options.orphan } : {}),
    };
    for (const [command, ms] of Object.entries(options.slow)) {
      const answer = window.__mockInvokeHandlers[command];
      window.__mockInvokeHandlers[command] = (args) => new Promise((resolve) => { setTimeout(() => resolve(answer(args)), ms); });
    }
  }, [demos(), { on, settings, recovery, orphan, project, slow }, REPORT_FILES, NOTES, SETTING_VALUES, FOUND]);
  await page.route('**/release_notes.md', (route) => route.fulfill({ status: 200, contentType: 'text/markdown', body: NOTES }));
  await page.goto('/index.html');
  await waitForBoot(page);
  await page.evaluate(() => document.querySelector('#add-folder-btn').click());
  // In the page, not in sight: Setup, a page of its own in the new look, may cover the queue.
  await page.locator('#master-demo-table-body tr').nth(2).waitFor({ state: 'attached' });
}

const press = (selector) => (page) => page.evaluate((s) => document.querySelector(s).click(), selector);

/** A question: themed_confirm.js's window with `given` (message and options). */
const ask = (given) => (page) => page.evaluate(async ({ message, options }) => {
  const { themedConfirm } = await import('/src/themed_confirm.js');
  themedConfirm(message, options);
}, given);

const MOVED = [
  { primary: 'scrim_anzio_h1.dem', secondary: 'E:/…/2026-09', title: 'E:/Demos/2026-09/scrim_anzio_h1.dem' },
  { primary: 'scrim_avalanche.dem', secondary: 'E:/…/2026-09', title: 'E:/Demos/2026-09/scrim_avalanche.dem' },
];

/** Every window by name: `[its element, how to open it, what to boot with]`. */
export const POP_UPS = {
  question: ['#themed-confirm-modal', ask({
    message: 'Move 2 takes to the Recycle Bin? They come to 76 GB.',
    options: {
      title: 'Delete 2 Takes', confirmLabel: 'Move to Recycle Bin', destructive: true,
      details: [{ primary: 'avalanche_06_6k_thompson', secondary: '38 GB · 6 kills · rendered' }, { primary: 'anzio_04_5k_bar', secondary: '38 GB · 5 kills · no finished video' }],
      footer: 'The space comes back when the Recycle Bin is emptied. The render history stays.',
    },
  })],
  answers: ['#themed-confirm-modal', async (page) => page.evaluate(async () => {
    const { askAboutMissingDemo } = await import('/src/review_missing_demos.js');
    askAboutMissingDemo({ name: 'scrim_flash.dem', path: 'D:/demos/scrim_flash.dem', foundAt: 'E:/demos/scrim_flash.dem' });
  })],
  gameOpen: ['#process-detector-modal', (page) => page.evaluate(async () => {
    const { requestProcessGuardedLaunch } = await import('/src/guarded_launch.js');
    requestProcessGuardedLaunch(() => {}, { forBatch: true });
  })],
  unsaved: ['#unsaved-changes-modal', (page) => page.evaluate(async () => {
    const { fillUnsavedPrompt } = await import('/src/unsaved_prompt_dom.js');
    fillUnsavedPrompt({ closing: true, projectPath: 'D:/projects/monday_movie.dodstudio', needsCopy: false });
    document.querySelector('#unsaved-changes-modal').style.display = 'flex';
  })],
  removeDemos: ['#clear-all-modal', (page) => page.evaluate(() => {
    document.querySelector('#clear-all-summary').textContent = '2 of these 3 demos have work in this project: 4 marks, 1 note.';
    document.querySelector('#clear-all-target').textContent = 'Save writes to monday_movie.dodstudio.';
    document.querySelector('#clear-all-modal').style.display = 'flex';
  })],
  recovery: ['#render-recovery-modal', async () => {}, { recovery: { source_folder: 'D:\\DoD_Captures_2026\\dodstudio_dod_avalanche_chain_01_b0\\take0000\\all', completed_count: 4, pending_count: 5 } }],
  obsRecording: ['#themed-confirm-modal', async () => {}, {
    settings: { capture_mode: 'obs' }, orphan: { recording: true, ours: true, directory: 'D:\\DoD_Captures_2026\\dodstudio_dod_avalanche_chain_01_b0\\take0000\\all' },
  }],
  movedDemos: ['#moved-demos-modal', (page) => page.evaluate(async (entries) => {
    const { askMovedDemos } = await import('/src/moved_demos_dialog.js');
    askMovedDemos(entries, { title: '2 demos have moved', message: 'The same demos were found in another folder. Use them there?', cancelLabel: 'Not now' });
  }, MOVED)],
  localCopies: ['#local-copies-modal', (page) => page.evaluate(async (gb) => {
    const { askLocalCopies } = await import('/src/local_copies_dialog.js');
    askLocalCopies({
      demos: [{ path: 'H:/My Drive/demos/scrim_anzio_h1.dem', bytes: 0.4 * gb }, { path: 'H:/My Drive/demos/pug_donner.dem', bytes: 0.3 * gb }],
      folder: 'D:/demos', pickFolder: async () => null,
      roomOf: async () => ({ exists: true, on_google_drive: false, needed_bytes: 0.7 * gb, free_bytes: 410 * gb, headroom_bytes: gb }),
    });
  }, GB)],
  copying: ['#local-copies-modal', (page) => page.evaluate(async (gb) => {
    const { showCopyProgress } = await import('/src/local_copies_dialog.js');
    showCopyProgress(2, { onCancel: () => {} }).update({ step: 'copying', file: 'scrim_anzio_h1.dem', demo: 1, demos: 2, done_bytes: 0.3 * gb, total_bytes: 0.7 * gb });
  }, GB)],
  whichDemo: ['#analyzer-choice-modal', (page) => page.evaluate(async () => {
    const { askAnalyzerDemo } = await import('/src/analyzer_demo_choice_dialog.js');
    askAnalyzerDemo(['D:/demos/scrim_anzio_h1.dem', 'D:/demos/scrim_avalanche.dem', 'D:/demos/pug_donner.dem']);
  })],
  movieCopy: ['#movie-copy-modal', (page) => page.evaluate(async (gb) => {
    const { createMovieCopy } = await import('/src/movie_copy_ui.js');
    createMovieCopy({
      getHlPath: () => 'C:/Games/Half-Life/hl.exe', onDone: async () => {},
      ipc: {
        movieCopyPlan: async () => ({ existing: ['dod'], default_name: 'dod_movies', files: 3880, bytes: 2 * gb, demo_files: 40, demo_bytes: 3 * gb, headroom_bytes: gb, free_bytes: 410 * gb }),
        startMovieCopy: async () => {}, cancelMovieCopy: async () => {},
      },
    }).open();
  }, GB)],
  pinnedFolders: ['#pinned-review-modal', async () => {}, { settings: { pinned_folders_reviewed: false, pinned_folders: ['D:/demos', 'E:/Demos/2026-09'] } }],
  rescan: ['#rescan-recent-modal', (page) => page.evaluate(() => {
    const row = (name, detail) => `<li class="rescan-recent-row"><span class="rescan-recent-name">${name}</span><span class="rescan-recent-detail">${detail}</span><button class="rescan-recent-skip">Skip</button></li>`;
    document.querySelector('#rescan-recent-message').textContent = 'These projects hold demos that an older DoD Studio scanned.';
    document.querySelector('#rescan-recent-list').innerHTML = row('monday_movie.dodstudio', '12 demos · About 2 min') + row('league.dodstudio', '4 demos · About 40 s');
    document.querySelector('#rescan-recent-total').textContent = 'Total: about 3 min.';
    document.querySelector('#rescan-recent-modal').style.display = 'flex';
  })],
  combine: ['#combine-modal', async (page) => {
    await press('#combine-open-btn')(page);
    await page.evaluate(() => {
      window.__mockInvokeHandlers['plugin:dialog|open'] = () => ['F:/clips/avalanche_06_6k_thompson.mov', 'F:/clips/flash_01_4k_thompson.mov', 'F:/clips/montage_intro.mov'];
    });
    await page.locator('#combine-add-files-btn').click();
    await page.locator('#combine-list .combine-row').nth(2).waitFor();
  }],
  takePictures: ['#take-sheet-modal', (page) => page.evaluate(() => {
    const modal = document.querySelector('#take-sheet-modal');
    const picture = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='320' height='180'%3E%3Crect width='320' height='180' fill='%23456'/%3E%3C/svg%3E";
    modal.querySelector('.take-sheet-title').textContent = 'avalanche_06_6k_thompson';
    modal.querySelector('.take-sheet-status').textContent = 'Nine frames across the take, 24 s.';
    modal.querySelector('.take-sheet-grid').innerHTML = Array.from({ length: 9 }, (_, i) => `<figure><img src="${picture}" alt=""><figcaption>${i * 3}.0 s · frame ${i * 360}</figcaption></figure>`).join('');
    modal.style.display = 'flex';
  })],
  settingValues: ['#setting-values-modal', press('#setting-values-btn')],
  errorLog: ['#render-error-log-modal', (page) => page.evaluate(() => {
    document.querySelector('#render-error-log-body').textContent = 'Error while opening encoder for output stream #0:0\nmaybe incorrect parameters such as bit_rate, rate, width or height';
    document.querySelector('#render-error-log-modal').style.display = 'flex';
  })],
  needsAttention: ['#queue-attention-modal', press('#queue-attention-review-btn')],
  // Clips' question before a capture, with HLAE wrong and both folders missing.
  captureNeeds: ['#clips-needs-modal', (page) => page.evaluate(async () => {
    const { askForMissing } = await import('/src/capture_needs.js');
    const { RUN } = await import('/src/clips_page_logic.js');
    askForMissing({ mode: RUN.CAPTURE_AND_RENDER, label: 'Capture and render 12 clips', run: () => {}, onlyCapture: () => {} });
  }), { settings: { hl_path: 'C:/Half-Life/hl.exe', hlae_path: 'C:/HLAE/notepad.exe' } }],
  findByPlayer: ['#find-by-player-modal', press('#find-by-player-btn')],
  foundByPlayer: ['#find-by-player-modal', async (page) => {
    await press('#find-by-player-btn')(page);
    await page.locator('#find-by-player-query').fill('m00cat');
    await page.locator('#find-by-player-search-btn').click();
    await page.locator('#find-by-player-body tr').nth(1).waitFor();
  }],
  teams: ['#teams-modal', press('#teams-btn')],
  update: ['#update-modal', (page) => page.evaluate(() => {
    document.querySelector('#update-modal').style.display = 'flex';
    document.querySelector('#update-progress-container').style.display = 'block';
    document.querySelector('#update-progress-bar').value = 42;
    document.querySelector('#update-status-text').textContent = 'Downloading the update: 41 MB of 96 MB';
  })],
  about: ['#about-modal', press('#about-menu-btn')],
  whatsNew: ['#whats-new-modal', press('#whats-new-menu-btn')],
  report: ['#report-modal', press('#report-menu-btn')],
  reportReady: ['#report-modal', async (page) => {
    await press('#report-menu-btn')(page);
    await page.locator('#report-files li').nth(1).waitFor();
    await page.locator('#report-description').fill('It froze on dod_anzio');
    await page.locator('#report-send-btn').click();
    await page.locator('#report-ready').waitFor();
  }],
};

/** Opens `name` and answers its window. */
export async function openPopUp(page, name) {
  const [selector, open] = POP_UPS[name];
  await open(page);
  const popUp = page.locator(selector);
  await popUp.waitFor();
  return popUp;
}

/** Swaps every file name and folder a window shows for a long one with nothing to break
 *  a line at, as real ones often are. */
export const stretchNames = (popUp) => popUp.evaluate((modal) => {
  const name = `scrim_${'avalanche_'.repeat(12)}h1.dem`;
  const folder = `D:\\DoD_Captures_2026\\${'dodstudio_dod_avalanche_chain_01_'.repeat(3)}\\take0000\\all`;
  const walk = document.createTreeWalker(modal, NodeFilter.SHOW_TEXT);
  let stretched = 0;
  while (walk.nextNode()) {
    const { data } = walk.currentNode;
    const long = data.replace(/[A-Z]:[\\/][^\s,]*|\b\w+_\w*(?:\.\w+)?/g, (found) => (found[1] === ':' ? folder : name));
    if (long !== data) {
      walk.currentNode.data = long;
      stretched += 1;
    }
  }
  return stretched;
});

/** Repeats the last row of every list and table a window shows, as a big project fills
 *  them. Answers how many it filled. */
export const fillLists = (popUp) => popUp.evaluate((modal) => {
  const rows = '.themed-confirm-detail, .moved-demos-list > *, .pinned-review-list > *, .rescan-recent-row, .combine-row, .report-file, .analyzer-choice-demo, .find-by-player-folders li, .whats-new-version, tbody tr';
  const lists = new Set([...modal.querySelectorAll(rows)].map((row) => row.parentElement));
  for (const list of lists) {
    for (let i = 0; i < 12; i += 1) list.append(list.lastElementChild.cloneNode(true));
  }
  return lists.size;
});

/** Shows one message of each kind in the corner. */
export const showMessages = (page) => page.evaluate(async () => {
  const { showToast } = await import('/src/toast.js');
  const action = (label) => ({ action: { label, onClick: () => {} }, sticky: true });
  showToast('Scan complete (12 demos found)', 'success', 60000);
  showToast('Status set to Captured by hand.', 'info', 60000, action('Undo'));
  showToast('3 missing demos were found in another folder.', 'warning', 60000, action('Use all found copies'));
  showToast("Couldn't delete the take: the file is open in another program.", 'error', 60000);
});
