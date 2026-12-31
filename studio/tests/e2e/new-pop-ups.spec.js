// The new look's windows (pop_ups.css, pop_ups.js), each opened in the real app shell:
// they fit a big and the smallest window, share one box and one filled button, and are
// today's again with the look off.
import { test, expect } from './fixtures.js';
import { bootPopUps, fillLists, openPopUp, POP_UPS, showMessages, stretchNames } from './new-pop-ups-data.js';

// With the scroll bars drawn, as in Studio: they take room from what they scroll.
test.use({ launchOptions: { ignoreDefaultArgs: ['--hide-scrollbars'] } });

const names = Object.keys(POP_UPS);
/** The windows that show a list or a table. */
const LISTS = ['question', 'movedDemos', 'localCopies', 'whichDemo', 'pinnedFolders', 'rescan', 'combine', 'settingValues', 'needsAttention', 'findByPlayer', 'foundByPlayer', 'teams', 'whatsNew', 'report', 'reportReady'];
const bootFor = (page, name, more = {}) => bootPopUps(page, { ...POP_UPS[name][2], ...more });

/** What of a window sits outside the room its box leaves it, or is wider than its own
 * room with no "…" to say so, and whether the box itself sits outside Studio's window. */
const misfits = (popUp) => popUp.evaluate((modal) => {
  const content = modal.querySelector('.modal-content');
  const box = content.getBoundingClientRect();
  const { paddingLeft, paddingRight } = getComputedStyle(content);
  const left = box.left + parseFloat(paddingLeft);
  const right = box.right - parseFloat(paddingRight);
  const called = (el) => `${el.tagName} ${el.id || el.className || el.textContent.trim().slice(0, 40)}`;
  const found = [];
  if (box.left < 0 || box.top < 0 || box.right > innerWidth || box.bottom > innerHeight) found.push(`the box, ${[box.left, box.top, box.right, box.bottom].map(Math.round)}`);
  for (const el of [content, ...content.querySelectorAll('*')]) {
    if (el.matches('button, input, select, textarea, h2, p, td, li, label, span, summary')) {
      const at = el.getBoundingClientRect();
      if (at.width && (at.left < left - 1 || at.right > right + 1)) found.push(`${called(el)} sticks out`);
    }
    if (!el.matches('input, select, textarea') && el.clientWidth && el.scrollWidth > el.clientWidth + 1 && getComputedStyle(el).textOverflow !== 'ellipsis') {
      found.push(`${called(el)} is cut, ${el.scrollWidth} in ${el.clientWidth}`);
    }
  }
  return found;
});

/** What the keyboard can't use as it should in a window, going down through its controls
 * and up again: one it scrolls to that is still covered or out of sight, or whose ring is
 * under what stays put, or cut by a part that scrolls or clips. */
const keyboardTrouble = async (popUp) => {
  // The ring shows for the keyboard only; a message in the corner may cover any window.
  await popUp.page().keyboard.press('Shift');
  const { checked, found } = await popUp.evaluate((modal) => {
    document.querySelector('#toast-container')?.remove();
    const called = (el) => `${el.tagName} ${el.id || el.className || el.textContent.trim().slice(0, 40)}`;
    const controls = [...modal.querySelectorAll('button, input, select, textarea, summary, a[href], [tabindex="0"]')]
      .filter((el) => !el.disabled && el.offsetWidth && el.getClientRects().length);
    const found = new Set();
    /** The table header or row of buttons that stays put over a point beside `el`. */
    const under = (el, x, y) => {
      for (let part = document.elementFromPoint(x, y); part && part !== modal && !part.contains(el); part = part.parentElement) {
        if (getComputedStyle(part).position === 'sticky') return part;
      }
      return null;
    };
    for (const el of [...controls, ...controls.toReversed()]) {
      el.focus();
      if (document.activeElement !== el) {
        found.add(`${called(el)} takes no focus`);
        continue;
      }
      const at = el.getBoundingClientRect();
      const middle = at.left + at.width / 2;
      const top = document.elementFromPoint(middle, at.top + at.height / 2);
      if (!top || !(el.contains(top) || top.contains(el))) found.add(`${called(el)} is covered${top ? ` by ${called(top)}` : ''}`);
      const style = getComputedStyle(el);
      if (style.outlineStyle !== 'solid') found.add(`${called(el)} has no ring`);
      const ring = parseFloat(style.outlineWidth) + parseFloat(style.outlineOffset);
      for (const y of [at.top - ring + 0.5, at.bottom + ring - 0.5]) {
        const cover = under(el, middle, y);
        if (cover) found.add(`the ring of ${called(el)} is under ${called(cover)}`);
      }
      for (let part = el.parentElement; part && part !== modal; part = part.parentElement) {
        if (getComputedStyle(part).overflowY === 'visible') continue;
        const edge = part.getBoundingClientRect();
        const left = edge.left + part.clientLeft;
        const above = edge.top + part.clientTop;
        const cut = [
          at.left - ring < left - 0.5 && 'left', at.right + ring > left + part.clientWidth + 0.5 && 'right',
          at.top - ring < above - 0.5 && 'top', at.bottom + ring > above + part.clientHeight + 0.5 && 'bottom',
        ].filter(Boolean);
        if (cut.length) found.add(`the ring of ${called(el)} is cut at the ${cut.join(', ')} by ${called(part)}`);
      }
    }
    return { checked: controls.length, found: [...found] };
  });
  expect(checked).toBeGreaterThan(0);
  return found;
};

