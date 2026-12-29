// Boots the real app shell (index.html + main.js) against the mocked IPC and
// checks the wiring main.js does at startup: settings land in the modules that
// own them, and the app-wide listeners are in place. Every other spec drives
// one pane in its own harness, so this is the one that notices a main.js
// wiring slip (#683).
import { test, expect, waitForBoot } from './fixtures.js';
import { trackRequests } from './boot_requests.js';
import { demoOf } from '../../src/test_fixtures/recording_copies.js';

const GIB = 1024 ** 3;

test.beforeEach(async ({ page }) => {
  await page.addInitScript((gib) => {
    window.__mockInvokeHandlers = {
      get_settings: () => ({
        pinned_folders: ['D:/demos'],
        target_drives: ['E:/caps'],
        render_export_dirs: ['F:/clips'],
        analyzer_explorer_width: 300,
      }),
      calculate_export_pool_space: () => 10 * gib,
      system_memory_bytes: () => 16 * gib,
    };
  }, GIB);
});

test('boots and wires settings into the folder pools', async ({ page }) => {
  const errors = [];
  page.on('pageerror', (err) => errors.push(err.message));
  await page.goto('/index.html');
  await waitForBoot(page);

  await expect(page.locator('#export-pool-free-indicator')).toContainText('10.0');
  await expect(page.locator('#config-scan-workers-hint')).toContainText('16');
  const values = (sel) => page.locator(`${sel} input`).evaluateAll((els) => els.map((e) => e.value));
  await expect.poll(() => values('#target-drive-list')).toEqual(['E:/caps']);
  await expect.poll(() => values('#render-export-dir-list')).toEqual(['F:/clips']);

  // A typed folder is added on Add and saved with the pinned folder kept.
  await page.evaluate(() => { document.querySelector('#drive-path-input').value = 'G:/more'; });
  await page.evaluate(() => document.querySelector('#add-drive-btn').click());
  await expect.poll(() => values('#target-drive-list')).toEqual(['E:/caps', 'G:/more']);
  const saved = await page.evaluate(() => window.__mockInvocations
    .map((c) => JSON.stringify(c.args ?? null))
    .filter((a) => a.includes('G:/more') && a.includes('D:/demos')).length);
  expect(saved).toBeGreaterThan(0);

  // Any uncaught error already fails the test (fixtures.js); this names the
  // wiring slips main.js can make, for a clearer message.
  expect(errors.filter((m) => /before initialization|is not defined|is not a function/.test(m))).toEqual([]);
});

test('a new install finishes clips by itself, and the strip says what that still needs (#440)', async ({ page }) => {
  await page.addInitScript(() => {
    Object.assign(window.__mockInvokeHandlers, {
      get_settings: () => ({ setup_dismissed: true, finish_clips_after_batch: true }),
      render_ffmpeg_found: ({ ffmpegPath }) => ffmpegPath === 'C:/ffmpeg/ffmpeg.exe',
    });
  });
  await page.goto('/index.html');
  await waitForBoot(page);
  const finish = page.locator('#capture-summary-strip [data-part="finish"]');
  await expect(finish).toHaveText('Finish: needs FFmpeg and an export folder');

  // Picked in Configuration or Setup: both fill this field and send a change.
  await page.evaluate(() => {
    const input = document.querySelector('#ffmpeg-override-path-input');
    input.value = 'C:/ffmpeg/ffmpeg.exe';
    input.dispatchEvent(new Event('change'));
  });
  await expect(finish).toHaveText('Finish: needs an export folder');
  await page.evaluate(() => {
    document.querySelector('#render-export-dir-input').value = 'F:/clips';
    document.querySelector('#add-render-export-dir-btn').click();
  });
  await expect(finish).toHaveText(/^Finish: ProRes 422/);
});

test('an install that already exists keeps finishing off, through a save too (#440)', async ({ page }) => {
  await page.addInitScript(() => {
    Object.assign(window.__mockInvokeHandlers, {
      get_settings: () => ({ setup_dismissed: true, finish_clips_after_batch: false }),
      render_ffmpeg_found: () => false,
    });
  });
  await page.goto('/index.html');
  await waitForBoot(page);
  await expect(page.locator('#capture-summary-strip [data-part="finish"]')).toHaveText('Finish: off');
  await page.evaluate(() => {
    document.querySelector('#render-export-dir-input').value = 'F:/clips';
    document.querySelector('#add-render-export-dir-btn').click();
  });
  const saved = () => page.evaluate(() => window.__mockInvocations
    .filter((c) => c.cmd === 'save_settings' && JSON.stringify(c.args).includes('F:/clips'))
    .map((c) => JSON.stringify(c.args).match(/"finish_clips_after_batch":(true|false)/)?.[1]));
  await expect.poll(async () => (await saved()).at(-1)).toBe('false');
});

