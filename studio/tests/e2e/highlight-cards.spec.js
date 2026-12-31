// Highlight Details' cards and the tags along their bottom (part of #621),
// driven against tests/e2e/highlight-cards.html. See tests/e2e/README.md.
import { test, expect } from './fixtures.js';

test.beforeEach(async ({ page }) => {
  await page.goto('/tests/e2e/highlight-cards.html');
  await page.waitForFunction(() => window.__harnessReady === true);
});

const cards = (page) => page.locator('#detail-streaks-list .highlight-card');
const tags = (page, i) => cards(page).nth(i).locator('.highlight-tag');

test('every highlight is a card in the demo\'s order, tagged or not', async ({ page }) => {
  await expect(cards(page)).toHaveCount(6);
  await expect(page.locator('.streak-time')).toHaveText(['3:20', '6:50', '9:30', '11:05', '14:48', '17:31']);
  await expect(page.locator('.streak-kills')).toHaveText(['1K', '3K', '4K', '7K', '2K', '3K']);
  await expect(page.locator('.highlight-number')).toHaveText(['#1', '#2', '#3', '#4', '#5', '#6']);
  // Nothing to say: no tags, and no empty row where they would be.
  await expect(cards(page).nth(0).locator('.highlight-tags')).toHaveCount(0);
  await expect(cards(page).nth(4).locator('.highlight-tags')).toHaveCount(0);
});

test('the tags say what each clip holds, with the reason on hover', async ({ page }) => {
  await expect(tags(page, 1)).toHaveText(['Double kill', 'Wallshot', 'Noscope', 'Flick (WIP)', '2 HS']);
  await expect(tags(page, 2)).toHaveText(['Luger snipe', 'Fast 4K', '1 HS', 'Pistol']);
  await expect(tags(page, 3)).toHaveText(['Double kill', 'Grenade double', '3 HS', 'Grenade ×2', 'Melee', 'Pistol', 'Capping', 'Cleared the flag ×2']);
  await expect(tags(page, 5)).toHaveText(['Corner shot', 'Pistol']);
  await expect(tags(page, 1).nth(1)).toHaveAttribute('title', /^The bullet went through a wall/);
  await expect(tags(page, 1).nth(3)).toHaveAttribute('title', /^Work in progress/);
  await expect(tags(page, 1).first()).toHaveAttribute('title', /^One bullet \(or one rocket\) killed two players/);
  await expect(tags(page, 2).nth(1)).toHaveAttribute('title', /each at most 1\.5 s after the one before/);
});

test('narrowing the Kill Range updates the tags, the badge and the weapons, and Reset puts them back', async ({ page }) => {
  const card = cards(page).nth(3);
  await card.locator('.kr-start-input').fill('4');
  await card.locator('.kr-start-input').press('Tab');
  await expect(card.locator('.streak-kills')).toHaveText('4K');
  await expect(tags(page, 3)).toHaveText(['Double kill', '2 HS', 'Melee', 'Pistol', 'Capping']);
  await card.locator('.kr-end-input').fill('5');
  await card.locator('.kr-end-input').press('Tab');
  await expect(tags(page, 3)).toHaveText(['1 HS', 'Melee', 'Pistol', 'Capping']);
  await expect(card.locator('.highlight-weapons')).toHaveText('Spade, (+0:03) Luger');
  await card.locator('.kr-reset-btn').click();
  await expect(card.locator('.streak-kills')).toHaveText('7K');
  await expect(tags(page, 3)).toHaveCount(8);
  await expect(cards(page)).toHaveCount(6);
});

