// The highlights after a demo's damage, greyed under Highlight Details' list with Repair
// beside each (after_damage_rows.js, #2299). Today's look is driven against
// tests/e2e/detail-damage-warning.html, the new look against the app shell.
import { test, expect } from './fixtures.js';
import { bootSide, makeDemos, NAMES, openDemo, PLAYERS } from './new-highlights-side-data.js';

const warning = (page) => page.locator('.detail-damage-warning');
const after = (page) => page.locator('#detail-streaks-container .after-damage');
// Not by their role: the tags on a row are a list too.
const rows = (page) => after(page).locator('.after-damage-row');
const repairs = (page) => after(page).getByRole('button');
const calls = (page, command) => page.evaluate((cmd) => window.__mockInvocations.filter((c) => c.cmd === cmd).map((c) => c.args), command);

test.describe("today's look", () => {
  const show = (page, name) => page.evaluate((n) => window.__show(n), name);
  const progress = (page, tryId, fraction) => page.evaluate((payload) => window.__mockEmit('after_damage_progress', payload), { try_id: tryId, fraction });
  /** Ends the look that runs with `found`: `{ tickrate, streaks }`, or null. */
  const answer = (page, found) => page.evaluate((value) => window.__answer(value), found);
  // The harness's demos name no recorder, so their rows name the player as an HLTV demo's do.
  const highlight = (at, more = {}) => ({
    kill_count: 2, start_index: 0, end_index: 1, target_player: 'Early', kills: [[at * 100, at, 'Garand'], [(at + 4) * 100, at + 4, 'Garand']],
    viewdemo_times: [at, at + 4], headshots: ['yes', 'no'], flag_tags: [[], []], victims: [], ...more,
  });

  test.beforeEach(async ({ page }) => {
    await page.goto('/tests/e2e/detail-damage-warning.html');
    await page.waitForFunction(() => window.__harnessReady === true);
    // Each look waits for `__answer`.
    await page.evaluate(() => {
      window.__mockInvokeHandlers.highlights_after_damage = () => new Promise((resolve) => { window.__answer = resolve; });
      window.__mockInvokeHandlers.cancel_highlights_after_damage = () => null;
    });
  });

  test('it looks in the background, says how far it is, then lists them greyed with Repair beside each', async ({ page }) => {
    await show(page, 'broken');
    await expect(warning(page)).toContainText("Damaged at 5:00: highlights after this aren't listed. Looking for what Repair brings back… 0%");
    const [look] = await calls(page, 'highlights_after_damage');
    expect(look).toMatchObject({ path: 'C:/demos/broken.dem', damageSecs: 300.4 });
    await progress(page, look.tryId, 0.425);
    await expect(warning(page)).toContainText('Looking for what Repair brings back… 42%');
    await expect(after(page)).toBeHidden();
    await answer(page, { tickrate: 100, maps: 1, streaks: [highlight(330), highlight(299)] });
    await expect(warning(page)).toContainText('Damaged at 5:00. Repair brings back 2 highlights after this, greyed at the end of the list.');
    await expect(after(page).locator('.after-damage-heading')).toHaveText('2 highlights after the damage at 5:00. Repair the demo to use them.');
    await expect(rows(page).first()).toContainText('5:30');
    await expect(rows(page).first()).toContainText('Garand ×2');
    await expect(rows(page).first()).not.toContainText('Starts before the damage');
    await expect(rows(page).nth(1)).toContainText('Starts before the damage');
    // The list itself holds what it held, and nothing on a greyed row but Repair can be used.
    await expect(page.locator('#detail-streaks-list .highlight-card')).toHaveCount(3);
    await expect(after(page).locator('button, input, select, textarea')).toHaveCount(2);
    const below = await page.evaluate(() => document.querySelector('.after-damage').getBoundingClientRect().top >= document.querySelector('#detail-streaks-list').getBoundingClientRect().bottom);
    expect(below).toBe(true);
  });

  test("a row's Repair is the demo's one repair, and every Repair waits for it", async ({ page }) => {
    await show(page, 'broken');
    await answer(page, { tickrate: 100, streaks: [highlight(330), highlight(400)] });
    await page.evaluate(() => { window.__gate = new Promise((resolve) => { window.__release = resolve; }); });
    await page.getByRole('button', { name: 'Repair the demo to use the highlight at 6:40' }).click();
    expect(await page.evaluate(() => window.__repaired)).toEqual(['broken.dem']);
    for (const n of [0, 1]) await expect(repairs(page).nth(n)).toBeDisabled();
    await expect(repairs(page).first()).toHaveText('Repairing…');
    await expect(repairs(page).first()).toHaveAccessibleName('Repairing the demo, for the highlight at 5:30, Early');
    await expect(warning(page).locator('.multimap-split-progress')).toHaveCount(1);
    await show(page, 'broken'); // anything that redraws the pane
    await expect(rows(page)).toHaveCount(2);
    await expect(repairs(page).first()).toBeDisabled();
    await page.evaluate(() => window.__release());
    await expect(repairs(page).first()).toBeEnabled();
    expect(await page.evaluate(() => window.__repaired)).toEqual(['broken.dem']);
  });

  test('a repair that ends elsewhere takes the greyed rows away in place, the list not redrawn (#2273)', async ({ page }) => {
    await show(page, 'broken');
    await answer(page, { tickrate: 100, streaks: [highlight(330)] });
    await expect(rows(page)).toHaveCount(1);
    // What the Analyzer, the game's notice and the Damaged Demos tab note.
    await page.evaluate(async () => {
      const { noteRepairResult } = await import('/src/repair_status.js');
      window.__listBefore = document.querySelector('#detail-streaks-list');
      noteRepairResult('C:/demos/broken.dem', { verdict: 'refused', reasons: ['3 entity counts disagree'] });
    });
    await expect(warning(page)).toContainText("Repair couldn't fix it");
    await expect(warning(page)).not.toContainText('Repair brings back');
    await expect(after(page)).toBeHidden();
    expect(await page.evaluate(() => window.__listBefore === document.querySelector('#detail-streaks-list'))).toBe(true);
  });

  test('nothing after the damage to read leaves the warning as it was, with no rows', async ({ page }) => {
    await show(page, 'broken');
    await answer(page, null);
    await expect(warning(page)).toContainText("Damaged at 5:00: highlights after this aren't listed. Repair may recover some of them.");
    await expect(after(page)).toBeHidden();
  });

  test('a recording that goes on with no highlights in it says so', async ({ page }) => {
    await show(page, 'broken');
    await answer(page, { tickrate: 100, streaks: [] });
    await expect(warning(page)).toContainText('Damaged at 5:00. Repair brings back more of the recording, with no highlights in it.');
    await expect(after(page)).toBeHidden();
  });

  test('a demo Repair does nothing for, a cut-off one and a whole one are not looked through', async ({ page }) => {
    for (const name of ['whole', 'empty', 'cut']) {
      await show(page, name);
      if (name === 'empty') await expect(warning(page)).toContainText("Repair can't fix this damage.");
      if (name === 'cut') await expect(warning(page)).toContainText('It plays up to there.');
    }
    expect(await calls(page, 'highlights_after_damage')).toEqual([]);
  });

  test('opening another demo stops the look, and coming back starts it again', async ({ page }) => {
    await show(page, 'broken');
    await expect.poll(async () => (await calls(page, 'highlights_after_damage')).length).toBe(1);
    const [{ tryId }] = await calls(page, 'highlights_after_damage');
    await show(page, 'whole');
    expect(await calls(page, 'cancel_highlights_after_damage')).toEqual([{ tryId }]);
    await expect(after(page)).toHaveCount(0);
    await show(page, 'broken');
    await expect.poll(async () => (await calls(page, 'highlights_after_damage')).length).toBe(2);
    // Found once, it is kept: opening the demo again looks no further.
    await answer(page, { tickrate: 100, streaks: [highlight(330)] });
    await expect(rows(page)).toHaveCount(1);
    await show(page, 'whole');
    await show(page, 'broken');
    await expect(rows(page)).toHaveCount(1);
    expect(await calls(page, 'highlights_after_damage')).toHaveLength(2);
  });

  test('a capture batch stops the look, which starts over when the batch ends', async ({ page }) => {
    await show(page, 'broken');
    await expect(warning(page)).toContainText('Looking for what Repair brings back');
    await page.evaluate(() => window.__setBatch(true));
    await expect(warning(page)).toContainText('Repair may recover some of them.');
    expect(await calls(page, 'cancel_highlights_after_damage')).toHaveLength(1);
    await page.evaluate(() => window.__setBatch(false));
    await expect(warning(page)).toContainText('Looking for what Repair brings back');
    expect(await calls(page, 'highlights_after_damage')).toHaveLength(2);
  });

  test('the Player filter goes for the greyed rows too', async ({ page }) => {
    await show(page, 'hltv');
    await answer(page, { tickrate: 100, streaks: [highlight(330), highlight(400, { target_player: 'Late' })] });
    await expect(rows(page)).toHaveCount(2);
    await expect(rows(page).nth(1)).toContainText('Late');
    await expect(repairs(page).nth(1)).toHaveAccessibleName('Repair the demo to use the highlight at 6:40, Late');
    await page.selectOption('#detail-player-filter', 'Early');
    await expect(rows(page)).toHaveCount(1);
    await expect(rows(page)).toContainText('Early');
    await expect(warning(page)).toContainText('Repair brings back 2 highlights after this, 1 of them greyed at the end of the list (the Player box hides the rest).');
    await expect(after(page).locator('.after-damage-heading')).toHaveText('1 of 2 highlights after the damage at 5:00. Repair the demo to use it.');
  });

  test("a group's part is named over its rows", async ({ page }) => {
    await show(page, 'half2');
    await answer(page, { tickrate: 100, streaks: [highlight(200)] });
    await expect(warning(page)).toContainText('Part 2/2 (half2.dem) is damaged at 2:05. Repair brings back 1 highlight after this, greyed at the end of the list.');
    await expect(after(page).locator('.after-damage-heading')).toHaveText('Part 2/2: 1 highlight after the damage at 2:05. Repair the demo to use it.');
    await expect(repairs(page)).toHaveAccessibleName('Repair the demo to use the highlight at 3:20, Early, part 2/2');
    // Taken out of its group while it is open.
    await page.evaluate(() => { window.__grouped = false; window.__show('half2'); });
    await expect(after(page).locator('.after-damage-heading')).toHaveText('1 highlight after the damage at 2:05. Repair the demo to use it.');
  });

  test('a demo damaged before its first highlight says none were found up to there, over those after it', async ({ page }) => {
    await page.evaluate(() => { window.__demos.broken.streaks = []; });
    await show(page, 'broken');
    await answer(page, { tickrate: 100, streaks: [highlight(330)] });
    await expect(rows(page)).toHaveCount(1);
    await expect(page.locator('#detail-streaks-container')).toContainText('No highlights detected before the damage.');
  });

  test('the note about captures that reach the damage is written once, not with every percent', async ({ page }) => {
    await show(page, 'broken');
    await expect(warning(page)).toContainText('0%');
    const [{ tryId }] = await calls(page, 'highlights_after_damage');
    await page.evaluate(() => {
      window.__writes = 0;
      new MutationObserver((all) => { window.__writes += all.length; })
        .observe(document.querySelector('.detail-damage-afterroll'), { childList: true, characterData: true, subtree: true });
    });
    await progress(page, tryId, 0.2);
    await progress(page, tryId, 0.4);
    await expect(warning(page)).toContainText('40%');
    expect(await page.evaluate(() => window.__writes)).toBe(0);
  });
});

