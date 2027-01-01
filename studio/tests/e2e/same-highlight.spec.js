// The same highlight in a Split Maps piece and its original (#1584): the
// original's rows say which piece highlight they are, Select All and Review
// leave them out, a tick by hand still works, an HLTV demo of the same match
// is never a repeat, and nothing is ever written from one copy onto the
// other. Driven against tests/e2e/same-highlight.html. See tests/e2e/README.md.
import { test, expect } from './fixtures.js';

async function gotoHarness(page) {
  await page.goto('/tests/e2e/same-highlight.html');
  await page.waitForFunction(() => window.__harnessReady === true);
}

const rows = (page) => page.locator('#detail-streaks-list .highlight-card');
const badges = (page) => page.locator('#detail-streaks-list .same-highlight-badge');
const headerCb = (page) => page.locator('#detail-select-all-cb');
const selected = (page, i) => page.evaluate((d) => window.__demos[d].streaks.map((s) => s.selected), i);
const PIECE = '3v3-round2-tensions-allies_dod_tensions.dem';
const ORIGINAL = '3v3-round2-tensions-allies.dem';
/** A demo's name as the labels have it. */
const shown = (name) => name.replace(/\.dem$/, '');

async function review(page) {
  await page.locator('#review-highlights-btn').click();
  await expect.poll(() => page.evaluate(() => window.__sent().length)).toBe(1);
  const [sent] = await page.evaluate(() => window.__sent());
  return sent;
}