test('Tab goes on, and a box keeps the keyboard, though a change draws the cards again (part of #2273)', async ({ page }) => {
  const card = cards(page).nth(3);
  const [first, last, clipName, status, review] = ['.kr-start-input', '.kr-end-input', '.streak-clip-name-input', '.streak-status-select', '.streak-curation-select']
    .map((box) => card.locator(box));
  await first.fill('4');
  await first.press('Tab');
  await expect(card.locator('.streak-kills')).toHaveText('4K');
  await expect(last).toBeFocused();
  // As a Tab leaves it, the number is selected: what is typed takes its place.
  await page.keyboard.type('5');
  await expect(last).toHaveValue('5');
  await last.press('Shift+Tab');
  await expect(card.locator('.streak-kills')).toHaveText('2K');
  await expect(first).toBeFocused();
  // Reset goes with the narrowed range: the next box has the keyboard.
  await card.locator('.kr-reset-btn').focus();
  await page.keyboard.press('Enter');
  await expect(card.locator('.streak-kills')).toHaveText('7K');
  await expect(clipName).toBeFocused();
  for (const [box, answer] of [[status, 'Pending'], [review, 'Skip']]) {
    await box.focus();
    await box.selectOption(answer);
    await expect(box).toBeFocused();
  }
  await expect(card.locator('.streak-select-cb')).toBeDisabled();
});

test('a press on another box or a button right after typing a Kill Range still counts (part of #2273)', async ({ page }) => {
  const card = cards(page).nth(3);
  await card.locator('.kr-start-input').fill('4');
  await card.locator('.streak-notes-input').click();
  await page.keyboard.type('Over the bridge');
  await expect(card.locator('.streak-kills')).toHaveText('4K');
  await expect(card.locator('.streak-notes-input')).toHaveValue('Over the bridge');
  await expect(card.locator('.streak-notes-input')).toBeFocused();
  await card.locator('.kr-start-input').fill('5');
  await card.locator('.kr-reset-btn').click();
  await expect(card.locator('.streak-kills')).toHaveText('7K');
});

test('Enter in a Kill Range box takes the number, and typing goes on behind it (part of #2273)', async ({ page }) => {
  const last = cards(page).nth(3).locator('.kr-end-input');
  await last.fill('5');
  await last.press('Enter');
  await expect(cards(page).nth(3).locator('.streak-kills')).toHaveText('5K');
  await expect(last).toBeFocused();
  await page.keyboard.type('0');
  await expect(last).toHaveValue('50');
});

test('takes that land leave the typing in a Kill Range box where it is (#2646)', async ({ page }) => {
  const last = cards(page).nth(3).locator('.kr-end-input');
  const takeLands = () => page.evaluate(() => window.__show(0));
  await last.fill('5');
  await last.press('Enter');
  await expect(cards(page).nth(3).locator('.streak-kills')).toHaveText('5K');
  await takeLands();
  await takeLands();
  await expect(last).toBeFocused();
  await page.keyboard.type('0');
  await expect(last).toHaveValue('50');
  // A number selected since it was typed is replaced.
  await last.press('Enter');
  await expect(last).toHaveValue('7');
  await last.press('ControlOrMeta+a');
  await takeLands();
  await page.keyboard.type('3');
  await expect(last).toHaveValue('3');
});

test('Select All and the Player filter keep the keyboard as they draw the cards again (part of #2273)', async ({ page }) => {
  await page.evaluate(() => window.__show(1));
  const all = page.getByRole('checkbox', { name: 'Select All' });
  await all.focus();
  for (const ticked of [true, false]) {
    await page.keyboard.press('Space');
    await expect(all).toBeChecked({ checked: ticked });
    await expect(all).toBeFocused();
  }
  const player = page.locator('#detail-player-filter');
  await player.focus();
  await player.selectOption('stealth');
  await expect(cards(page)).toHaveCount(1);
  await expect(player).toBeFocused();
});

test('a card has every control the table row had, each with a name', async ({ page }) => {
  const card = cards(page).nth(1);
  await expect(card.getByRole('checkbox', { name: 'Select highlight 2' })).toBeChecked();
  for (const name of ['First kill', 'Last kill']) await expect(card.getByRole('spinbutton', { name })).toBeEnabled();
  await expect(card.getByRole('button', { name: 'Watch in Game' })).toBeEnabled();
  await expect(card.getByRole('button', { name: 'Test Capture' })).toBeEnabled();
  await expect(card.getByRole('combobox', { name: 'Status' })).toHaveValue('Captured');
  await expect(card.getByRole('combobox', { name: 'Review' })).toHaveValue('Keep');
  await expect(card.getByRole('textbox', { name: 'Clip Name' })).toHaveAttribute('placeholder', /3k/);
  await expect(card.getByRole('textbox', { name: 'Notes' })).toHaveValue(/^Double through the doorway/);
});

