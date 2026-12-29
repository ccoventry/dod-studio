// TEMPORARY, dropped before the review ends: prints pictures of the Backups tab
// to the job log as SHOT lines.
import { test, waitForBoot } from './fixtures.js';

const MB = 1024 * 1024;
const league = 'D:\\Demos\\league';
const usb = 'E:\\Demos backup';
const cloud = 'G:\\My Drive\\DoD demos';
const d = (name, size, copies = [], folder = league) => ({ path: `${folder}\\${name}`, size_bytes: size * MB, copies, in_cloud: false, unreadable: false });
const DEMOS = [
  d('2026-11-02_scrim_flash.dem', 84.2), d('2026-10-30_pug_avalanche.dem', 61.7), d('demo0031.dem', 12.4, [], 'D:\\Demos'),
  d('scrim_night_3maps.dem', 143.9, [{ path: `${cloud}\\Demos\\league\\scrim_night_3maps.dem`, likeness: 'size_only' }]),
  d('nifty_5k_v_xyz_avalanche.dem', 72.6, [{ path: `${usb}\\2025\\demo0012.dem`, likeness: 'whole' }]),
  d('tag_v_xyz_flash_2026-10-30.dem', 90.3, [
    { path: `${usb}\\Demos\\league\\tag_v_xyz_flash_2026-10-30.dem`, likeness: 'whole' },
    { path: `${cloud}\\Demos\\league\\tag_v_xyz_flash_2026-10-30.dem`, likeness: 'size_only' },
  ]),
];

async function shot(page, name) {
  const jpeg = (await page.screenshot({ type: 'jpeg', quality: 80 })).toString('base64');
  const parts = jpeg.match(/.{1,3000}/g);
  parts.forEach((part, i) => console.log(`SHOT ${name} ${i + 1}/${parts.length} ${part}`));
}

for (const newUi of [false, true]) {
  test(`pictures ${newUi ? 'new' : 'today'}`, async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 860 });
    await page.addInitScript(({ DEMOS, usb, cloud, newUi, MB }) => {
      window.__mockInvokeHandlers = {
        get_settings: () => ({ setup_dismissed: true, pinned_folders: [], new_ui: newUi, backup_demo_folders: ['D:\\Demos'], backup_folders: [usb, cloud] }),
        hook_dll_override_allowed: () => true,
        demo_backup_folders: () => [{ path: usb, exists: true, free_bytes: 212 * 1024 * MB, kept_free_bytes: 1024 * MB }, { path: cloud, exists: true, free_bytes: 41 * 1024 * MB, kept_free_bytes: 1024 * MB }],
        scan_demo_backups: () => ({ demos: DEMOS, missing_folders: [], missing_backups: [], left_out: [], cancelled: false }),
        copy_demo_backups: () => new Promise(() => {}),
      };
    }, { DEMOS, usb, cloud, newUi, MB });
    await page.goto('/index.html');
    await waitForBoot(page);
    await page.evaluate(() => document.querySelector('.nav-tab-btn[data-nav="demo-auditor"]').click());
    if (newUi) await page.getByText('Auditor', { exact: true }).first().click();
    await page.locator('[data-auditor-tab="backups"]').click();
    await page.click('#backup-check-btn');
    await page.locator('#backup-body tr').nth(5).waitFor();
    await shot(page, newUi ? 'new-checked' : 'today-checked');
    await page.click('#backup-copy-btn');
    await page.evaluate((mb) => window.__mockEmit('demo_backup_copy_progress', { step: 'copying', file: '2026-10-30_pug_avalanche.dem', demo: 2, demos: 3, done_bytes: 97 * mb, total_bytes: 158.3 * mb }), MB);
    await page.waitForTimeout(200);
    if (!newUi) await shot(page, 'today-copying');
  });
}