/** The buttons drawn filled: the one a window's answer is on. */
const filledButtons = (popUp) => popUp.locator('button:visible').evaluateAll((all) => all
  .filter((b) => getComputedStyle(b).backgroundColor !== 'rgba(0, 0, 0, 0)').map((b) => b.id || b.textContent));

for (const [width, height] of [[1440, 900], [800, 600]]) {
  for (const name of names) {
    test(`${name} fits a ${width} by ${height} window`, async ({ page }) => {
      await page.setViewportSize({ width, height });
      await bootFor(page, name);
      const popUp = await openPopUp(page, name);
      expect(await misfits(popUp)).toEqual([]);
      // One look for all of them, and one answer that stands out.
      const box = popUp.locator('.modal-content');
      await expect(box).toHaveCSS('border-radius', '16px');
      // Find by Player's and Needs attention's last buttons bring their own room.
      const lastButtonsStay = ['findByPlayer', 'foundByPlayer', 'needsAttention'].includes(name);
      await expect(box).toHaveCSS('padding', lastButtonsStay ? '24px 24px 0px' : '24px');
      expect((await filledButtons(popUp)).length).toBeLessThanOrEqual(1);
      // Again with its lists full, by keyboard.
      expect(await fillLists(popUp) > 0).toBe(LISTS.includes(name));
      expect(await misfits(popUp)).toEqual([]);
      expect(await keyboardTrouble(popUp)).toEqual([]);
    });
  }
}

for (const name of ['question', 'answers', 'unsaved', 'removeDemos', 'recovery', 'obsRecording', 'movedDemos', 'localCopies', 'copying', 'whichDemo', 'pinnedFolders', 'rescan', 'combine', 'takePictures', 'needsAttention', 'captureNeeds', 'foundByPlayer', 'report', 'reportReady']) {
  test(`${name} fits the smallest window with long names and folders`, async ({ page }) => {
    await page.setViewportSize({ width: 800, height: 600 });
    await bootFor(page, name);
    const popUp = await openPopUp(page, name);
    expect(await stretchNames(popUp)).toBeGreaterThan(0);
    expect(await misfits(popUp)).toEqual([]);
  });
}

test('the check by keyboard sees a ring that a list cuts, and a control under a header', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 600 });
  await bootFor(page, 'foundByPlayer');
  const popUp = await openPopUp(page, 'foundByPlayer');
  await fillLists(popUp);
  expect(await keyboardTrouble(popUp)).toEqual([]);
  await popUp.locator('#find-by-player-folders').evaluate((list) => { list.style.padding = '0'; });
  await popUp.locator('.find-by-player-table-wrap').evaluate((wrap) => { wrap.style.scrollPadding = '0'; });
  const found = (await keyboardTrouble(popUp)).join('\n');
  expect(found).toMatch(/ring of BUTTON find-by-player-remove is cut at the left, top/);
  expect(found).toMatch(/INPUT find-by-player-row-cb is (covered by|under) TH/);
});

