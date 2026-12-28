// Prints pictures of the new Demos list to the job's log. Not kept.
import { test } from './fixtures.js';
import { bootList, makeList } from './new-demos-list-data.js';

function demos() {
  const [pov, donner, hltv, ...rest] = makeList();
  const names = Array.from({ length: 24 }, (_, i) => `an old name of theirs ${i + 1}`);
  const steam_id = '76561198000000009';
  const more = names.map((recorder_name, i) => ({ ...pov, name: `season_${i}.dem`, path: `D:/demos/season_${i}.dem`, file_key: `s${i}`, recorder_id: steam_id, recorder_name }));
  const small = { player_index: 2, start_index: 0, end_index: 1, kill_count: 2, viewdemo_times: [1], target_player: 'm00cat' };
  const big = { ...donner, streaks: Array.from({ length: 43_053 }, (_, i) => ({ ...small, kills: [[i, i, 'k98']], selected: i < 154 })) };
  const streaks = ['a player with one very long name '.repeat(9), ...names].map((target_player, i) => ({ ...hltv.streaks[0], target_player, steam_id: i ? steam_id : '76561198000000011' }));
  return [pov, big, { ...hltv, streaks }, ...rest, ...more];
}

const SHOTS = {
  panels: [1440, 900, true],
  chip: [1440, 900, false],
  mid: [960, 640, false],
  small: [800, 600, false],
};
for (const [name, [width, height, panels]] of Object.entries(SHOTS)) {
  test(`picture ${name}`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await bootList(page, { demos: demos() });
    await page.evaluate(() => { document.querySelector('.demos-scan-close').click(); });
    if (panels) {
      await page.getByRole('button', { name: 'Review options' }).click();
      await page.locator('#review-hltv-select').selectOption('picked');
      for (const id of ['76561198000000011', '76561198000000009']) await page.locator('#review-hltv-add-player').selectOption(id);
    }
    if (name !== 'panels') await page.locator('.demos-filters-btn').click();
    if (name !== 'panels') await page.locator('#master-player-filter').selectOption('76561198000000009');
    if (name !== 'panels') await page.getByRole('button', { name: 'Done' }).click();
    await page.evaluate(() => {
      document.querySelector('#toast-container')?.replaceChildren();
      document.activeElement?.blur();
    });
    await page.waitForTimeout(600);
    const text = (await page.screenshot({ type: 'jpeg', quality: 80 })).toString('base64');
    const parts = text.match(/.{1,6000}/g);
    parts.forEach((part, i) => console.log(`SHOT ${name} ${i} ${parts.length} ${part} END`));
  });
}
