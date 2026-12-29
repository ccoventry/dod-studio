// Help > Report a problem / Suggest something (#934) in the real app shell:
// the logs ticked for where it happened, Save off until something is
// written, the zip saved with the ticked files, and GitHub's new-issue page
// opened with the text and never the logs.
import { test, expect, waitForBoot } from './fixtures.js';

const MB = 1024 * 1024;

const FILES = [
  { path: 'L/activity_20261130.md', name: 'activity_20261130.md', kind: 'activity_log', size_bytes: 4096, kept_bytes: null, modified_unix_secs: 2 },
  { path: 'L/dodstudio_goldsrc_hooks_20261130.log', name: 'dodstudio_goldsrc_hooks_20261130.log', kind: 'hook_log', size_bytes: 20 * MB, kept_bytes: 8 * MB, modified_unix_secs: 2 },
  { path: 'D/hl.exe.5328.dmp', name: 'hl.exe.5328.dmp', kind: 'crash_dump', size_bytes: 46 * MB, kept_bytes: null, modified_unix_secs: 1 },
];

test.beforeEach(async ({ page }) => {
  await page.addInitScript(({ files, mb }) => {
    window.__mockInvokeHandlers = {
      get_settings: () => ({ setup_dismissed: true }),
      report_files: () => ({ files, desktop_dir: 'C:\\Users\\name\\Desktop' }),
      report_versions: () => ({ studio: '0.2.1-17', channel: 'experimental', engine: '25th Anniversary', hlae: '2.192.4.0', windows: 'Windows 11 Home (build 26300)' }),
      'plugin:dialog|save': (args) => { window.__saveDefault = args?.options?.defaultPath; return 'D:\\reports\\r.zip'; },
      report_check_files: (args) => ({ files: files.filter((f) => args.paths.includes(f.path)), missing: [] }),
      save_problem_report: () => ({ zip_bytes: 3 * mb, files: 2, cut_logs: 1 }),
    };
  }, { files: FILES, mb: MB });
});

const calls = (page, cmd) => page.evaluate((c) => window.__mockInvocations.filter((i) => i.cmd === c), cmd);
const ticked = (page) => page.locator('#report-files input[type=checkbox]').evaluateAll((els) => els.filter((e) => e.checked).map((e) => e.dataset.path));

async function openDialog(page) {
  await page.goto('/index.html');
  await waitForBoot(page);
  await page.evaluate(() => document.querySelector('#report-menu-btn').click());
  await expect(page.locator('#report-modal')).toBeVisible();
  await expect(page.locator('#report-files li')).toHaveCount(3);
}

test('a problem in Studio ticks the activity log; the game adds the hook log; the dump stays unticked', async ({ page }) => {
  await openDialog(page);
  expect(await ticked(page)).toEqual(['L/activity_20261130.md']);
  await expect(page.locator('#report-files')).toContainText('only its last 8.0 MB goes in');
  await expect(page.locator('#report-versions')).toContainText('HLAE: 2.192.4.0');

  await page.locator('input[name="report-where"][value="game"]').check();
  expect(await ticked(page)).toEqual(['L/activity_20261130.md', 'L/dodstudio_goldsrc_hooks_20261130.log']);
});

test("the game's console log is ticked for the game and a capture, not for Studio, and says what goes", async ({ page }) => {
  await page.addInitScript(({ files }) => {
    const log = { path: 'G/qconsole.log', name: 'qconsole.log', kind: 'console_log', size_bytes: 4096, kept_bytes: null, modified_unix_secs: 2 };
    window.__mockInvokeHandlers.report_files = () => ({ files: [...files, log], desktop_dir: null });
  }, { files: FILES });
  await page.goto('/index.html');
  await waitForBoot(page);
  await page.evaluate(() => document.querySelector('#report-menu-btn').click());
  await expect(page.locator('#report-files')).toContainText('the last game Studio started');
  expect(await ticked(page)).not.toContain('G/qconsole.log');
  for (const where of ['game', 'capture']) {
    await page.locator(`input[name="report-where"][value="${where}"]`).check();
    expect(await ticked(page)).toContain('G/qconsole.log');
  }
});