test('marking Skip dims the card, unticks it and locks its box', async ({ page }) => {
  await cards(page).nth(1).getByRole('combobox', { name: 'Review' }).selectOption('Skip');
  await expect(cards(page).nth(1).locator('.highlight-main')).toHaveCSS('opacity', '0.5');
  await expect(cards(page).nth(1).locator('.streak-select-cb')).toBeDisabled();
  await expect(cards(page).nth(1).locator('.streak-select-cb')).not.toBeChecked();
  expect(await page.evaluate(() => window.__dirty)).toBe(1);
});

test('an HLTV demo\'s cards name the player, and the Player filter shares the bar with Select All', async ({ page }) => {
  await page.evaluate(() => window.__show(1));
  await expect(page.locator('.streak-player')).toHaveText(['stealth', 'xX_ProSniperKillerOfDoom_Xx', '[CLAN]=TheExtremelyLongPlayerName=[CLAN]']);
  await expect(tags(page, 0)).toHaveText(['Fast 3K', '1 HS', 'Melee']);
  // A wallshot is told for every player, not only a demo's recorder.
  await expect(tags(page, 1)).toHaveText(['Wallshot', 'Corner shot', 'Fast 3K', '1 HS', 'Melee']);
  await expect(tags(page, 0).nth(1)).toHaveAttribute('title', /For 2 more of the kills the demo can't say/);
  await page.locator('.highlight-list-bar #detail-player-filter').selectOption('stealth');
  await expect(cards(page)).toHaveCount(1);
  await page.getByRole('checkbox', { name: 'Select All' }).check();
  expect(await page.evaluate(() => window.__demos[1].streaks.map((s) => s.selected))).toEqual([true, false, false]);
});

test('a crowded card shows the part, the capture history, the marks on its status, the other copy and Reset', async ({ page }) => {
  await page.evaluate(() => window.__show(2));
  for (const part of ['.group-part-chip', '.capture-history-toggle', '.status-by-hand-mark', '.highlight-merged-badge', '.same-highlight-use-btn', '.kr-reset-btn']) {
    await expect(cards(page).locator(part)).toBeVisible();
  }
});

for (const width of [340, 560, 700, 1000, 1600]) {
  test(`nothing on a card runs past its edge or over another part at ${width} px`, async ({ page }) => {
    await page.setViewportSize({ width: 1700, height: 900 });
    await page.evaluate((w) => { document.querySelector('#detail-streaks-container').style.width = `${w}px`; }, width);
    for (const demo of [0, 1, 2]) {
      await page.evaluate((i) => window.__show(i), demo);
      const problems = await cards(page).evaluateAll((all) => all.flatMap((card, n) => {
        const box = card.getBoundingClientRect();
        const past = [...card.querySelectorAll('*')].filter((el) => el.tagName !== 'OPTION' && el.getBoundingClientRect().right > box.right + 1);
        const parts = [...card.children].filter((el) => el.getBoundingClientRect().height > 0);
        const over = parts.flatMap((a, i) => parts.slice(i + 1).filter((b) => {
          const [p, q] = [a.getBoundingClientRect(), b.getBoundingClientRect()];
          return p.left < q.right - 1 && q.left < p.right - 1 && p.top < q.bottom - 1 && q.top < p.bottom - 1;
        }).map((b) => `${a.className} over ${b.className}`));
        return [...past.map((el) => `${el.className} past the edge`), ...over].map((what) => `card ${n + 1}: ${what}`);
      }));
      expect(problems).toEqual([]);
    }
  });
}