test.describe('the new look', () => {
  /** The three highlights of another demo that are past 10:00, where the damaged one ends. */
  const found = () => makeDemos()[0].streaks.filter((s) => s.viewdemo_times[0] > 600);

  /** Boots with `demos` in the project, Repair offered for the damaged ones. */
  async function bootDamaged(page, demos) {
    await bootSide(page, { demos });
    await page.evaluate(() => Object.assign(window.__mockInvokeHandlers, {
      demo_repairable: () => ({ repairable: true, maps: ['dod_kalt'], no_directory: false, cut_at_hole: false, missing_end: false }),
      demo_split_status: () => ({ split: false, files: [] }),
    }));
  }

  /** What the look answers from now on; with nothing given, it goes on for good. */
  const lookFinds = (page, streaks = null) => page.evaluate((all) => {
    window.__mockInvokeHandlers.highlights_after_damage = () => (all ? { tickrate: 100, maps: 1, streaks: all } : new Promise(() => {}));
  }, streaks);

  /** Boots with the damaged demo open and its greyed rows found. */
  async function boot(page) {
    await bootDamaged(page, makeDemos());
    await lookFinds(page, found());
    await openDemo(page, NAMES.DAMAGED);
    await expect(rows(page)).toHaveCount(3);
  }

  test('the greyed rows are under the lines and as low as they are, and add nothing to mark or watch', async ({ page }) => {
    await page.setViewportSize({ width: 1600, height: 900 });
    await boot(page);
    await expect(warning(page)).toContainText('Damaged at 10:00. Repair brings back 3 highlights after this, greyed at the end of the list.');
    await expect(page.locator('#detail-streaks-list .highlights-item')).toHaveCount(1);
    await expect(repairs(page)).toHaveText(['Repair', 'Repair', 'Repair']);
    await expect(rows(page).nth(1)).toContainText('14:48');
    // One line, or two with tags.
    expect((await rows(page).nth(1).boundingBox()).height).toBeLessThan(50);
    expect((await rows(page).first().boundingBox()).height).toBeLessThan(64);
    const list = await page.locator('#detail-streaks-list').boundingBox();
    expect((await after(page).boundingBox()).y).toBeGreaterThanOrEqual(list.y + list.height);
  });

  test('a capture batch the app runs stops the look, which starts over when it ends', async ({ page }) => {
    await bootDamaged(page, makeDemos());
    await lookFinds(page);
    await openDemo(page, NAMES.DAMAGED);
    await expect(warning(page)).toContainText('Looking for what Repair brings back');
    await page.evaluate(() => window.__mockEmit('capture_status', { running: true }));
    await expect(warning(page)).toContainText('Repair may recover some of them.');
    expect(await calls(page, 'cancel_highlights_after_damage')).toHaveLength(1);
    await page.evaluate(() => window.__mockEmit('capture_status', { running: false }));
    await expect(warning(page)).toContainText('Looking for what Repair brings back');
    expect(await calls(page, 'highlights_after_damage')).toHaveLength(2);
  });

  test("an HLTV demo's greyed rows name their player, and the Player box shows one's", async ({ page }) => {
    const demos = makeDemos().map((d) => (d.name === NAMES.HLTV ? { ...d, damage: { read_up_to_secs: 600 } } : d));
    await bootDamaged(page, demos);
    await lookFinds(page, found().map((s, i) => ({ ...s, target_player: PLAYERS[i ? 1 : 0] })));
    await openDemo(page, NAMES.HLTV);
    await expect(rows(page).locator('.after-damage-player')).toHaveText([PLAYERS[0], PLAYERS[1], PLAYERS[1]]);
    await page.selectOption('#detail-player-filter', PLAYERS[1]);
    await expect(rows(page).locator('.after-damage-player')).toHaveText([PLAYERS[1], PLAYERS[1]]);
    await expect(warning(page)).toContainText('Repair brings back 3 highlights after this, 2 of them greyed at the end of the list (the Player box hides the rest).');
    await expect(after(page).locator('.after-damage-heading')).toHaveText('2 of 3 highlights after the damage at 10:00. Repair the demo to use them.');
  });

  test('a list drawn again keeps the rows, and the focus on a Repair', async ({ page }) => {
    await boot(page);
    await repairs(page).nth(1).focus();
    // The game's word on another demo's highlight draws this one again too.
    await page.evaluate((demo) => {
      const { player_index, kills } = demo.streaks[4];
      const key = `${demo.path}#${player_index}#${kills[0][0]}#${kills.at(-1)[0]}`;
      window.__mockEmit('review_event', { kind: 'answer', verdict: 'yes', demo: demo.path, key, from: 1, to: kills.length });
    }, makeDemos()[0]);
    await expect(rows(page)).toHaveCount(3);
    await expect(repairs(page).nth(1)).toBeFocused();
  });

  for (const width of [300, 440, 700, 1100]) {
    test(`they fit ${width}px, every word is dark enough to read and nothing is cut`, async ({ page }) => {
      await page.setViewportSize({ width: 1500, height: 900 });
      await boot(page);
      await page.locator('#detail-streaks-container').evaluate((el, w) => { el.style.width = `${w}px`; }, width);
      const wrong = await after(page).evaluate((node) => {
        const rgb = (text) => text.match(/[\d.]+/g).map(Number);
        const light = ([r, g, b]) => [r, g, b].map((c) => c / 255).map((c) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4))
          .reduce((sum, c, i) => sum + c * [0.2126, 0.7152, 0.0722][i], 0);
        const parents = (el) => (el ? [el, ...parents(el.parentElement)] : []);
        const edge = node.getBoundingClientRect().right;
        return [...node.querySelectorAll('*')].flatMap((el) => {
          const name = `${el.className}: ${el.textContent}`;
          const past = el.getBoundingClientRect().right > edge + 1 || (el.clientWidth && el.scrollWidth > el.clientWidth + 1) ? [`${name} is cut`] : [];
          if (![...el.childNodes].some((n) => n.nodeType === 3 && n.data.trim())) return past;
          const behind = parents(el).map((p) => rgb(getComputedStyle(p).backgroundColor)).find((c) => c.length === 3 || c[3] > 0);
          const [high, low] = [light(rgb(getComputedStyle(el).color)), light(behind)].sort((a, b) => b - a);
          return (high + 0.05) / (low + 0.05) >= 4.5 ? past : [...past, `${name} is faint`];
        });
      });
      expect(wrong).toEqual([]);
    });
  }
});