test('text not saved or sent yet is asked about before Studio ends, and saved text is not', async ({ page }) => {
  await openDialog(page);
  const asked = () => page.evaluate(async () => {
    const { runningWork } = await import('/src/running_work.js');
    return runningWork().some(({ kind }) => kind === 'reportText');
  });
  await page.locator('#report-description').fill('   ');
  expect(await asked()).toBe(false);
  await page.locator('#report-description').fill('Capture stops at clip 3');
  expect(await asked()).toBe(true);
  await page.locator('#report-save-btn').click();
  await expect.poll(() => calls(page, 'save_problem_report').then((c) => c.length)).toBe(1);
  await expect.poll(asked).toBe(false);
});

test('a suggestion ticks nothing and offers no crash dump', async ({ page }) => {
  await openDialog(page);
  await page.locator('input[name="report-kind"][value="suggestion"]').check();
  await expect(page.locator('#report-files li')).toHaveCount(2);
  expect(await ticked(page)).toEqual([]);
  await expect(page.locator('#report-where')).toBeHidden();
});

test('Save waits for a description, saves the ticked files to the Desktop by default, then opens GitHub with the text only', async ({ page }) => {
  await openDialog(page);
  const save = page.locator('#report-save-btn');
  await expect(save).toBeDisabled();
  await page.locator('#report-description').fill('   ');
  await expect(save).toBeDisabled();
  await page.locator('#report-description').fill('Capture stops at clip 3\nOn dod_avalanche');
  await expect(save).toBeEnabled();

  await save.click();
  await expect(page.locator('#report-saved')).toBeVisible();
  await expect(page.locator('#report-saved-text')).toContainText('r.zip (3.0 MB)');
  expect(await page.evaluate(() => window.__saveDefault)).toMatch(/^C:\\Users\\name\\Desktop\\dodstudio-report-\d{8}-\d{4}\.zip$/);
  const [saved] = await calls(page, 'save_problem_report');
  expect(saved.args.paths).toEqual(['L/activity_20261130.md']);
  expect(saved.args.dest).toBe('D:\\reports\\r.zip');
  expect(saved.args.reportText).toContain('Capture stops at clip 3');
  expect(saved.args.reportText).toContain('- activity_20261130.md (4 KB)');

  await page.locator('#report-github-btn').click();
  await expect(page.locator('#report-next')).toContainText('Drag the saved .zip');
  const [opened] = await calls(page, 'plugin:opener|open_url');
  const url = new URL(opened.args.url);
  expect(url.origin + url.pathname).toBe('https://github.com/ccoventry/dod-studio/issues/new');
  expect(url.searchParams.get('title')).toBe('Capture stops at clip 3');
  expect(url.searchParams.get('labels')).toBe('bug');
  expect(url.searchParams.get('body')).not.toContain('activity_');
});

test('without GitHub: shows the zip in Explorer and copies the text', async ({ page, context }) => {
  await context.grantPermissions(['clipboard-read', 'clipboard-write']);
  await openDialog(page);
  await page.locator('#report-description').fill('It froze');
  await page.locator('#report-save-btn').click();
  await expect(page.locator('#report-saved')).toBeVisible();
  await page.locator('#report-other-way-btn').click();
  await expect(page.locator('#report-next')).toContainText('Send this file and the copied text');
  const [revealed] = await calls(page, 'reveal_in_explorer');
  expect(revealed.args.path).toBe('D:\\reports\\r.zip');
  expect(await page.evaluate(() => navigator.clipboard.readText())).toContain('It froze');
});

test('a zip over 25 MB says GitHub will not take it', async ({ page }) => {
  await page.addInitScript((mb) => { window.__mockInvokeHandlers.save_problem_report = () => ({ zip_bytes: 30 * mb, files: 3, cut_logs: 1 }); }, MB);
  await openDialog(page);
  await page.locator('#report-description').fill('x');
  await page.locator('#report-save-btn').click();
  await expect(page.locator('#report-too-big')).toBeVisible();
});