test.describe('Same highlight in a Split Maps piece', () => {
  test('each of the original\'s highlights names the piece\'s', async ({ page }) => {
    await gotoHarness(page);
    await expect(rows(page)).toHaveCount(3);
    await expect(badges(page)).toHaveText([1, 2, 3].map((n) => `Same as highlight ${n} in ${shown(PIECE)}`));
    await expect(badges(page).first()).toHaveAttribute('title', /Split Maps piece/);
  });

  test('the piece shows the original\'s answer without taking it; an HLTV demo carries no note', async ({ page }) => {
    await gotoHarness(page);
    await page.evaluate(() => window.__show(1));
    await expect(badges(page)).toHaveText([`Marked Keep in ${shown(ORIGINAL)}`]);
    await expect(badges(page).first()).toHaveAttribute('title', /three K98/);
    const piece = await page.evaluate(() => window.__demos[1].streaks[1]);
    expect(piece.curation).toBeUndefined();
    expect(piece.notes).toBeUndefined();
    expect(await page.evaluate(() => window.__dirty)).toBe(0);
    await page.evaluate(() => window.__show(2));
    await expect(badges(page)).toHaveCount(0);
  });

  test('a long demo name is cut in its middle to fit the card, its end always in view (#1963)', async ({ page }) => {
    await gotoHarness(page);
    await page.evaluate(() => {
      const long = `C:\\stock\\dod\\${'a-very-long-tournament-name-'.repeat(6)}`;
      window.__demos[0].path = `${long}.dem`;
      window.__demos[1].path = `${long}_dod_tensions.dem`;
      window.__demos[1].streaks[1].curation = 'Skip';
      window.__show(0);
    });
    const names = page.locator('#detail-streaks-list .same-highlight-name');
    await expect(names).toHaveCount(3);
    for (const name of await names.all()) {
      const { card, end, cut, lines } = await name.evaluate((el) => {
        const [start, last] = el.children;
        return {
          card: el.closest('.highlight-card').getBoundingClientRect().right,
          end: last.getBoundingClientRect().right,
          cut: start.scrollWidth > start.clientWidth,
          lines: el.getBoundingClientRect().height / last.getBoundingClientRect().height,
        };
      });
      expect(cut).toBe(true);
      expect(end).toBeLessThanOrEqual(card);
      expect(lines).toBeLessThan(1.5);
    }
  });

  test('Select All leaves the original\'s repeats unticked; a tick by hand still works', async ({ page }) => {
    await gotoHarness(page);
    // Nothing to tick, so the Select All box stays unticked: click, not check().
    await headerCb(page).click();
    expect(await selected(page, 0)).toEqual([false, false, false]);
    await page.locator('#detail-streaks-list .streak-select-cb').first().check();
    expect(await selected(page, 0)).toEqual([true, false, false]);
    await page.evaluate(() => window.__show(1));
    await headerCb(page).check();
    expect(await selected(page, 1)).toEqual([true, true, true]);
  });

  test('Select All unticks a demo whose only tick is a repeat\'s', async ({ page }) => {
    await gotoHarness(page);
    await page.locator('#detail-streaks-list .streak-select-cb').first().check();
    await page.evaluate(() => window.__show(0));
    await expect(headerCb(page)).toBeChecked();
    await headerCb(page).click();
    expect(await selected(page, 0)).toEqual([false, false, false]);
  });

  test('two copies marked differently both stay, each saying what the other has', async ({ page }) => {
    await gotoHarness(page);
    await page.evaluate(() => { window.__demos[1].streaks[1].curation = 'Skip'; });
    await page.evaluate(() => window.__show(0));
    await expect(badges(page)).toHaveText([
      `Same as highlight 1 in ${shown(PIECE)}`,
      `⚠ Marked Skip in the other copy ${shown(PIECE)}`,
      `Same as highlight 3 in ${shown(PIECE)}`,
    ]);
    await expect(badges(page).nth(1)).toHaveAttribute('title', new RegExp(PIECE.replace(/\./g, '\\.')));
    const sent = await review(page);
    expect(sent.filter((h) => h.startsWith(`${ORIGINAL}:`))).toHaveLength(1);
    expect(sent.filter((h) => h.startsWith(`${PIECE}:`))).toHaveLength(3);
  });

  test('Review plays the piece\'s and the HLTV demo\'s highlights, not the original\'s, and logs it', async ({ page }) => {
    await gotoHarness(page);
    const sent = await review(page);
    expect(sent.filter((h) => h.startsWith(`${ORIGINAL}:`))).toEqual([]);
    expect(sent.filter((h) => h.startsWith(`${PIECE}:`))).toHaveLength(3);
    expect(sent.filter((h) => h.startsWith('hltv-tensions.dem'))).toHaveLength(3);
    await expect.poll(() => page.evaluate(() => window.__logged().filter((l) => l.includes('3 highlights left out')).length)).toBe(1);
  });

  test('a review without the piece plays the original\'s highlights', async ({ page }) => {
    await gotoHarness(page);
    await page.evaluate(() => { window.__checked = [window.__demos[0].path, window.__demos[2].path]; });
    const sent = await review(page);
    expect(sent.filter((h) => h.startsWith(`${ORIGINAL}:`))).toHaveLength(3);
  });

  test('a repeat ticked by hand is reviewed', async ({ page }) => {
    await gotoHarness(page);
    await page.locator('#detail-streaks-list .streak-select-cb').first().check();
    await page.evaluate(() => { window.__checked = [window.__demos[0].path, window.__demos[1].path]; });
    const sent = await review(page);
    expect(sent.filter((h) => h.startsWith(`${ORIGINAL}:`))).toHaveLength(1);
  });
  test('a flag stands out in the warning colour on one line, and Use on both settles it', async ({ page }) => {
    await gotoHarness(page);
    await page.evaluate(() => { window.__demos[1].streaks[1].curation = 'Skip'; });
    await page.evaluate(() => window.__show(0));
    const flag = page.locator('#detail-streaks-list .same-highlight-conflict');
    await expect(flag).toHaveCount(1);
    const colours = await flag.evaluate((el) => [getComputedStyle(el).color, getComputedStyle(document.querySelector('.same-highlight-badge:not(.same-highlight-conflict)')).color]);
    expect(colours[0]).not.toBe(colours[1]);
    // The flag and its button share one line on the card.
    const line = page.locator('#detail-streaks-list .same-highlight-conflict-line');
    const box = await line.boundingBox();
    const lineHeight = await flag.evaluate((el) => el.getBoundingClientRect().height);
    expect(box.height).toBeLessThan(lineHeight * 2.5);
    await page.locator('#detail-streaks-list .same-highlight-use-btn').click();
    const piece = await page.evaluate(() => window.__demos[1].streaks[1]);
    expect(piece.curation).toBe('Keep');
    expect(piece.notes).toBe('three K98');
    await expect(flag).toHaveCount(0);
    await expect(badges(page).nth(1)).toHaveText(`Same as highlight 2 in ${shown(PIECE)}`);
    expect(await page.evaluate(() => window.__dirty)).toBe(1);
  });

  test('a Keep review plays the piece row the original answered Keep; an Unmarked review skips it', async ({ page }) => {
    await gotoHarness(page);
    await page.evaluate(() => { window.__checked = [window.__demos[0].path, window.__demos[1].path]; });
    await page.locator('#review-covers-select').selectOption('keep');
    let sent = await review(page);
    expect(sent).toHaveLength(1);
    expect(sent[0]).toMatch(new RegExp(`^${PIECE.replace(/\./g, '\\.')}:`));
    await page.evaluate(() => { window.__mockInvocations.length = 0; });
    await page.locator('#review-covers-select').selectOption('unmarked');
    sent = await review(page);
    expect(sent.filter((h) => h.startsWith(`${PIECE}:`))).toHaveLength(2);
    expect(sent.filter((h) => h.startsWith(`${ORIGINAL}:`))).toEqual([]);
  });

  test('Use on both keeps the other copy\'s note, and Undo puts both back', async ({ page }) => {
    await gotoHarness(page);
    // The piece says Skip with no note; the original says Keep with "three K98".
    await page.evaluate(() => { window.__demos[1].streaks[1].curation = 'Skip'; });
    await page.evaluate(() => window.__show(1));
    await page.locator('#detail-streaks-list .same-highlight-use-btn').click();
    let [original, piece] = await page.evaluate(() => [window.__demos[0].streaks[1], window.__demos[1].streaks[1]]);
    expect(original).toMatchObject({ curation: 'Skip', notes: 'three K98' });
    expect(piece).toMatchObject({ curation: 'Skip', notes: 'three K98' });
    await page.locator('#toast-container button', { hasText: 'Undo' }).click();
    [original, piece] = await page.evaluate(() => [window.__demos[0].streaks[1], window.__demos[1].streaks[1]]);
    expect(original).toMatchObject({ curation: 'Keep', notes: 'three K98' });
    expect(piece.curation).toBe('Skip');
    expect(piece.notes).toBeUndefined();
    await expect(page.locator('#detail-streaks-list .same-highlight-conflict')).toHaveCount(1);
    expect(await page.evaluate(() => window.__dirty)).toBe(2);
  });

  test('Select All leaves a kept row whose other copy says Skip; a hand tick still works', async ({ page }) => {
    await gotoHarness(page);
    await page.evaluate(() => { window.__demos[0].streaks[0].curation = 'Skip'; });
    await page.evaluate(() => window.__show(1));
    await headerCb(page).click();
    expect(await selected(page, 1)).toEqual([false, true, true]);
    const first = page.locator('#detail-streaks-list .streak-select-cb').first();
    await expect(first).toBeEnabled();
    await first.check();
    expect(await selected(page, 1)).toEqual([true, true, true]);
  });
});