test('FFmpeg gone by the end of a batch shows in the strip as well as the message (#440)', async ({ page }) => {
  await page.addInitScript(() => {
    Object.assign(window.__mockInvokeHandlers, {
      get_settings: () => ({ setup_dismissed: true, finish_clips_after_batch: true, render_export_dirs: ['F:/clips'] }),
      render_ffmpeg_found: () => true,
    });
  });
  await page.goto('/index.html');
  await waitForBoot(page);
  const finish = page.locator('#capture-summary-strip [data-part="finish"]');
  await expect(finish).toHaveText(/^Finish: ProRes 422/);
  await page.evaluate(() => {
    window.__mockInvokeHandlers.render_ffmpeg_found = () => false;
    window.__mockEmit('capture_takes_verified', {
      outcome: 'complete', total_count: 1, captured_count: 1, renderable_count: 1, capture_fps: 120,
      blocks: [{ take_folder: 'E:/caps/s1/demo_b0', captured: true, renderable: true }],
    });
  });
  await expect(page.locator('#toast-container')).toContainText('1 clip was captured, but not made into a finished video yet');
  await expect(finish).toHaveText('Finish: needs FFmpeg');
  // Its button works from any page: here, the Demo Analyzer.
  await page.locator('.nav-tab-btn[data-nav="demo-analyzer"]').click();
  await page.getByRole('button', { name: 'Set it up' }).click();
  await expect(page.locator('#ffmpeg-override-path-input')).toBeFocused();
});

test('settings that fail to load never show finishing clips as on (#440)', async ({ page }) => {
  await page.addInitScript(() => {
    window.__mockInvokeHandlers.get_settings = () => Promise.reject('could not read the settings');
  });
  await page.goto('/index.html');
  await waitForBoot(page);
  await expect(page.locator('#config-finish-clips')).toHaveValue('off');
  await expect(page.locator('#capture-summary-strip [data-part="finish"]')).toHaveText('Finish: off');
});

test('an error while the form is filled from the settings never saves the half-filled form (#2445)', async ({ page }) => {
  await page.addInitScript(() => {
    // The folders land, then the commands throw.
    window.__mockInvokeHandlers.get_settings = () => ({
      setup_dismissed: true,
      pinned_folders: ['D:/demos'],
      target_drives: ['E:/caps'],
      get init_commands() { throw new Error('bad commands'); },
    });
  });
  await page.goto('/index.html');
  await waitForBoot(page);
  const folders = () => page.locator('#target-drive-list input').evaluateAll((els) => els.map((e) => e.value));
  await expect.poll(folders).toEqual(['E:/caps']);

  // A change that saves, then closing Studio, which saves too.
  await page.evaluate(() => { document.querySelector('#drive-path-input').value = 'G:/more'; });
  await page.evaluate(() => document.querySelector('#add-drive-btn').click());
  await expect.poll(folders).toEqual(['E:/caps', 'G:/more']);
  await page.evaluate(() => window.__mockCloseWindow());
  await expect.poll(() => page.evaluate(() => window.__mockWindowDestroyed ?? 0)).toBe(1);
  const calls = await page.evaluate(() => window.__mockInvocations.map((c) => c.cmd));
  expect(calls).not.toContain('save_settings');

  // The message stays, fits the window, and its × closes it.
  const toast = page.locator('.toast-error').filter({ hasText: 'could not show all of your settings' });
  await expect(toast).toBeInViewport({ ratio: 1 });
  await toast.locator('.toast-close').click();
  await expect(toast).toHaveCount(0);
});

test('the line shown while a project opens counts the missing demos it looks for (#1964)', async ({ page }) => {
  await page.addInitScript(() => {
    Object.assign(window.__mockInvokeHandlers, {
      get_settings: () => ({ setup_dismissed: true, recent_projects: ['D:/p/one.dodstudio'] }),
      load_project_session: () => JSON.stringify({
        version: '0.12.0',
        demos: ['a', 'b', 'c'].map((n) => ({ name: `${n}.dem`, path: `G:/gone/${n}.dem`, file_key: `k-${n}`, streaks: [] })),
      }),
      locate_missing_demos: async ({ demos, searchId }) => {
        window.__mockEmit('missing_demos_search', { id: searchId, missing: demos.length });
        await new Promise((resolve) => { window.__endSearch = resolve; });
        return demos.map((d) => ({ path: d.path, candidate: null }));
      },
    });
  });
  await page.goto('/index.html');
  await waitForBoot(page);
  await page.locator('#file-menu-btn').click();
  await page.locator('#recent-projects-menu').hover();
  await page.locator('.recent-project-item').click();
  await expect(page.locator('#scan-status')).toHaveText(/^Looking for 3 missing demos…/);
  await page.evaluate(() => window.__endSearch());
  await expect(page.locator('#missing-demos-line')).toContainText('3 demos are missing');
});

test('a fresh install shows no red fields before anything is picked to capture (#25)', async ({ page }) => {
  await page.goto('/index.html');
  await waitForBoot(page);
  await expect(page.locator('#export-pool-free-indicator')).toContainText('10.0');
  await expect(page.locator('#tab-path-routing .field-invalid')).toHaveCount(0);
  await expect(page.locator('#hl-install-choice')).toHaveCount(1);
});