test('closing and opening again keeps the text, the ticks and the send buttons', async ({ page }) => {
  await openDialog(page);
  await page.locator('input[name="report-where"][value="game"]').check();
  await page.locator('#report-description').fill('Freezes on load');
  await page.locator('#report-save-btn').click();
  await expect(page.locator('#report-saved')).toBeVisible();
  await page.locator('#report-close-btn').click();
  await page.evaluate(() => document.querySelector('#report-menu-btn').click());
  await expect(page.locator('#report-files li')).toHaveCount(3);
  await expect(page.locator('#report-description')).toHaveValue('Freezes on load');
  expect(await ticked(page)).toEqual(['L/activity_20261130.md', 'L/dodstudio_goldsrc_hooks_20261130.log']);
  await expect(page.locator('#report-github-btn')).toBeVisible();
});

test('Start a new report shows only after a save and clears the form for a second report (#1621)', async ({ page }) => {
  await openDialog(page);
  const fresh = page.locator('#report-new-btn');
  await page.locator('input[name="report-where"][value="game"]').check();
  await page.locator('#report-description').fill('Freezes on load');
  await expect(fresh).toBeHidden();
  await page.locator('#report-save-btn').click();
  await expect(page.locator('#report-saved')).toBeVisible();
  await expect(fresh).toBeVisible();

  // A dump written while the dialog stays open is offered to the new report.
  await page.evaluate(() => {
    const listed = window.__mockInvokeHandlers.report_files();
    const dump = { path: 'D/hl.exe.6000.dmp', name: 'hl.exe.6000.dmp', kind: 'crash_dump', size_bytes: 1024, kept_bytes: null, modified_unix_secs: 3 };
    window.__mockInvokeHandlers.report_files = () => ({ ...listed, files: [...listed.files, dump] });
  });
  const listings = (await calls(page, 'report_files')).length;
  await fresh.click();
  await expect(page.locator('#report-description')).toHaveValue('');
  await expect(page.locator('#report-saved')).toBeHidden();
  await expect(page.locator('#report-save-btn')).toBeDisabled();
  await expect(fresh).toBeHidden();
  await expect(page.locator('input[name="report-where"][value="studio"]')).toBeChecked();
  await expect(page.locator('#report-files li')).toHaveCount(4);
  expect((await calls(page, 'report_files')).length).toBe(listings + 1);
  expect(await ticked(page)).toEqual(['L/activity_20261130.md']);
  await expect(page.locator('#report-description')).toBeFocused();
  await expect.poll(async () => (await calls(page, 'log_frontend_event')).map((c) => c.args.message))
    .toContain('Report a problem: started a new report');

  // Closing and opening again keeps the fresh form, not the first report.
  await page.locator('#report-close-btn').click();
  await page.evaluate(() => document.querySelector('#report-menu-btn').click());
  await expect(page.locator('#report-files li')).toHaveCount(4);
  await expect(page.locator('#report-description')).toHaveValue('');
  await expect(fresh).toBeHidden();
});

test('Start a new report hides while the form holds anything the saved zip does not (#1621)', async ({ page }) => {
  await openDialog(page);
  const fresh = page.locator('#report-new-btn');
  const text = page.locator('#report-description');
  await text.fill('Freezes on load');
  await page.locator('#report-save-btn').click();
  await expect(fresh).toBeVisible();
  await expect(fresh).toHaveAttribute('title', /Clears the text/);
  const [newBox, closeBox] = await Promise.all([fresh.boundingBox(), page.locator('#report-close-btn').boundingBox()]);
  expect(newBox.x).toBeLessThan(closeBox.x);

  await text.fill('Freezes on load. And two more paragraphs.');
  await expect(fresh).toBeHidden();
  await text.fill('Freezes on load');
  await expect(fresh).toBeVisible();

  await page.locator('input[name="report-where"][value="game"]').check();
  await expect(fresh).toBeHidden();
  await page.locator('input[name="report-where"][value="studio"]').check();
  await expect(fresh).toBeVisible();

  await page.locator('#report-files input[type=checkbox]').first().uncheck();
  await expect(fresh).toBeHidden();
  await expect(text).toHaveValue('Freezes on load');
});

test('Start a new report is off while a second save runs (#1621)', async ({ page }) => {
  await openDialog(page);
  await page.locator('#report-description').fill('x');
  await page.locator('#report-save-btn').click();
  await expect(page.locator('#report-new-btn')).toBeVisible();
  await page.evaluate(() => { window.__mockInvokeHandlers.save_problem_report = () => new Promise(() => {}); });
  await page.locator('#report-save-btn').click();
  await expect(page.locator('#report-new-btn')).toBeDisabled();
});

