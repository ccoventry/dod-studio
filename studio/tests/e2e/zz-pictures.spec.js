// Prints pictures of the new Demos list to the job's log. Not kept.
import { test } from './fixtures.js';
import { bootList, makeList } from './new-demos-list-data.js';

/** The usual six, then demos on the same maps whose marks add up to a long season's. */
function manyDemos() {
  const list = makeList();
  const [like] = list;
  const left = { '': 43_044, Keep: 469, Maybe: 129, Skip: 2986 };
  const maps = ['dod_avalanche', 'dod_donner', 'dod_kalt', 'dod_anzio', 'dod_flash'];
  const count = 40;
  for (let n = 0; n < count; n++) {
    const streaks = [];
    for (const [curation, total] of Object.entries(left)) {
      const take = Math.floor(total / count) + (n < total % count ? 1 : 0);
      for (let i = 0; i < take; i++) {
        streaks.push({ player_index: 2, start_index: 0, end_index: 1, kill_count: 2, kills: [[streaks.length, 1, 'k98']], viewdemo_times: [1], target_player: 'm00cat', curation });
      }
    }
    const name = `season_${String(n + 1).padStart(2, '0')}.dem`;
    list.push({ ...like, path: `D:/demos/${name}`, name, map_name: maps[n % maps.length], file_key: `s${n}`, streaks, recorder_name: 'm00cat' });
  }
  return list;
}

const SHOTS = {
  normal: [1440, 900, null],
  bymap: [1440, 900, 'Map'],
  narrow: [800, 600, null],
  narrowmap: [800, 600, 'Map'],
};
for (const [name, [width, height, group]] of Object.entries(SHOTS)) {
  test(`picture ${name}`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await bootList(page, { demos: manyDemos() });
    await page.evaluate(() => { document.querySelector('.demos-scan-close').click(); });
    if (group) await page.locator('#master-group-by-select').selectOption({ label: group });
    await page.evaluate(() => {
      document.querySelector('#toast-container')?.replaceChildren();
      document.activeElement?.blur();
    });
    if (height < 700) await page.locator('#master-demo-table-body .demo-card').nth(1).scrollIntoViewIfNeeded();
    await page.waitForTimeout(600);
    const text = (await page.screenshot({ type: 'jpeg', quality: 80 })).toString('base64');
    const parts = text.match(/.{1,6000}/g);
    parts.forEach((part, i) => console.log(`SHOT ${name} ${i} ${parts.length} ${part} END`));
  });
}