test('"Capture Output Free" reads the drives again after finished takes are deleted (#644)', async ({ page }) => {
  await page.goto('/index.html');
  await waitForBoot(page);
  await expect(page.locator('#export-pool-free-indicator')).toContainText('10.0');
  // A held capture's room request that deleted nothing only takes its bar
  // down: no drive is read again for it (#1684).
  const empty = { reason: 'capture', method: 'delete', deleted: [], failed: [], short: null };
  await page.evaluate(([gib, report]) => {
    window.__mockInvokeHandlers.calculate_export_pool_space = () => 25 * gib;
    window.__mockEmit('take_cleanup_done', report);
  }, [GIB, empty]);
  await page.waitForTimeout(500);
  await expect(page.locator('#export-pool-free-indicator')).toContainText('10.0');
  await page.evaluate((report) => {
    window.__mockEmit('take_cleanup_done', {
      ...report,
      deleted: [{ take_folder: 'D:/cap/s/b/take0000', take_key: 's/b', size_bytes: 1 }],
    });
  }, empty);
  await expect(page.locator('#export-pool-free-indicator')).toContainText('25.0');
});

test('"Total Export Pool Free" follows the export folders as they are added and removed', async ({ page }) => {
  await page.addInitScript(() => {
    const loaded = window.__mockInvokeHandlers.get_settings();
    Object.assign(window.__mockInvokeHandlers, {
      get_settings: () => ({ ...loaded, render_export_dirs: [] }),
      get_export_pool_free_gb: ({ directories }) => directories.length * 100,
    });
  });
  await page.goto('/index.html');
  await waitForBoot(page);
  const free = page.locator('#render-export-pool-free');
  const footer = page.locator('#render-footer-pool-free');
  const add = (path) => page.evaluate((p) => {
    document.querySelector('#render-export-dir-input').value = p;
    document.querySelector('#add-render-export-dir-btn').click();
  }, path);
  const removeFirst = () => page.evaluate(() => {
    document.querySelector('#render-export-dir-list .list-editor-remove-btn').click();
  });
  await expect(free).toHaveText('0.0 GB');

  await add('F:/clips');
  await expect(free).toHaveText('100.0 GB');
  await expect(footer).toHaveText('Export Pool Free: 100.0 GB');
  await add('G:/clips');
  await expect(free).toHaveText('200.0 GB');
  await removeFirst();
  await expect(free).toHaveText('100.0 GB');

  // A slow drive's answer for a folder since removed never comes back over it.
  await page.evaluate(() => {
    window.__mockInvokeHandlers.get_export_pool_free_gb = () => new Promise((resolve) => {
      window.__answerSlowDrive = () => resolve(500);
    });
  });
  await add('H:/slow');
  await expect.poll(() => page.evaluate(() => typeof window.__answerSlowDrive)).toBe('function');
  await page.evaluate(() => { window.__mockInvokeHandlers.get_export_pool_free_gb = () => 100; });
  await removeFirst();
  await removeFirst();
  await expect(free).toHaveText('0.0 GB');
  await page.evaluate(() => window.__answerSlowDrive());
  await page.waitForTimeout(200);
  await expect(free).toHaveText('0.0 GB');
  await expect(footer).toHaveText('Export Pool Free: 0.0 GB');
});

test('"Gaps between kills" shows and saves a speed past 4x as the 4x the game stops at', async ({ page }) => {
  await page.addInitScript(() => {
    const loaded = window.__mockInvokeHandlers.get_settings();
    window.__mockInvokeHandlers.get_settings = () => ({
      ...loaded, kill_gaps: { mode: 'fast_forward', over_seconds: 8, speed: 16 },
    });
  });
  await page.goto('/index.html');
  await waitForBoot(page);
  const speed = page.locator('#config-kill-gap-speed');
  await expect(speed).toHaveValue('4');
  const length = page.locator('#config-kill-gap-seconds');
  const type = (value, box = speed) => box.evaluate((el, v) => {
    el.value = v;
    el.dispatchEvent(new Event('change'));
  }, value);
  const saved = () => page.evaluate(() => {
    const saves = window.__mockInvocations.filter((c) => c.cmd === 'save_settings');
    return saves.length ? saves[saves.length - 1].args.settings.kill_gaps : null;
  });
  const savedSpeed = async () => (await saved())?.speed;
  await type('2.5');
  await expect(speed).toHaveValue('2.5');
  await expect.poll(savedSpeed).toBe(2.5);
  await type('8');
  await expect(speed).toHaveValue('4');
  await expect.poll(savedSpeed).toBe(4);

  // An unusable value goes back to its default, in the box too.
  await type('2.5');
  await expect.poll(savedSpeed).toBe(2.5);
  await type('1');
  await expect(speed).toHaveValue('4');
  await expect.poll(savedSpeed).toBe(4);
  await type('12', length);
  await expect.poll(async () => (await saved())?.over_seconds).toBe(12);
  await type('', length);
  await expect(length).toHaveValue('8');
  await expect.poll(async () => (await saved())?.over_seconds).toBe(8);
});