test('Start a new report stays when a newer dump or a new log is listed after the save (#1621)', async ({ page }) => {
  await openDialog(page);
  const fresh = page.locator('#report-new-btn');
  await page.locator('input[name="report-where"][value="game"]').check();
  await page.locator('#report-files input[data-path="D/hl.exe.5328.dmp"]').check();
  await page.locator('#report-description').fill('Crashed on load');
  await page.locator('#report-save-btn').click();
  await expect(fresh).toBeVisible();

  // The game crashes again: only the newest dump is listed, and a new day's log appears.
  await page.evaluate(() => {
    const listed = window.__mockInvokeHandlers.report_files();
    const files = listed.files.map((f) => (f.kind === 'crash_dump' ? { ...f, path: 'D/hl.exe.6000.dmp', name: 'hl.exe.6000.dmp', modified_unix_secs: 9 } : f));
    files.push({ path: 'L/activity_20261201.md', name: 'activity_20261201.md', kind: 'activity_log', size_bytes: 1024, kept_bytes: null, modified_unix_secs: 9 });
    window.__mockInvokeHandlers.report_files = () => ({ ...listed, files });
  });
  await page.locator('#report-close-btn').click();
  await page.evaluate(() => document.querySelector('#report-menu-btn').click());
  await expect(page.locator('#report-files li')).toHaveCount(4);
  await expect(page.locator('#report-description')).toHaveValue('Crashed on load');
  await expect(fresh).toBeVisible();

  await fresh.click();
  await expect(page.locator('#report-description')).toHaveValue('');

  // A tick the player changes still hides it.
  await page.locator('#report-description').fill('Second');
  await page.locator('#report-save-btn').click();
  await expect(fresh).toBeVisible();
  await page.locator('#report-files input[type=checkbox]').first().uncheck();
  await expect(fresh).toBeHidden();
});

test('a tick made while Start a new report reads the files again is kept (#1621)', async ({ page }) => {
  await openDialog(page);
  await page.locator('#report-description').fill('x');
  await page.locator('#report-save-btn').click();
  await expect(page.locator('#report-new-btn')).toBeVisible();
  await page.evaluate(() => {
    const listed = window.__mockInvokeHandlers.report_files();
    window.__mockInvokeHandlers.report_files = () => new Promise((resolve) => { window.__releaseListing = () => resolve(listed); });
  });
  await page.locator('#report-new-btn').click();
  await expect(page.locator('#report-files-status')).toHaveText('Looking for the logs…');
  await page.locator('input[name="report-where"][value="game"]').check();
  const hook = page.locator('#report-files input[data-path="L/dodstudio_goldsrc_hooks_20261130.log"]');
  await expect(hook).toBeChecked();
  await hook.uncheck();
  await page.evaluate(() => window.__releaseListing());
  await expect(page.locator('#report-files-status')).toBeHidden();
  await expect(page.locator('#report-files input[data-path="L/dodstudio_goldsrc_hooks_20261130.log"]')).not.toBeChecked();
});

test('file rows drawn while a save runs are off (#1621)', async ({ page }) => {
  await page.addInitScript(() => {
    const first = window.__mockInvokeHandlers.report_files;
    window.__mockInvokeHandlers.report_files = () => new Promise((resolve) => { window.__releaseListing = () => resolve(first()); });
    window.__mockInvokeHandlers['plugin:dialog|save'] = () => new Promise(() => {});
  });
  await page.goto('/index.html');
  await waitForBoot(page);
  await page.evaluate(() => document.querySelector('#report-menu-btn').click());
  await page.locator('#report-description').fill('x');
  await page.locator('#report-save-btn').click();
  await page.evaluate(() => window.__releaseListing());
  await expect(page.locator('#report-files li')).toHaveCount(3);
  for (const box of await page.locator('#report-files input[type=checkbox]').all()) await expect(box).toBeDisabled();
  for (const show of await page.locator('#report-files .report-file-show').all()) await expect(show).toBeDisabled();
});

