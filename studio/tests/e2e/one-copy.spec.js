// One copy of each recording in the project (#1963), in the real app shell:
// every way of adding demos leaves out a copy, and opening a project that
// holds one offers to remove it.
import { test, expect, waitForBoot } from './fixtures.js';
import { demoOf } from '../../src/test_fixtures/recording_copies.js';

const FULL = demoOf('full', [1, 2]);
const SHORT = demoOf('short', [1], { playback_frames: 900 });
const PROJECT = 'D:/p/monday.dodstudio';

/** Boots the app with `demos` in the one recent project, and a scan that finds `scanned`. */
async function boot(page, { demos = [FULL], scanned = [SHORT], saved = {} } = {}) {
  await page.addInitScript((t) => {
    window.__openFiles = [];
    window.__mockInvokeHandlers = {
      get_settings: () => ({ setup_dismissed: true, pinned_folders: [], target_drives: [], render_export_dirs: [], recent_projects: [t.project], dem_open_target: 'queue' }),
      files_exist: ({ paths }) => paths.map(() => true),
      load_project_session: () => JSON.stringify({ version: '0.12.0', demos: t.demos }),
      locate_missing_demos: () => [],
      changed_demos: () => [],
      take_open_files: () => window.__openFiles.splice(0),
      review_library_get: () => t.saved,
      sort_dropped_paths: ({ paths }) => ({ demos: paths, folders: [], skipped: [] }),
      'plugin:dialog|open': () => 'D:/new/picked',
      scan_directory: () => ({ demos: t.scanned, unchanged: 0, copies: [], cancelled: false }),
      queue_match_groups: () => ({ demos: [], matches: [], split_halves: [] }),
      scan_demo_folders: () => [],
    };
  }, { demos, scanned, saved, project: PROJECT });
  await page.goto('/index.html');
  await waitForBoot(page);
}

async function openProject(page) {
  await page.locator('#file-menu-btn').click();
  await page.locator('#recent-projects-menu').hover();
  await page.locator('.recent-project-item').click();
  await expect(page.locator('#session-file-indicator')).toHaveText('monday.dodstudio');
}

const queued = (page) => page.evaluate(async () => (await import('/src/master_pane.js')).getVisibleDemos()
  .map((d) => ({ name: d.name, marks: d.streaks.map((s) => s.curation ?? null) })));
const names = async (page) => (await queued(page)).map((d) => d.name);
const toasts = (page) => page.locator('#toast-container');
const prompt = (page) => page.locator('#themed-confirm-modal');

const ROUTES = {
  '+ Add Demo Files': (page) => page.evaluate(() => document.querySelector('#add-files-btn').click()),
  '+ Add Folder': (page) => page.evaluate(() => document.querySelector('#add-folder-btn').click()),
  'a drop': (page) => page.evaluate(() => {
    const r = document.querySelector('#master-pane').getBoundingClientRect();
    const s = window.devicePixelRatio || 1;
    window.__mockDrop({ type: 'drop', paths: ['D:/new/short.dem'], position: { x: (r.left + 20) * s, y: (r.top + 20) * s } });
  }),
  Explorer: (page) => page.evaluate(() => {
    window.__openFiles.push('D:/new/short.dem');
    window.__mockEmit('open_files_pending', null);
  }),
};

for (const [route, add] of Object.entries(ROUTES)) {
  test(`${route}: a demo whose highlights are in one already there isn't added`, async ({ page }) => {
    await boot(page);
    await openProject(page);
    expect(await names(page)).toEqual(['full.dem']);
    await add(page);
    await expect(toasts(page)).toContainText("short.dem wasn't added: all its highlights are in full.dem.");
    expect(await names(page)).toEqual(['full.dem']);
    // Nothing changed, so there is nothing to save.
    await expect(page.locator('#session-file-indicator')).toHaveText('monday.dodstudio');
  });
}

test('opening a project with a copy lists it, and Remove moves its mark to the demo that stays', async ({ page }) => {
  const marked = structuredClone(SHORT);
  marked.streaks[0].curation = 'Keep';
  await boot(page, { demos: [FULL, marked] });
  await openProject(page);
  await expect(prompt(page)).toBeVisible();
  await expect(page.locator('#themed-confirm-details')).toContainText('Keep: full.dem in');
  await expect(page.locator('#themed-confirm-details')).toContainText('its 1 highlight is there');
  expect(await names(page)).toEqual(['full.dem', 'short.dem']);
  await page.locator('#themed-confirm-ok-btn').click();
  await expect(toasts(page)).toContainText('Removed 1 copy from the project');
  expect(await queued(page)).toEqual([{ name: 'full.dem', marks: ['Keep', null] }]);
});

test('the question comes back after another dialog took its place', async ({ page }) => {
  await boot(page, { demos: [FULL, SHORT] });
  await openProject(page);
  const message = page.locator('#themed-confirm-message');
  await expect(message).toContainText('1 demo is a copy of another');
  await page.evaluate(async () => { (await import('/src/themed_confirm.js')).themedConfirm('Another question'); });
  await expect(message).toHaveText('Another question');
  await page.locator('#themed-confirm-cancel-btn').click();
  await expect(message).toContainText('1 demo is a copy of another');
  await expect(prompt(page)).toBeVisible();
  await page.locator('#themed-confirm-cancel-btn').click();
  await expect(toasts(page)).toContainText("Kept. You won't be asked about these copies again");
  expect(await names(page)).toEqual(['full.dem', 'short.dem']);
});

test.describe('a copy with Review marks saved before, added to a saved project', () => {
  const withKey = (demo) => {
    const keyed = structuredClone(demo);
    keyed.streaks.forEach((s) => { s.source_key = keyed.file_key; });
    return keyed;
  };
  const short = withKey(SHORT);
  const saved = { [short.file_key]: { name: short.name, highlights: { a: { ...short.streaks[0], curation: 'Keep' } } } };

  async function addAndAnswer(page, button) {
    await boot(page, { demos: [withKey(FULL)], scanned: [short], saved });
    await openProject(page);
    await ROUTES['+ Add Demo Files'](page);
    await expect(page.locator('#themed-confirm-message')).toContainText('Review marks you saved before (1 highlight)');
    await page.locator(button).click();
    await expect(toasts(page)).toContainText("short.dem wasn't added: all its highlights are in full.dem.");
  }
  const closeWindow = (page) => page.evaluate(() => window.__mockCloseWindow());
  const closed = (page) => page.evaluate(() => window.__mockWindowDestroyed || 0);
  const savePrompt = (page) => page.locator('#unsaved-changes-modal');

  test('Not now: it is left out, nothing is unsaved, and closing asks nothing', async ({ page }) => {
    await addAndAnswer(page, '#themed-confirm-cancel-btn');
    expect(await queued(page)).toEqual([{ name: 'full.dem', marks: [null, null] }]);
    await expect(page.locator('#session-file-indicator')).toHaveText('monday.dodstudio');
    await closeWindow(page);
    await expect.poll(() => closed(page)).toBe(1);
    await expect(savePrompt(page)).toBeHidden();
  });

  test('Bring them in: the mark moves to the demo that stays, and the project is unsaved', async ({ page }) => {
    await addAndAnswer(page, '#themed-confirm-ok-btn');
    expect(await queued(page)).toEqual([{ name: 'full.dem', marks: ['Keep', null] }]);
    await expect(page.locator('#session-file-indicator')).toHaveText('monday.dodstudio • unsaved');
    await closeWindow(page);
    await expect(savePrompt(page)).toBeVisible();
    expect(await closed(page)).toBe(0);
  });
});