test("a slow drive's late answer never puts back \"Capture Output Free\" for a list that has changed", async ({ page }) => {
  await page.goto('/index.html');
  await waitForBoot(page);
  const free = page.locator('#export-pool-free-indicator');
  await expect(free).toContainText('10.0');
  await page.evaluate((gib) => {
    // Every read of the slow drive waits: the batch's own space check asks too.
    window.__slowAnswers = [];
    window.__mockInvokeHandlers.calculate_export_pool_space = () => new Promise((resolve) => {
      window.__slowAnswers.push(() => resolve(500 * gib));
    });
    document.querySelector('#drive-path-input').value = 'H:/slow';
    document.querySelector('#add-drive-btn').click();
  }, GIB);
  await expect.poll(() => page.evaluate(() => window.__slowAnswers.length)).toBeGreaterThan(0);
  await page.evaluate((gib) => {
    window.__mockInvokeHandlers.calculate_export_pool_space = () => 20 * gib;
    [...document.querySelectorAll('#target-drive-list .list-editor-remove-btn')].at(-1).click();
  }, GIB);
  await expect(free).toContainText('20.0');
  await page.evaluate(() => window.__slowAnswers.forEach((answer) => answer()));
  await page.waitForTimeout(200);
  await expect(free).toContainText('20.0');
});

test('"After a clip is finished" sits in the Destinations tab, since it acts before captures too (#1094)', async ({ page }) => {
  await page.goto('/index.html');
  await waitForBoot(page);
  for (const id of ['#config-take-after-finish', '#config-take-delete-when-needed', '#config-take-after-finish-hint']) {
    await expect(page.locator(`#tab-drive-overrides ${id}`)).toHaveCount(1);
    await expect(page.locator(`#tab-render-output ${id}`)).toHaveCount(0);
  }
});

test('"Keep free on the Windows drive" loads into Destinations and saves a change (#1430)', async ({ page }) => {
  await page.addInitScript(() => {
    const loaded = window.__mockInvokeHandlers.get_settings();
    window.__mockInvokeHandlers.get_settings = () => ({ ...loaded, windows_drive_keep_free_gb: 80 });
  });
  await page.goto('/index.html');
  await waitForBoot(page);
  const field = page.locator('#tab-drive-overrides #config-windows-drive-keep-free');
  await expect(field).toHaveValue('80');
  // The tab is hidden until opened, so the change is made in the page.
  await field.evaluate((el) => {
    el.value = '30';
    el.dispatchEvent(new Event('change'));
  });
  await expect.poll(() => page.evaluate(() => {
    const saves = window.__mockInvocations.filter((c) => c.cmd === 'save_settings');
    return saves.length ? saves[saves.length - 1].args.settings.windows_drive_keep_free_gb : null;
  })).toBe(30);
});

test('"Show Test Demos" loads into Pipeline and saves a change (#2135)', async ({ page }) => {
  await page.addInitScript(() => {
    const loaded = window.__mockInvokeHandlers.get_settings();
    window.__mockInvokeHandlers.get_settings = () => ({ ...loaded, show_test_demos: true });
  });
  await page.goto('/index.html');
  await waitForBoot(page);
  const box = page.locator('#tab-pipeline #config-show-test-demos');
  await expect(box).toBeChecked();
  // The Demo Analyzer lists its folders again only once the setting is saved.
  await box.evaluate((el) => {
    window.__mockInvocations.length = 0;
    el.checked = false;
    el.dispatchEvent(new Event('change'));
  });
  await expect.poll(() => page.evaluate(() => {
    const calls = window.__mockInvocations.filter((c) => c.cmd === 'save_settings' || c.cmd === 'scan_demo_folders');
    return calls.map((c) => (c.cmd === 'save_settings' ? c.args.settings.show_test_demos : 'listed again'));
  })).toEqual([false, 'listed again']);
});

test('the highlight tags have a box each, which loads and saves (#1132)', async ({ page }) => {
  await page.addInitScript(() => {
    const loaded = window.__mockInvokeHandlers.get_settings();
    window.__mockInvokeHandlers.get_settings = () => ({ ...loaded, hidden_highlight_tags: ['pistol', 'from_a_newer_build'] });
  });
  await page.goto('/index.html');
  await waitForBoot(page);
  await page.evaluate(() => document.querySelector('[data-tab="tab-pipeline"]').click());
  const box = (name) => page.locator('#tab-pipeline #config-highlight-tags').getByLabel(name, { exact: true, includeHidden: true });
  await expect(box('Pistol')).not.toBeChecked();
  await expect(box('Wallshot')).toBeChecked();
  await box('Wallshot').evaluate((el) => { el.click(); });
  await expect.poll(() => page.evaluate(() => window.__mockInvocations.filter((c) => c.cmd === 'save_settings').at(-1)?.args.settings.hidden_highlight_tags))
    .toEqual(['pistol', 'from_a_newer_build', 'wallshot']);
});