test('two left-out copies marked differently: the kept card says so, and an Unmarked review asks about it (#1590)', async ({ page }) => {
  await gotoHarness(page);
  await page.evaluate(() => {
    // A second copy of the original, with Skip where that one has Keep.
    const [original] = window.__demos;
    window.__demos.push({ ...original, path: 'D:\\stick\\3v3-copy.dem', name: '3v3-copy.dem', streaks: original.streaks.map((s) => ({ ...s, curation: undefined, notes: undefined })) });
    window.__demos[3].streaks[1].curation = 'Skip';
    window.__show(1);
  });
  const flag = page.locator('#detail-streaks-list .highlight-card').nth(1).locator('.same-highlight-conflict');
  await expect(flag).toHaveText('⚠ Answered differently on two other copies');
  await expect(flag).toHaveAttribute('title', /Keep in 3v3-round2-tensions-allies\.dem .*Skip in 3v3-copy\.dem/);
  await expect(page.locator('#detail-streaks-list .same-highlight-use-btn')).toHaveCount(0);
  await page.evaluate(() => { window.__checked = window.__demos.map((d) => d.path); });
  await page.locator('#review-covers-select').selectOption('unmarked');
  expect((await review(page)).filter((h) => h.startsWith(`${PIECE}:`))).toHaveLength(3);
  // Marking it there leaves only the copy that says otherwise to settle.
  await page.evaluate(() => { window.__demos[1].streaks[1].curation = 'Keep'; window.__demos[1].streaks[1].notes = 'three K98'; window.__show(1); });
  await expect(flag).toHaveText(/Marked Skip in the other copy 3v3-copy/);
});