/** Expects a window's last buttons whole inside its box and on screen. */
async function expectButtonsOnScreen(popUp, count) {
  const buttons = popUp.locator('.find-by-player-footer button');
  await expect(buttons).toHaveCount(count);
  const box = await popUp.locator('.modal-content').boundingBox();
  for (const button of await buttons.all()) {
    const at = await button.boundingBox();
    expect(at.y + at.height).toBeLessThanOrEqual(box.y + box.height);
    await expect(button).toBeInViewport({ ratio: 1 });
  }
}

// 960 by 600 is a 1440 by 900 window at 150% Windows scaling.
for (const [width, height] of [[800, 600], [960, 600], [800, 420]]) {
  test(`Find by Player and Needs attention keep their buttons on screen at ${width} by ${height}`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await bootFor(page, 'foundByPlayer');
    const found = await openPopUp(page, 'foundByPlayer');
    await fillLists(found);
    await expect(found.locator('#find-by-player-match-legend')).toBeVisible();
    // More than the box can show at once, or this shows nothing.
    const box = found.locator('.modal-content');
    expect(await box.evaluate((el) => el.scrollHeight > el.clientHeight)).toBe(true);
    await expectButtonsOnScreen(found, 3);
    // The wheel brings the results up, and the buttons stay.
    await box.hover({ position: { x: 100, y: 40 } });
    await page.mouse.wheel(0, 2000);
    await expect.poll(() => box.evaluate((el) => Math.ceil(el.scrollTop + el.clientHeight) >= el.scrollHeight)).toBe(true);
    await expectButtonsOnScreen(found, 3);
    // Opened again it starts at its name.
    await found.locator('#find-by-player-close-btn').click();
    await expect(found).toBeHidden();
    await openPopUp(page, 'findByPlayer');
    await expect(found.locator('h2')).toBeInViewport({ ratio: 1 });
    // And while it searches, with the bar shown.
    await page.evaluate(() => { window.__mockInvokeHandlers.find_demos_by_player = () => new Promise(() => {}); });
    await found.locator('#find-by-player-search-btn').click();
    await expect(found.locator('#find-by-player-progress')).toBeVisible();
    await expectButtonsOnScreen(found, 3);
    await found.locator('#find-by-player-close-btn').click();

    const attention = await openPopUp(page, 'needsAttention');
    await fillLists(attention);
    await expectButtonsOnScreen(attention, 1);
  });
}

test('after a search in the smallest window the first two finds show above the buttons', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 600 });
  await bootFor(page, 'foundByPlayer');
  const popUp = await openPopUp(page, 'foundByPlayer');
  const footer = await popUp.locator('.find-by-player-footer').boundingBox();
  const table = await popUp.locator('.find-by-player-table-wrap').boundingBox();
  const second = await popUp.locator('#find-by-player-body tr').nth(1).boundingBox();
  expect(second.y + second.height).toBeLessThanOrEqual(Math.min(footer.y, table.y + table.height));
});

test('a window a little higher still shows a find above the buttons, its folder list full', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 710 });
  await bootFor(page, 'foundByPlayer');
  const popUp = await openPopUp(page, 'foundByPlayer');
  await fillLists(popUp);
  const footer = await popUp.locator('.find-by-player-footer').boundingBox();
  const first = await popUp.locator('#find-by-player-body tr').first().boundingBox();
  expect(first.y + first.height).toBeLessThanOrEqual(footer.y);
});