test('a test demo dropped on the queue is added, though folder scans leave those out (#2135)', async ({ page }) => {
  await page.addInitScript((demo) => {
    Object.assign(window.__mockInvokeHandlers, {
      sort_dropped_paths: ({ paths }) => ({ demos: paths, folders: [], skipped: [] }),
      scan_directory: () => ({ demos: [demo], unchanged: 0, copies: [], cancelled: false, test_demos: 0 }),
      queue_match_groups: () => ({ demos: [], matches: [], split_halves: [] }),
      scan_demo_folders: () => [],
    });
  }, demoOf('dstest_a', [1]));
  await page.goto('/index.html');
  await waitForBoot(page);
  await page.evaluate(() => {
    const r = document.querySelector('#master-pane').getBoundingClientRect();
    const s = window.devicePixelRatio || 1;
    window.__mockDrop({ type: 'drop', paths: ['D:/new/dstest_a.dem'], position: { x: (r.left + 20) * s, y: (r.top + 20) * s } });
  });
  await expect.poll(() => page.evaluate(async () => (await import('/src/master_pane.js')).getVisibleDemos().map((d) => d.name)))
    .toEqual(['dstest_a.dem']);
  // Handed over as a picked file, which the scan never leaves out.
  expect(await page.evaluate(() => window.__mockInvocations.filter((c) => c.cmd === 'scan_directory').map((c) => c.args.paths)))
    .toEqual([['D:/new/dstest_a.dem']]);
});

test('a Windows drive below "Keep free on the Windows drive" shows its real free space and names the setting (#1430)', async ({ page }) => {
  await page.addInitScript((gib) => {
    const loaded = window.__mockInvokeHandlers.get_settings();
    Object.assign(window.__mockInvokeHandlers, {
      get_settings: () => ({ ...loaded, target_drives: ['C:/caps'], windows_drive_keep_free_gb: 50 }),
      calculate_export_pool_space: () => 2 * gib,
      capture_pool_room: () => ({ free_bytes: 2 * gib, usable_bytes: 0 }),
    });
  }, GIB);
  await page.goto('/index.html');
  await waitForBoot(page);
  await expect(page.locator('#config-windows-drive-keep-free')).toHaveValue('50');
  await expect(page.locator('#export-pool-free-indicator')).toContainText('2.0');
  const guard = await page.evaluate(async () => {
    document.querySelector('#hl-path-input').value = 'C:/Games/Half-Life/hl.exe';
    document.querySelector('#hlae-path-input').value = 'C:/HLAE/HLAE.exe';
    const m = await import('/src/capture_pane.js');
    return m.refreshLaunchGuard({
      targetDrives: ['C:/caps'],
      currentScannedDemos: [{ streaks: [{ selected: true, start_tick: 1000, end_tick: 2000 }] }],
    });
  });
  expect(guard.blocked).toBe(true);
  const banner = page.locator('#disk-space-warning-banner');
  await expect(banner).toContainText('Keep free on the Windows drive');
  await expect(banner).toContainText('2.00 GB, below the 50 GB');
  await expect(banner).toContainText('add a Capture Output folder on another drive');
  await expect(banner).not.toContainText('have any free space');
});

test("+ Add Folder's folder shows in the Explorer's Recent list straight away", async ({ page }) => {
  await page.addInitScript(() => {
    Object.assign(window.__mockInvokeHandlers, {
      'plugin:dialog|open': () => 'H:/added',
      scan_directory: () => ({ demos: [], unchanged: 0, copies: [], cancelled: false }),
      queue_match_groups: () => ({ demos: [], matches: [] }),
      // The Explorer's Local tier; unmocked, the quick links can't redraw.
      scan_demo_folders: () => [],
    });
  });
  await page.goto('/index.html');
  await waitForBoot(page);
  await expect(page.locator('#export-pool-free-indicator')).toContainText('10.0');
  const quickLinks = page.locator('#analyzer-quick-links');
  await expect(quickLinks.locator('.quicklink-row[data-path="D:/demos"]')).toHaveCount(1);
  await expect(quickLinks.locator('.quicklink-row[data-path="H:/added"]')).toHaveCount(0);

  await page.evaluate(() => document.querySelector('#add-folder-btn').click());
  await expect(quickLinks.locator('.quicklink-row[data-path="H:/added"]')).toHaveCount(1);
  await expect(quickLinks).toContainText('Recent');
});