test('the list says it is looking while the logs are read, not that none were found', async ({ page }) => {
  await page.addInitScript(() => {
    window.__mockInvokeHandlers.report_files = () => new Promise(() => {});
  });
  await page.goto('/index.html');
  await waitForBoot(page);
  await page.evaluate(() => document.querySelector('#report-menu-btn').click());
  await expect(page.locator('#report-files-status')).toHaveText('Looking for the logs…');
});

test('a ticked file gone at save time is named in the dialog and the report', async ({ page }) => {
  await page.addInitScript(() => {
    window.__mockInvokeHandlers.report_check_files = () => ({ files: [], missing: ['activity_20261130.md'] });
  });
  await openDialog(page);
  await page.locator('#report-description').fill('x');
  await page.locator('#report-save-btn').click();
  await expect(page.locator('#report-files-gone')).toContainText('activity_20261130.md');
  const [saved] = await calls(page, 'save_problem_report');
  expect(saved.args.paths).toEqual([]);
  expect(saved.args.reportText).toContain('gone when the report was saved');
  expect(saved.args.reportText).toContain('- activity_20261130.md');
});

test('a GitHub page that fails to open says so instead of "drag the zip"', async ({ page }) => {
  await page.addInitScript(() => {
    window.__mockInvokeHandlers['plugin:opener|open_url'] = () => Promise.reject('no browser');
  });
  await openDialog(page);
  await page.locator('#report-description').fill('x');
  await page.locator('#report-save-btn').click();
  await page.locator('#report-github-btn').click();
  await expect(page.locator('#report-next')).toContainText('could not be opened');
  await expect(page.locator('#report-next')).not.toContainText('Drag the saved .zip');
});

test('the crash dump row shows when it was written', async ({ page }) => {
  await openDialog(page);
  await expect(page.locator('#report-files li').nth(2)).toContainText(/from \d{4}-\d{2}-\d{2} \d{2}:\d{2}/);
});

test('a crash found at start asks to report it; Review opens the report filled in for the game', async ({ page }) => {
  await page.addInitScript(() => {
    window.__mockInvokeHandlers.crash_notices = () => ({
      prompt: 'ask',
      pending: [{ id: 'crash_20261220_214200_42.dmp', source: 'game', at_unix_secs: Math.floor(Date.now() / 1000) - 60, detail: 'access violation (0xc0000005) at client.dll+0x225cc', dump: 'D/crash_20261220_214200_42.dmp' }],
    });
    window.__mockInvokeHandlers.dismiss_crash_notice = () => null;
  });
  await page.goto('/index.html');
  await waitForBoot(page);
  const toast = page.locator('.toast', { hasText: 'The game closed unexpectedly at' });
  await expect(toast).toBeVisible();
  await toast.getByRole('button', { name: 'Review' }).click();
  await expect(page.locator('#report-modal')).toBeVisible();
  await expect(page.locator('input[name="report-where"][value="game"]')).toBeChecked();
  await expect(page.locator('#report-description')).toHaveValue(/client\.dll\+0x225cc/);
  await expect(page.locator('#report-save-btn')).toBeEnabled();
  const [dismissed] = await calls(page, 'dismiss_crash_notice');
  expect(dismissed.args.id).toBe('crash_20261220_214200_42.dmp');
  // Text Studio filled in is nobody's to lose; the user's own is asked about.
  const asked = () => page.evaluate(async () => (await import('/src/running_work.js')).runningWork().some(({ kind }) => kind === 'reportText'));
  expect(await asked()).toBe(false);
  await page.locator('#report-description').pressSequentially(' while capturing');
  expect(await asked()).toBe(true);
  expect(await calls(page, 'save_problem_report')).toEqual([]);
});

test('the dialog\'s After a crash choice turns the prompt off', async ({ page }) => {
  await page.addInitScript(() => {
    window.__mockInvokeHandlers.crash_notices = () => ({ prompt: 'ask', pending: [] });
    window.__mockInvokeHandlers.set_crash_prompt = () => null;
  });
  await openDialog(page);
  await expect(page.locator('input[name="report-crash-prompt"][value="ask"]')).toBeChecked();
  await page.locator('input[name="report-crash-prompt"][value="off"]').check();
  const [set] = await calls(page, 'set_crash_prompt');
  expect(set.args.prompt).toBe('off');
});