test('a window’s scroll bar stands out from what it is on, 3 to 1', async ({ page }) => {
  await bootFor(page, 'foundByPlayer');
  const popUp = await openPopUp(page, 'foundByPlayer');
  const ratios = await popUp.locator('.modal-content').evaluate((box) => {
    const light = (colour) => {
      const [r, g, b] = colour.match(/[\d.]+/g).slice(0, 3).map((v) => v / 255).map((v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
      return 0.2126 * r + 0.7152 * g + 0.0722 * b;
    };
    const thumb = light(getComputedStyle(box).scrollbarColor.match(/rgba?\([^)]*\)/)[0]);
    return [box, box.querySelector('.table-wrapper')].map((el) => (thumb + 0.05) / (light(getComputedStyle(el).backgroundColor) + 0.05));
  });
  for (const ratio of ratios) expect(ratio).toBeGreaterThanOrEqual(3);
});

test('Find by Player cuts no tick, kind or length', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 600 });
  await bootFor(page, 'foundByPlayer');
  const popUp = await openPopUp(page, 'foundByPlayer');
  await expect(popUp.locator('#find-by-player-body')).toContainText('2:00:08');
  await expect(popUp.locator('#find-by-player-body')).toContainText('2:00:00');
  // A long player's name may end in "…".
  const cut = await popUp.locator('#find-by-player-body td:not(:nth-child(5))').evaluateAll((cells) => cells
    .filter((td) => td.scrollWidth > td.clientWidth).map((td) => `${td.cellIndex}: ${td.textContent}`));
  expect(cut).toEqual([]);
});

test('Find by Player leaves a file’s name room in the smallest window', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 600 });
  await bootFor(page, 'foundByPlayer');
  const popUp = await openPopUp(page, 'foundByPlayer');
  await fillLists(popUp); // so both the box and its table have a scroll bar
  expect(await popUp.locator('#find-by-player-body td:nth-child(6)').first().evaluate((td) => td.clientWidth)).toBeGreaterThanOrEqual(90);
});

test('the pinned folders are listed in the same quiet panel as other lists', async ({ page }) => {
  await bootFor(page, 'pinnedFolders');
  const popUp = await openPopUp(page, 'pinnedFolders');
  await expect(popUp.locator('.pinned-review-list')).toHaveCSS('border-radius', '10px');
});

test('Setting Values says in green that its values are the running game’s', async ({ page }) => {
  await bootFor(page, 'settingValues');
  const popUp = await openPopUp(page, 'settingValues');
  const on = await page.evaluate(() => {
    const probe = document.body.appendChild(document.createElement('i'));
    probe.style.color = 'var(--on)';
    return getComputedStyle(probe).color;
  });
  await expect(popUp.locator('.setting-values-live')).toHaveCSS('color', on);
});

test('with the new look off a window is drawn and worded as today, also after switching it off', async ({ page }) => {
  await bootFor(page, 'gameOpen', { on: false });
  const popUp = await openPopUp(page, 'gameOpen');
  const title = popUp.locator('h2');
  const today = async () => {
    await expect(popUp.locator('.modal-content')).toHaveCSS('border-radius', '0px');
    await expect(title).toHaveText('Day of Defeat Is Already Running');
    await expect(popUp.locator('#process-modal-force-relaunch-btn')).toHaveText('Force Relaunch');
  };
  await today();
  const flip = () => page.evaluate(() => document.querySelector('#config-new-ui').click());
  await flip();
  await expect(title).toHaveText('The game is already open');
  await expect(popUp.locator('.modal-content')).toHaveCSS('border-radius', '16px');
  await flip();
  await today();
});

test('the window about an open game keeps its own words each time it opens', async ({ page }) => {
  await bootFor(page, 'gameOpen');
  const popUp = await openPopUp(page, 'gameOpen');
  const words = popUp.locator('#process-modal-body');
  await expect(words).toContainText("this batch can't run in it");
  await popUp.locator('#process-modal-cancel-btn').click();
  await expect(popUp).toBeHidden();
  await page.evaluate(async () => (await import('/src/guarded_launch.js')).requestProcessGuardedLaunch(() => {}));
  await expect(words).toContainText('starting the game a second time');
  await expect(popUp.locator('h2')).toHaveText('The game is already open');
});

test('Esc in the window about an open game drops the launch, as Cancel does (part of #2273)', async ({ page }) => {
  await bootFor(page, 'gameOpen');
  const popUp = await openPopUp(page, 'gameOpen');
  await page.keyboard.press('Tab');
  await expect(popUp.locator('#process-modal-force-relaunch-btn')).toBeFocused();
  await page.keyboard.press('Shift+Tab');
  await expect(popUp.locator('#process-modal-cancel-btn')).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(popUp).toBeHidden();
  expect(await calls(page, 'kill_engine_processes')).toEqual([]);
});