test('a scan that finds one half split by reconnects asks to group it, and the group shows as one demo (#1646)', async ({ page }) => {
  await page.addInitScript(() => {
    const demo = (n) => ({
      name: `h1_p${n}.dem`, path: `H:/added/h1_p${n}.dem`, file_key: `${100 + n}-k${n}`,
      map_name: 'dod_saints2_b2', is_pov: true, recorder_id: 'PLAYER_1', recorder_name: 'stealth',
      local_player_index: 1, tickrate: 100,
      streaks: [{
        player_index: 1, start_tick: 1000 * n, end_tick: 1000 * n + 500, kill_count: 3, kills: [],
        timeline_string: `part ${n} streak`, source_demo: `H:/added/h1_p${n}.dem`,
      }],
    });
    Object.assign(window.__mockInvokeHandlers, {
      'plugin:dialog|open': () => 'H:/added',
      scan_directory: () => ({ demos: [demo(1), demo(2)], unchanged: 0, copies: [], cancelled: false }),
      queue_match_groups: () => ({ demos: [], matches: [], split_halves: [{
        paths: ['H:/added/h1_p1.dem', 'H:/added/h1_p2.dem'], map: 'dod_saints2_b2', recorder: '765',
        recorder_name: 'stealth', server: 'K@R - Atlanta', confidence: 'Strong', reason: 'part 2 starts 15 s after part 1',
      }] }),
      scan_demo_folders: () => [],
    });
  });
  await page.goto('/index.html');
  await waitForBoot(page);
  await page.evaluate(() => document.querySelector('#add-folder-btn').click());
  const prompt = page.locator('#queue-attention-rows .queue-attention-row[data-kind="group"]');
  // The bar says so; Review & fix opens the list (by event: the Setup window covers the page in this boot).
  await expect(page.locator('#queue-attention-text')).toHaveText('⚠ 2 demos need attention: 1 to group');
  await page.locator('#queue-attention-review-btn').dispatchEvent('click');
  await expect(prompt).toContainText('h1_p1.dem, h1_p2.dem');
  await expect(prompt).toContainText('Look like one half of a match (stealth, dod_saints2_b2, K@R - Atlanta)');
  // The Setup window covers the page in this boot: the click goes by event.
  await prompt.getByRole('button', { name: 'Group', exact: true }).dispatchEvent('click');
  // One row for the group, its parts folded under it.
  const groupRow = page.locator('#master-demo-table-body .queue-group-row');
  await expect(groupRow).toHaveCount(1);
  await expect(groupRow).toContainText('h1_p1.dem + 1 more (one half in 2 parts)');
  await expect(page.locator('#master-demo-table-body .demo-group-badge')).toHaveCount(0);
  // Its highlights in one list, each naming its part.
  // The Setup window covers the page in this boot: clicks go by event.
  await groupRow.dispatchEvent('click');
  await expect(page.locator('#detail-streaks-list .group-part-chip')).toHaveText(['part 1/2', 'part 2/2']);
  // Opened, the parts show under it with their badges.
  await groupRow.locator('.demo-group-toggle').dispatchEvent('click');
  await expect(page.locator('#master-demo-table-body .demo-group-badge')).toHaveText(['Part 1/2', 'Part 2/2']);
});

/** Boots with a scan that finds one half in two parts (one highlight each), groups it and selects the group. */
async function groupedHalf(page) {
  await page.addInitScript(() => {
    const demo = (n) => ({
      name: `h1_p${n}.dem`, path: `H:/added/h1_p${n}.dem`, file_key: `${100 + n}-k${n}`,
      map_name: 'dod_saints2_b2', is_pov: true, recorder_id: 'PLAYER_1', recorder_name: 'stealth',
      local_player_index: 1, tickrate: 100,
      streaks: [{
        player_index: 1, start_tick: 1000 * n, end_tick: 1000 * n + 500, kill_count: 3, kills: [],
        timeline_string: `part ${n} streak`, source_demo: `H:/added/h1_p${n}.dem`,
      }],
    });
    Object.assign(window.__mockInvokeHandlers, {
      'plugin:dialog|open': () => 'H:/added',
      scan_directory: () => ({ demos: [demo(1), demo(2)], unchanged: 0, copies: [], cancelled: false }),
      queue_match_groups: () => ({ demos: [], matches: [], split_halves: [{
        paths: ['H:/added/h1_p1.dem', 'H:/added/h1_p2.dem'], map: 'dod_saints2_b2',
        recorder_name: 'stealth', server: 'K@R - Atlanta', confidence: 'Strong', reason: 'part 2 starts 15 s after part 1',
      }] }),
      scan_demo_folders: () => [],
    });
  });
  await page.goto('/index.html');
  await waitForBoot(page);
  await page.evaluate(() => document.querySelector('#add-folder-btn').click());
  await page.locator('#queue-attention-review-btn').dispatchEvent('click');
  await page.locator('#queue-attention-rows .queue-attention-row[data-kind="group"]').getByRole('button', { name: 'Group', exact: true }).dispatchEvent('click');
  // The Setup window covers the page in this boot: clicks go by event.
  await page.locator('#master-demo-table-body .queue-group-row').dispatchEvent('click');
  await expect(page.locator('#detail-streaks-list .group-part-chip')).toHaveCount(2);
}

/** Which parts' highlights are ticked, from the queue's own demos. */
const tickedParts = (page) => page.evaluate(async () => (await import('/src/master_pane.js')).getVisibleDemos()
  .filter((d) => d.streaks.some((s) => s.selected === true)).map((d) => d.name));

test('in a group, a row ticks its own part and Select All ticks every part (#1646)', async ({ page }) => {
  await groupedHalf(page);
  await page.locator('#detail-streaks-list .highlight-card').nth(1).locator('.streak-select-cb').dispatchEvent('click');
  await expect.poll(() => tickedParts(page)).toEqual(['h1_p2.dem']);
  await page.locator('#detail-select-all-cb').dispatchEvent('click');
  await expect.poll(() => tickedParts(page)).toEqual(['h1_p1.dem', 'h1_p2.dem']);
});

