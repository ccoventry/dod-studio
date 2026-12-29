// TEMPORARY, dropped before the review ends: prints pictures of the Backups tab
// to the job log as SHOT lines.
import { test, waitForBoot } from './fixtures.js';

const MB = 1024 * 1024;
const league = 'D:\\Demos\\league';
const usb = 'E:\\Demos backup';
const cloud = 'G:\\My Drive\\DoD demos';
const d = (name, size, copies = [], folder = league) => ({ path: `${folder}\\${name}`, size_bytes: size * MB, copies, in_cloud: false, unreadable: false });
const at = 1798000000;
const DEMOS = [
  d('2026-11-02_scrim_flash.dem', 84.2), d('2026-10-30_pug_avalanche.dem', 61.7),
  d('scrim_night_3maps.dem', 143.9, [{ path: `${cloud}\\Demos\\league\\scrim_night_3maps.dem`, likeness: 'size_only' }]),
  d('pug_anzio_2026-10-12.dem', 55.1, [{ path: `${usb}\\old\\pug_anzio_2026-10-12.dem`, likeness: 'ends' }]),
  d('nifty_5k_v_xyz_avalanche.dem', 72.6, [{ path: `${usb}\\2025\\demo0012.dem`, likeness: 'ends' }, { path: `${cloud}\\old\\demo0012.dem`, likeness: 'ends' }]),
  d('tag_v_xyz_flash_2026-10-30.dem', 90.3, [{ path: `${usb}\\Demos\\league\\tag_v_xyz_flash_2026-10-30.dem`, likeness: 'whole', read_whole_at: at }]),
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
        scan_demo_backups: () => ({ demos: DEMOS, missing_folders: [], missing_backups: [], left_out: [], unread_backups: [], same_drive: [], test_demos: 0, cancelled: false }),
        compare_demo_backups: () => ({ compared: [{ demo: DEMOS[3].path, copy: DEMOS[3].copies[0].path, found: 'different', read_whole_at: 1798000000, why: `${DEMOS[3].copies[0].path} starts and ends as this demo does but is not the same in between: one of the two is damaged or was changed. Keep both until you know which.` }, { demo: DEMOS[4].path, copy: DEMOS[4].copies[0].path, found: 'same', read_whole_at: 1798000000, why: null }], failed: [], in_cloud: [], cancelled: false, stopped: null }),
      };
    }, { DEMOS, usb, cloud, newUi, MB });
    await page.goto('/index.html');
    await waitForBoot(page);
    await page.evaluate(() => document.querySelector('.nav-tab-btn[data-nav="demo-auditor"]').click());
    if (newUi) await page.getByText('Auditor', { exact: true }).first().click();
    await page.locator('[data-auditor-tab="backups"]').click();
    await page.click('#backup-check-btn');
    await page.locator('#backup-body tr').nth(5).waitFor();
    await shot(page, newUi ? 'new-looks' : 'today-looks');
    await page.click('#backup-compare-btn');
    await page.getByText('Compared in full in').waitFor();
    await shot(page, newUi ? 'new-compared' : 'today-compared');
  });
}