for (const [name, opener, closeButton] of [
  ['Setting Values', '#setting-values-btn', '#setting-values-close'],
  ['Check for Updates', '#update-check-btn', '#update-modal-close-btn'],
  ['About DoD Studio', '#about-menu-btn', '#about-modal-close-btn'],
]) {
  test(`the ${name} window keeps Tab, and Esc closes it (part of #2273)`, async ({ page }) => {
    await bootPopUps(page, { on: false });
    await page.evaluate((selector) => document.querySelector(selector).click(), opener);
    const popUp = page.getByRole('dialog', { name });
    const isInside = () => popUp.evaluate((el) => el.contains(document.activeElement));
    await expect(popUp).toBeVisible();
    expect(await isInside()).toBe(true);
    await popUp.locator(closeButton).focus();
    await page.keyboard.press('Tab');
    expect(await isInside()).toBe(true);
    await page.keyboard.press('Escape');
    await expect(popUp).toBeHidden();
  });
}

test('Esc closes the FFmpeg error log (part of #2273)', async ({ page }) => {
  await bootFor(page, 'errorLog');
  const popUp = await openPopUp(page, 'errorLog');
  await page.keyboard.press('Escape');
  await expect(popUp).toBeHidden();
});

test('a press on the dark area beside a question leaves the keyboard on its button (part of #2273)', async ({ page }) => {
  await bootFor(page, 'question');
  const popUp = await openPopUp(page, 'question');
  const cancel = popUp.getByRole('button', { name: 'Cancel' });
  await cancel.focus();
  const corner = { x: 4, y: 200 };
  expect(await page.evaluate(({ x, y }) => document.elementFromPoint(x, y).id, corner)).toBe('themed-confirm-modal');
  await page.mouse.click(corner.x, corner.y);
  await expect(popUp).toBeVisible();
  await expect(cancel).toBeFocused();
});

const calls = (page, cmd) => page.evaluate((c) => window.__mockInvocations.filter((i) => i.cmd === c), cmd);
/** The questions asked in Windows' own box, as the dialog plugin gets them. */
const windowsBoxes = (page) => page.evaluate(() => window.__mockInvocations.filter((i) => i.cmd.startsWith('plugin:dialog|') && i.cmd !== 'plugin:dialog|open').map((i) => i.args));

test('OBS left recording is asked in a window of the app’s own, and its answer stops OBS', async ({ page }) => {
  await bootFor(page, 'obsRecording');
  const popUp = await openPopUp(page, 'obsRecording');
  await expect(popUp.locator('h2')).toHaveText('OBS is still recording');
  expect(await windowsBoxes(page)).toEqual([]);
  await popUp.getByRole('button', { name: 'Stop and keep' }).click();
  await expect.poll(async () => (await calls(page, 'obs_recover_orphan')).length).toBe(1);
});

for (const [way, answer] of [
  ['Leave it', (page, popUp) => popUp.getByRole('button', { name: 'Leave it' }).click()],
  ['Esc', (page) => page.keyboard.press('Escape')],
]) {
  test(`${way} leaves OBS recording`, async ({ page }) => {
    await bootFor(page, 'obsRecording');
    const popUp = await openPopUp(page, 'obsRecording');
    await answer(page, popUp);
    await expect(popUp).toBeHidden();
    expect(await calls(page, 'obs_recover_orphan')).toEqual([]);
  });
}

test('the question about OBS waits until another window closes', async ({ page }) => {
  await bootFor(page, 'obsRecording', { recovery: { source_folder: 'D:/captures', completed_count: 4, pending_count: 5 } });
  const recovery = await openPopUp(page, 'recovery');
  const question = page.locator('#themed-confirm-modal');
  await expect.poll(async () => (await calls(page, 'obs_check_orphan')).length).toBe(1);
  await page.waitForTimeout(700); // two of its looks at whether the screen is free
  await expect(question).toBeHidden();
  await recovery.locator('#render-recovery-discard-btn').click();
  await expect(question.locator('h2')).toHaveText('OBS is still recording');
});