test('Ungroup redraws Highlight Details at once, and Select All then ticks only the shown demo (#1646 review B2)', async ({ page }) => {
  await groupedHalf(page);
  await page.locator('#master-demo-table-body .queue-group-row').dispatchEvent('contextmenu', { clientX: 50, clientY: 50 });
  await page.locator('.context-menu .context-menu-item', { hasText: 'Ungroup this half' }).dispatchEvent('click');
  await expect(page.locator('#detail-streaks-list .group-part-chip')).toHaveCount(0);
  await expect(page.locator('#detail-streaks-list .highlight-card')).toHaveCount(1);
  await expect(page.locator('#detail-demo-title')).toHaveText('Highlight Details: h1_p1.dem');
  await page.locator('#detail-select-all-cb').dispatchEvent('click');
  await expect.poll(() => tickedParts(page)).toEqual(['h1_p1.dem']);
});

test('Launch Preview on a group plays the part with the ticked highlight and says so (#1646 review B3)', async ({ page }) => {
  await page.addInitScript(() => {
    Object.assign(window.__mockInvokeHandlers, {
      files_exist: ({ paths }) => paths.map(() => true),
      check_engine_processes: () => true,
      send_preview_to_running_game: () => null,
    });
  });
  await groupedHalf(page);
  await page.evaluate(() => {
    document.querySelector('#hlae-path-input').value = 'C:/HLAE/HLAE.exe';
    document.querySelector('#hl-path-input').value = 'C:/Games/Half-Life/hl.exe';
  });
  await page.locator('#detail-streaks-list .highlight-card').nth(1).locator('.streak-select-cb').dispatchEvent('click');
  await page.locator('#btn-launch-preview').dispatchEvent('click');
  await expect(page.locator('#toast-container')).toContainText('Previewing h1_p2.dem, one part of the group.');
  const sent = await page.evaluate(() => window.__mockInvocations.filter((c) => c.cmd === 'send_preview_to_running_game')
    .map((c) => c.args.streaks.map((s) => s.source_demo)));
  expect(sent).toEqual([['H:/added/h1_p2.dem']]);
});

test('A preview the open game refuses shows why and offers no relaunch (#2269)', async ({ page }) => {
  await page.addInitScript(() => {
    Object.assign(window.__mockInvokeHandlers, {
      files_exist: ({ paths }) => paths.map(() => true),
      check_engine_processes: () => true,
      send_preview_to_running_game: () => Promise.reject({ message: "The game can't open h1_p1.dem where it is", refused: true }),
    });
  });
  await groupedHalf(page);
  await page.evaluate(() => {
    document.querySelector('#hlae-path-input').value = 'C:/HLAE/HLAE.exe';
    document.querySelector('#hl-path-input').value = 'C:/Games/Half-Life/hl.exe';
  });
  await page.locator('#btn-launch-preview').dispatchEvent('click');
  await expect(page.locator('#toast-container')).toContainText("Preview failed: The game can't open h1_p1.dem where it is");
  await expect(page.locator('#process-detector-modal')).toBeHidden();
  const killed = await page.evaluate(() => window.__mockInvocations.filter((c) => c.cmd === 'kill_engine_processes').length);
  expect(killed).toBe(0);
});

test("Browse for hl.exe saves it and warns about an engine build the hook wasn't checked against", async ({ page }) => {
  await page.addInitScript(() => {
    Object.assign(window.__mockInvokeHandlers, {
      'plugin:dialog|open': () => 'C:/Movies/hl.exe',
      diagnose_executable_paths: ({ paths }) => paths.map(() => 'ok'),
      check_engine_build: ({ gamePath }) => (gamePath === 'C:/Movies/hl.exe'
        ? {
          status: 'unsupported',
          differing: ['hw.dll', 'GameUI.dll'],
          features: ['studio_window'],
          exe_build: { number: 7000, date: 'Mar 1 2016' },
        }
        : { status: 'supported' }),
    });
  });
  await page.goto('/index.html');
  await waitForBoot(page);
  await expect(page.locator('#export-pool-free-indicator')).toContainText('10.0');
  const warning = page.locator('#hl-build-warning');
  await expect(warning).toBeHidden();

  await page.evaluate(() => document.querySelector('#hl-browse-btn').click());
  await expect(page.locator('#hl-path-input')).toHaveValue('C:/Movies/hl.exe');
  await expect(warning).toHaveText(/build 7000 from Mar 1 2016.*the in-game DoD Studio window/);
  await expect.poll(() => page.evaluate(() => window.__mockInvocations
    .filter((c) => c.cmd === 'save_settings')
    .some((c) => JSON.stringify(c.args).includes('C:/Movies/hl.exe')))).toBe(true);
});

test('swallows reload and session shortcuts and the browser context menu', async ({ page }) => {
  await page.goto('/index.html');
  await waitForBoot(page);
  await expect(page.locator('#export-pool-free-indicator')).toContainText('10.0');
  const prevented = await page.evaluate(() => {
    const fire = (type, init) => {
      const ev = new KeyboardEvent(type, { cancelable: true, bubbles: true, ...init });
      window.dispatchEvent(ev);
      return ev.defaultPrevented;
    };
    const menu = new MouseEvent('contextmenu', { cancelable: true, bubbles: true });
    window.dispatchEvent(menu);
    return {
      f5: fire('keydown', { key: 'F5' }),
      ctrlR: fire('keydown', { key: 'r', ctrlKey: true }),
      ctrlW: fire('keydown', { key: 'w', ctrlKey: true }),
      plainR: fire('keydown', { key: 'r' }),
      noKey: fire('keydown', {}),
      menu: menu.defaultPrevented,
    };
  });
  expect(prevented).toEqual({ f5: true, ctrlR: true, ctrlW: true, plainR: false, noKey: false, menu: true });
});