test.describe('Same highlight: a typed note (#1590)', () => {
  const list = (page) => page.locator('#detail-streaks-list');
  const flag = (page) => list(page).locator('.same-highlight-conflict');
  const noteBox = (page, i) => list(page).locator('.streak-notes-input').nth(i);

  test('flags the row while typing key by key, keeps focus, and shows the answer again once the note is gone', async ({ page }) => {
    await gotoHarness(page);
    // The original says Keep, "three K98"; the piece has no answer yet.
    await page.evaluate(() => window.__show(1));
    await expect(flag(page)).toHaveCount(0);
    await expect(badges(page).first()).toHaveText(`Marked Keep in ${shown(ORIGINAL)}`);
    const note = noteBox(page, 1);
    await note.click();
    await note.pressSequentially('x', { delay: 30 });
    await expect(flag(page)).toHaveCount(1);
    await expect(note).toBeFocused();
    await note.press('Backspace');
    await expect(flag(page)).toHaveCount(0);
    await expect(badges(page).first()).toHaveText(`Marked Keep in ${shown(ORIGINAL)}`);
    await expect(note).toBeFocused();
  });

  test('"Use on both" from the flag puts the answer on both copies', async ({ page }) => {
    await gotoHarness(page);
    await page.evaluate(() => window.__show(1));
    const note = noteBox(page, 1);
    await note.click();
    await note.fill('two K98');
    await expect(flag(page)).toHaveCount(1);
    await list(page).locator('.same-highlight-use-btn').click();
    expect(await page.evaluate(() => window.__demos[0].streaks[1].notes)).toContain('two K98');
    await expect(flag(page)).toHaveCount(0);
  });

  test('the first click on "Use on both" lands even when the other copy holds a non-breaking space in its note', async ({ page }) => {
    await gotoHarness(page);
    await page.evaluate(() => { window.__demos[0].streaks[1].notes = 'three K98'; window.__show(1); });
    const note = noteBox(page, 1);
    await note.click();
    await note.pressSequentially('two', { delay: 30 });
    await expect(flag(page)).toHaveCount(1);
    // A real click: its mouse-down blurs the note, which refreshes the row.
    await list(page).locator('.same-highlight-use-btn').click();
    expect(await page.evaluate(() => window.__demos[1].streaks[1].curation)).toBe('Keep');
  });

  test('the card dims, its checkbox tooltip and Select All follow a typed note', async ({ page }) => {
    await gotoHarness(page);
    // Two plain copies (no Split Maps piece): the piece's rows are repeats.
    await page.evaluate(() => {
      window.__demos[0].signon_maps = ['dod_tensions'];
      window.__demos[1].streaks[0].selected = true;
      window.__demos[1].streaks[2].selected = true;
      window.__show(1);
    });
    const row = list(page).locator('.highlight-card').nth(1);
    await expect(row.locator('.highlight-main')).toHaveCSS('opacity', '0.6');
    await expect(row.locator('.streak-select-cb')).toHaveAttribute('title', /Select All/);
    const header = page.locator('#detail-select-all-cb');
    await expect(header).toBeChecked();
    // A note of its own makes this copy's answer differ from the other's: neither is a repeat.
    await noteBox(page, 1).fill('mine');
    await expect(flag(page)).toHaveCount(1);
    await expect(row.locator('.highlight-main')).toHaveCSS('opacity', '1');
    await expect(row.locator('.streak-select-cb')).toHaveAttribute('title', /^Tick this highlight/);
    expect(await header.evaluate((el) => el.indeterminate)).toBe(true);
  });

  test('an empty slot takes no room on the card', async ({ page }) => {
    await gotoHarness(page);
    await page.evaluate(() => window.__show(0));
    const slots = list(page).locator('.same-highlight-slot');
    await expect(slots.first()).toHaveCSS('display', 'block');
    await page.evaluate(() => { document.querySelector('.same-highlight-slot').innerHTML = ''; });
    await expect(slots.first()).toHaveCSS('display', 'none');
  });

  // Both copies Keep with one note, so the kept row's slot is empty; one
  // more character on it brings a flag from nothing. The card's parts and the
  // box being typed in must stay put at any width, tight or roomy: the flag
  // shows under them, so only the card's bottom moves.
  for (const width of [400, 700, 1200, 2400]) {
    test(`the first flag typed into a note does not move the card's parts or the box at ${width} px`, async ({ page }) => {
      await page.setViewportSize({ width: width + 100, height: 900 });
      await gotoHarness(page);
      await page.evaluate((w) => {
        document.querySelector('#detail-streaks-container').style.width = `${w}px`;
        [0, 1].forEach((d) => Object.assign(window.__demos[d].streaks[1], { curation: 'Keep', notes: 'three K98' }));
        window.__show(1);
      }, width);
      const measure = () => page.evaluate(() => {
        const card = document.querySelectorAll('#detail-streaks-list .highlight-card')[1];
        const box = card.querySelector('.streak-notes-input').getBoundingClientRect();
        return {
          parts: ['.highlight-pick', '.streak-kills', '.highlight-main', '.highlight-try', '.highlight-state', '.highlight-fields'].map((part) => {
            const r = card.querySelector(part).getBoundingClientRect();
            return [part, Math.round(r.left), Math.round(r.top), Math.round(r.width)];
          }),
          box: [Math.round(box.left), Math.round(box.top), Math.round(box.width)],
        };
      });
      await expect(flag(page)).toHaveCount(0);
      const before = await measure();
      await noteBox(page, 1).click();
      await noteBox(page, 1).pressSequentially(' too', { delay: 30 });
      await expect(flag(page)).toHaveCount(1);
      expect(await measure()).toEqual(before);
    });
  }

  test('a Skip row stays dimmed while a note is typed on it', async ({ page }) => {
    await gotoHarness(page);
    await page.evaluate(() => { window.__demos[1].streaks[1].curation = 'Skip'; window.__show(1); });
    const row = list(page).locator('.highlight-card').nth(1);
    await expect(row.locator('.highlight-main')).toHaveCSS('opacity', '0.5');
    await noteBox(page, 1).click();
    await noteBox(page, 1).pressSequentially('why', { delay: 30 });
    await page.waitForTimeout(400);
    await expect(row.locator('.highlight-main')).toHaveCSS('opacity', '0.5');
  });
});