test('a yes about OBS never stops a take started since the question was asked', async ({ page }) => {
  await bootFor(page, 'obsRecording');
  const popUp = await openPopUp(page, 'obsRecording');
  await page.evaluate(() => {
    window.__mockInvokeHandlers.obs_check_orphan = () => ({ recording: true, ours: true, directory: 'D:\\captures\\session_2\\take0000' });
  });
  await popUp.getByRole('button', { name: 'Stop and keep' }).click();
  await expect(page.locator('#toast-container')).toContainText('OBS had already stopped recording.');
  expect(await calls(page, 'obs_recover_orphan')).toEqual([]);
});

test('with the new look off OBS left recording is asked in Windows’ box, as today', async ({ page }) => {
  await bootFor(page, 'obsRecording', { on: false });
  await expect.poll(async () => (await windowsBoxes(page)).length).toBe(1);
  const [box] = await windowsBoxes(page);
  expect(box).toMatchObject({ title: 'OBS is still recording', kind: 'warning' });
  expect(box.message).toContain('Stop it and keep the clip?');
  expect(JSON.stringify(box)).toMatch(/Stop and keep.*Leave it/);
  await expect(page.locator('#themed-confirm-modal')).toBeHidden();
});

/** Points HLAE at FFmpeg where Windows wants an administrator's yes first. */
const linkInProtectedFolder = (page) => page.evaluate(async () => {
  const ini = 'C:\\Program Files\\HLAE\\ffmpeg\\ffmpeg.ini';
  window.__mockInvokeHandlers.link_hlae_ffmpeg = ({ elevated }) => (elevated ? { ini } : { ini, needs_elevation: true });
  const { linkHlaeToFfmpeg } = await import('/src/config_wiring.js');
  linkHlaeToFfmpeg();
});

test('the administrator question opens over Setup, and its yes asks Windows', async ({ page }) => {
  await bootPopUps(page);
  await page.evaluate(() => document.querySelector('#setup-menu-btn').click());
  await expect(page.locator('#setup-step-title')).toBeVisible();
  await linkInProtectedFolder(page);
  const asked = page.locator('#themed-confirm-modal');
  await expect(asked.locator('h2')).toHaveText('Administrator rights needed');
  expect(await windowsBoxes(page)).toEqual([]);
  await asked.getByRole('button', { name: 'Ask Windows for permission' }).click();
  await expect.poll(async () => (await calls(page, 'link_hlae_ffmpeg')).map((c) => !!c.args.elevated)).toEqual([false, true]);
});

test('with the new look off the administrator question is Windows’ box', async ({ page }) => {
  await bootPopUps(page, { on: false });
  await linkInProtectedFolder(page);
  await expect.poll(async () => (await windowsBoxes(page)).map((box) => box.title)).toEqual(['Administrator rights needed']);
  await expect(page.locator('#themed-confirm-modal')).toBeHidden();
});

test('a map file’s download is the same dark card as the messages', async ({ page }) => {
  await bootPopUps(page);
  await showMessages(page);
  await page.evaluate(async () => {
    const { fetchWads } = await import('/src/missing_wads.js');
    fetchWads(['dod_anzio.wad'], 'C:/Games/Half-Life/hl.exe', { get: () => new Promise(() => {}) });
  });
  const look = (locator) => locator.evaluate((el) => ['backgroundColor', 'borderRadius', 'color'].map((p) => getComputedStyle(el)[p]));
  expect(await look(page.locator('#wad-download-status'))).toEqual(await look(page.locator('.toast').first()));
  const cancel = page.locator('#wad-download-cancel');
  await cancel.hover();
  await expect(cancel).not.toHaveCSS('background-color', 'rgba(0, 0, 0, 0)');
});

test('messages in the corner are dark cards, their buttons inside them', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 600 });
  await bootPopUps(page);
  await showMessages(page);
  const messages = page.locator('#toast-container .toast');
  await expect(messages).toHaveCount(4);
  const backgrounds = await messages.evaluateAll((all) => [...new Set(all.map((m) => getComputedStyle(m).backgroundColor))]);
  expect(backgrounds).toHaveLength(1);
  const outside = await messages.evaluateAll((all) => all.flatMap((m) => {
    const card = m.getBoundingClientRect();
    return [...m.querySelectorAll('button')].filter((b) => b.getBoundingClientRect().right > card.right).map((b) => b.textContent);
  }));
  expect(outside).toEqual([]);
});