test("Studio's first sub-tab is Highlights, and every queue filter sits in one Filters row", async ({ page }) => {
  await page.goto('/index.html');
  await waitForBoot(page);
  await expect(page.locator('#export-pool-free-indicator')).toContainText('10.0');
  await expect(page.locator('.capture-detail-subtab-btn[data-capture-subtab="highlights"]')).toHaveText('Highlights');

  // #127: every demo filter sits in one row. Min Kills is gone (#1070).
  const row = page.locator('#queue-filter-row');
  await expect(row).toContainText('Filters');
  for (const id of ['demo-search-input', 'master-player-filter', 'master-kills-filter', 'master-owner-only-cb', 'master-tracked-only-cb']) {
    await expect(row.locator(`#${id}`)).toHaveCount(1);
  }
  // Tracked only: an empty queue has nothing tracked, so it boots dimmed with a reason.
  await expect(row.locator('#master-tracked-only-cb')).toBeDisabled();
  await expect(row.locator('.queue-filter-tracked-only')).toHaveText('Tracked only');
  await expect(row.locator('.queue-filter-tracked-only')).toHaveAttribute('title', /No demo is tracked yet/);
  await expect(page.locator('#input-min-kills')).toHaveCount(0);
});

test('Find Moved Videos is wired to the Render tab and says when the project has no videos (#1442)', async ({ page }) => {
  await page.goto('/index.html');
  await waitForBoot(page);
  await expect(page.locator('#export-pool-free-indicator')).toContainText('10.0');
  const button = page.locator('#find-moved-videos-btn');
  await expect(button).toHaveText('Find Moved Videos');
  await page.evaluate(() => document.querySelector('#find-moved-videos-btn').click());
  await expect(page.locator('#toast-container')).toContainText('No videos have been rendered for the loaded project yet');
  await expect(button).toBeEnabled();
  await expect(page.locator('#find-moved-progress')).toBeHidden();
  await expect(page.locator('#find-moved-cancel-btn')).toBeHidden();
  const asked = await page.evaluate(() => window.__mockInvocations.filter((c) => c.cmd === 'relink_rendered_clips').length);
  expect(asked).toBe(0);
});

test('the boot watchdog hears the boot finish and shows nothing', async ({ page }) => {
  await page.goto('/index.html');
  await waitForBoot(page);
  await expect(page.locator('#boot-watchdog-banner')).toHaveCount(0);
});

// The watchdog's log line counts scripts from the page's resource-timing
// buffer, which holds 250 entries unless boot_watchdog.js raises it (#1957).
// A boot here loads more than 250 scripts, so the page's own count passes
// 250 only when the page raised the buffer.
test("the page's timing buffer keeps every script a boot loads, past the default 250 (#1957)", async ({ page }) => {
  await page.goto('/index.html');
  await waitForBoot(page);
  const arrived = trackRequests(page).scripts();
  const timed = await page.evaluate(() => performance.getEntriesByType('resource')
    .filter((entry) => /\.js(\?|$)/.test(entry.name)).length);
  expect(arrived).toBeGreaterThan(250);
  expect(timed).toBeGreaterThan(250);
});

test('a boot whose scripts never arrive reloads once, then says to restart', async ({ page }) => {
  await page.addInitScript(() => { window.__dodStudioBootDeadlineMs = 1500; });
  // One of main.js's imports never answers, as in the tauri dev window that
  // loaded 76 of the page's scripts after a hard reset.
  await page.route('**/src/players_ui.js*', () => {});
  // no-waitForBoot: the boot never finishes here, and the test is about that.
  // The page's load event never comes while a module hangs.
  await page.goto('/index.html', { waitUntil: 'commit' });
  const banner = page.locator('#boot-watchdog-banner');
  await expect(banner).toContainText('even after a reload', { timeout: 15000 });
  expect(await page.evaluate(() => window.dodStudioBoot.state())).toBe('stuck');
  expect(await page.evaluate(() => sessionStorage.getItem('dodstudio.bootReloaded'))).toBe('1');
});

// A spec's handler for a command lib.rs doesn't register is never called in the
// built app; the mock throws for it, so the spec fails instead of passing
// against a stale name (#2170).
test('a handler for a command the app does not register fails the test', async ({ page, pageErrors }) => {
  await page.addInitScript(() => {
    window.__mockInvokeHandlers.no_such_command = () => null;
  });
  await page.goto('/index.html');
  await waitForBoot(page);
  await expect.poll(() => pageErrors.join('\n')).toContain("a handler for 'no_such_command'");
  // Expected here; left in place, fixtures.js would fail this test on it.
  pageErrors.splice(0);
});
