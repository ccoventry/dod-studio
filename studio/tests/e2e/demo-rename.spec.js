// demo_rename_ui.js — the Demo Auditor's Rename Demos panel (#469).
//
// Pins the preview built from the listed demos and both templates, that
// unticking and template errors keep demos out of the batch, that Rename
// sends only the renames (after a confirm) and the list follows them, that
// Undo puts them back, and that a settled template is saved.
import { test, expect } from './fixtures.js';

// native::demo_rename::DemoFacts, as serde sends it.
const MODIFIED = new Date(2026, 8, 28, 12).getTime() / 1000;
const facts = (fileName, extra = {}) => ({
  path: `C:\\demos\\${fileName}`, file_name: fileName, map: 'dod_anzio', modified_unix_secs: MODIFIED, size_bytes: 9,
  demo_type: 'pov', name: 'krod', kills: 31, deaths: 12, side: 'Axis',
  teams: [{ side: 'Allies', tag: 'dicE' }, { side: 'Axis', tag: 'gskiLL' }], error: null, ...extra,
});
const FACTS = [
  facts('pov1.dem'),
  facts('hltv1.dem', { demo_type: 'hltv', name: null, kills: null, deaths: null, side: null }),
  facts('broken.dem', { error: 'no frames', map: null, teams: [] }),
];

async function loadHarness(page, { undoable = null } = {}) {
  await page.addInitScript(({ list, undo }) => {
    window.__mockInvokeHandlers = window.__mockInvokeHandlers || {};
    window.__mockInvokeHandlers.demo_rename_list = () => list;
    window.__mockInvokeHandlers.demo_rename_undoable = () => window.__undoable ?? undo;
    window.__mockInvokeHandlers.demo_rename_apply = ({ renames }) => {
      window.__undoable = { log: 'x', count: renames.length, created_unix_secs: 1 };
      return { renamed: renames, failed: [], log: 'x' };
    };
    window.__mockInvokeHandlers.demo_rename_undo = () => {
      window.__undoable = null;
      return { renamed: [{ from: 'C:\\demos\\krod_31k_v_dicE_anzio.dem', to: 'C:\\demos\\pov1.dem' }], failed: [], log: 'x' };
    };
  }, { list: FACTS, undo: undoable });
  await page.goto('/tests/e2e/demo-rename.html');
  await page.waitForFunction(() => window.__harnessReady === true);
}

const newNames = (page) => page.locator('#rename-body tr td:nth-child(3)');

test('List Demos previews each type from its own template', async ({ page }) => {
  await loadHarness(page);
  await expect(page.locator('#rename-body td')).toHaveText('Choose a Target Folder above and click List Demos.');
  await page.click('#rename-list-btn');

  await expect(page.locator('#rename-body tr td:nth-child(2)')).toHaveText(['pov1.dem', 'hltv1.dem', 'broken.dem']);
  await expect(newNames(page)).toHaveText([
    'krod_31k_v_dicE_anzio.dem',
    'dicE_v_gskiLL_anzio_2026-09-28.dem',
    "couldn't be read: no frames",
  ]);
  await expect(page.locator('#rename-body tr td:nth-child(4)')).toHaveText(['POV', 'HLTV', 'POV']);
  await expect(page.locator('#rename-status')).toHaveText('3 demos, 2 to rename.');
  await expect(page.locator('#rename-apply-btn')).toHaveText('Rename 2 Demos');
  await expect(page.locator('#rename-apply-btn')).toBeEnabled();
});

test('a folder that cannot be listed is not called a failed rename', async ({ page }) => {
  await loadHarness(page);
  await page.evaluate(() => {
    window.__mockInvokeHandlers.demo_rename_list = () => Promise.reject('C:\\demos is not a folder');
  });
  await page.click('#rename-list-btn');
  await expect(page.locator('#toast-container')).toContainText('Listing demos failed: C:\\demos is not a folder');
  // Nor an empty folder (#2273).
  await expect(page.locator('#rename-status')).toHaveText('');
  await expect(page.locator('#rename-body td')).toHaveText('Choose a Target Folder above and click List Demos.');
});

test('unticking a demo, or a template with errors, keeps it out', async ({ page }) => {
  await loadHarness(page);
  await page.click('#rename-list-btn');
  await page.locator('#rename-body tr').nth(0).locator('input').uncheck();
  await expect(newNames(page).nth(0)).toHaveText('not ticked');
  await expect(page.locator('#rename-select-all')).not.toBeChecked();
  await expect(page.locator('#rename-status')).toHaveText('3 demos, 1 to rename.');

  await page.fill('#rename-hltv-template', '{row}_{map}');
  await expect(page.locator('#rename-hltv-errors')).toContainText('{row}');
  await expect(newNames(page).nth(1)).toHaveText('its template has a problem (see above)');
  await expect(page.locator('#rename-apply-btn')).toBeDisabled();

  await page.click('#rename-hltv-reset');
  await expect(page.locator('#rename-hltv-errors')).toBeHidden();
  await expect(page.locator('#rename-apply-btn')).toHaveText('Rename 1 Demo');
});

test('a chip goes into the template field last used, and a settled template is saved', async ({ page }) => {
  await loadHarness(page);
  await page.click('#rename-list-btn');
  await page.fill('#rename-pov-template', '{map}_');
  await page.locator('#rename-pov-template').press('End');
  await page.click('.rename-chip:text-is("{name}")');
  await expect(page.locator('#rename-pov-template')).toHaveValue('{map}_{name}');
  await expect(newNames(page).nth(0)).toHaveText('anzio_krod.dem');
  expect(await page.evaluate(() => window.__changes)).toBeGreaterThan(0);
});

test('the |fallback chip goes inside the placeholder, ready for the word', async ({ page }) => {
  await loadHarness(page);
  await page.click('#rename-list-btn');
  await page.fill('#rename-pov-template', '{team_name}');
  await page.locator('#rename-pov-template').press('End');
  const chip = page.locator('.rename-chip:text-is("|fallback")');
  // The tooltip names every placeholder it works on.
  await expect(chip).toHaveAttribute('title', /\{name\} \{full_name\} \{faction\} \{enemy_faction\} \{team_name\} \{opponent\} \{allies\} \{axis\} \{team1\} \{team2\}/);
  await chip.click();
  await page.keyboard.type('mix');
  await expect(page.locator('#rename-pov-template')).toHaveValue('{team_name|mix}');
  await expect(page.locator('#rename-pov-errors')).toBeHidden();
  await expect(page.locator('.rename-chip:text-is("{team_name}")')).toHaveAttribute('title', /your word after \|/);
  await expect(page.locator('.rename-chip:text-is("{map}")')).not.toHaveAttribute('title', /your word after \|/);
});

test('Lowercase the whole name lower-cases every new name and is saved', async ({ page }) => {
  await loadHarness(page);
  await page.click('#rename-list-btn');
  const before = await page.evaluate(() => window.__changes);
  await page.check('#rename-lowercase');
  await expect(newNames(page).nth(0)).toHaveText('krod_31k_v_dice_anzio.dem');
  await expect(newNames(page).nth(1)).toHaveText('dice_v_gskill_anzio_2026-09-28.dem');
  expect(await page.evaluate(() => window.__changes)).toBeGreaterThan(before);
});

test('the HLTV template keeps every chip but greys out the POV-only ones', async ({ page }) => {
  await loadHarness(page);
  await page.click('#rename-list-btn');
  const faction = page.locator('.rename-chip:text-is("{faction}")');
  await page.locator('#rename-pov-template').focus();
  await expect(faction).toBeEnabled();
  await page.locator('#rename-hltv-template').focus();
  await expect(faction).toBeVisible();
  await expect(faction).toBeDisabled();
  await expect(faction).toHaveAttribute('title', /only works in the POV template/);
  await expect(page.locator('.rename-chip:text-is("{allies}")')).toBeEnabled();
  // One labelled row per group, the modifiers (with :first) last.
  await expect(page.locator('.placeholder-chip-group-label')).toHaveText(['Player', 'Sides', 'Teams', 'Demo', 'Format']);
  await expect(page.locator('.placeholder-chip-group[data-group="player"] .rename-chip:disabled')).toHaveCount(4);
  await expect(page.locator('.placeholder-chip-group[data-group="format"] .rename-chip')).toHaveText([':lower', ':upper', ':first', '|fallback']);

  await page.fill('#rename-hltv-template', '{kills}_{map}');
  await expect(page.locator('#rename-hltv-errors')).toContainText('only works in the POV template');
  await expect(newNames(page).nth(1)).toHaveText('its template has a problem (see above)');
});

test('Rename confirms, sends only the renames, follows them, and Undo puts them back', async ({ page }) => {
  await loadHarness(page);
  await page.click('#rename-list-btn');
  await page.click('#rename-apply-btn');
  await expect(page.locator('#themed-confirm-title')).toHaveText('Rename 2 demos?');
  await expect(page.locator('#themed-confirm-message')).toContainText('They are in C:\\demos.');
  await page.click('#themed-confirm-ok-btn');

  const sent = await page.evaluate(() => window.__mockInvocations.find((c) => c.cmd === 'demo_rename_apply').args.renames);
  expect(sent).toEqual([
    { from: 'C:\\demos\\pov1.dem', to: 'C:\\demos\\krod_31k_v_dicE_anzio.dem', size_bytes: 9, modified_unix_secs: MODIFIED },
    { from: 'C:\\demos\\hltv1.dem', to: 'C:\\demos\\dicE_v_gskiLL_anzio_2026-09-28.dem', size_bytes: 9, modified_unix_secs: MODIFIED },
  ]);
  // The list now holds the new names, which the templates already give.
  await expect(page.locator('#rename-body tr td:nth-child(2)')).toHaveText(
    ['krod_31k_v_dicE_anzio.dem', 'dicE_v_gskiLL_anzio_2026-09-28.dem', 'broken.dem']);
  await expect(newNames(page).nth(0)).toHaveText('already named this way');
  // #958: the line says how many were renamed and how long it took.
  await expect(page.locator('#rename-status')).toHaveText(/^Renamed 2 demos in \d+\.\d s\.$/);
  await expect(page.locator('#rename-undo-btn')).toBeEnabled();

  await page.click('#rename-undo-btn');
  await expect(page.locator('#rename-body tr td:nth-child(2)').nth(0)).toHaveText('pov1.dem');
  await expect(page.locator('#rename-undo-btn')).toBeDisabled();
});

test('Undo is ready at start when an earlier batch can be put back', async ({ page }) => {
  await loadHarness(page, { undoable: { log: 'x', count: 4, created_unix_secs: MODIFIED, folders: ['C:\\demos'] } });
  await expect(page.locator('#rename-undo-btn')).toBeEnabled();
  await expect(page.locator('#rename-undo-btn')).toHaveAttribute('title', /Put back the 4 demos in C:\\demos renamed/);
});

test('List Demos shows a bar from the first moment, counting cached demos first', async ({ page }) => {
  await loadHarness(page);
  await page.evaluate(() => {
    window.__mockInvokeHandlers.demo_rename_list = () => new Promise((resolve) => { window.__finishList = resolve; });
  });
  await page.click('#rename-list-btn');
  const bar = page.locator('#rename-progress');
  // The harness has no stylesheet, so the bar has no height: check hidden.
  await expect(bar).toHaveJSProperty('hidden', false);
  await expect(page.locator('#rename-status')).toHaveText('Checking the analyzer cache…');
  await page.evaluate(() => window.__mockEmit('demo_rename_progress', { done: 5, total: 6, cached: 5, parsed: 0 }));
  await expect(page.locator('#rename-status')).toHaveText('Reading demos: 5 / 6 (5 from the analyzer cache)');
  await expect(bar.locator('.progress-bar-fill')).toHaveAttribute('style', /width: 83%/);
  await page.evaluate(() => window.__finishList([]));
  await expect(bar).toHaveJSProperty('hidden', true);
});

test('Rename and Undo count the files on a bar, and end with how many and how long (#958)', async ({ page }) => {
  await loadHarness(page);
  await page.evaluate(() => {
    window.__mockInvokeHandlers.demo_rename_apply = ({ renames }) => new Promise((resolve) => {
      window.__finishApply = () => {
        window.__undoable = { log: 'x', count: renames.length, created_unix_secs: 1 };
        resolve({ renamed: renames, failed: [], log: 'x' });
      };
    });
  });
  await page.click('#rename-list-btn');
  await page.click('#rename-apply-btn');
  await page.click('#themed-confirm-ok-btn');
  const bar = page.locator('#rename-progress');
  // The harness has no stylesheet, so the bar has no height: check hidden.
  await expect(bar).toHaveJSProperty('hidden', false);
  await expect(page.locator('#rename-status')).toHaveText('Renaming 2 demos…');
  await expect(bar).toHaveClass(/indeterminate/);
  await expect(page.locator('#rename-apply-btn')).toBeDisabled();

  await page.evaluate(() => window.__mockEmit('demo_rename_apply_progress', { done: 1, total: 2 }));
  await expect(page.locator('#rename-status')).toHaveText('Renaming 1 of 2…');
  await expect(bar).not.toHaveClass(/indeterminate/);
  await expect(bar.locator('.progress-bar-fill')).toHaveAttribute('style', /width: 50%/);

  await page.evaluate(() => window.__finishApply());
  await expect(page.locator('#rename-status')).toHaveText(/^Renamed 2 demos in \d+\.\d s\.$/);
  await expect(bar).toHaveJSProperty('hidden', true);

  await page.evaluate(() => {
    window.__mockInvokeHandlers.demo_rename_undo = () => new Promise((resolve) => {
      window.__finishUndo = () => {
        window.__undoable = null;
        resolve({ renamed: [{ from: 'C:\\demos\\krod_31k_v_dicE_anzio.dem', to: 'C:\\demos\\pov1.dem' }], failed: [], log: 'x' });
      };
    });
  });
  await page.click('#rename-undo-btn');
  await expect(page.locator('#rename-status')).toHaveText('Putting back the last renames…');
  await page.evaluate(() => window.__mockEmit('demo_rename_apply_progress', { done: 1, total: 2 }));
  await expect(page.locator('#rename-status')).toHaveText('Putting back 1 of 2…');
  await page.evaluate(() => window.__finishUndo());
  await expect(page.locator('#rename-status')).toHaveText(/^Put back 1 demo in \d+\.\d s\.$/);
  await expect(bar).toHaveJSProperty('hidden', true);
});

test('another Target Folder empties the list, which was of the folder before it', async ({ page }) => {
  await loadHarness(page);
  await page.click('#rename-list-btn');
  await expect(page.locator('#rename-apply-btn')).toBeEnabled();
  await page.fill('#audit-target-folder-input', 'E:\\new');
  await expect(page.locator('#rename-body td')).toHaveText('Choose a Target Folder above and click List Demos.');
  await expect(page.locator('#rename-apply-btn')).toBeDisabled();
});

test('a demo that kept its name says why on its row, and a Rename without an Undo says so', async ({ page }) => {
  await loadHarness(page);
  await page.evaluate(() => {
    window.__mockInvokeHandlers.demo_rename_apply = ({ renames }) => ({
      renamed: [renames[1]], failed: [{ from: renames[0].from, to: renames[0].to, error: 'the file changed since it was listed' }], log: null, without_undo: 1,
    });
  });
  await page.click('#rename-list-btn');
  await page.click('#rename-apply-btn');
  await page.click('#themed-confirm-ok-btn');
  await expect(newNames(page).nth(0)).toContainText('kept its name: the file changed since it was listed');
  await expect(page.locator('#rename-status')).toContainText("These can't be undone: the list of their old names couldn't be saved.");
  // Another new name: the reason was about the one before.
  await page.fill('#rename-pov-template', '{map}');
  await expect(newNames(page).nth(0)).toHaveText('anzio.dem');
});

test('the reason stays when the rest of the batch frees a better name for the demo', async ({ page }) => {
  await loadHarness(page);
  await page.evaluate((list) => {
    window.__mockInvokeHandlers.demo_rename_list = () => list;
    window.__mockInvokeHandlers.demo_rename_apply = ({ renames }) => ({
      renamed: [renames[1]], failed: [{ ...renames[0], error: 'a file with the new name is already there' }], log: 'l', without_undo: 0,
    });
  }, [facts('a.dem'), facts('krod.dem', { name: 'other' })]);
  await page.fill('#rename-pov-template', '{name}');
  await page.click('#rename-list-btn');
  await expect(newNames(page).nth(0)).toContainText('krod_2.dem');
  await page.click('#rename-apply-btn');
  await page.click('#themed-confirm-ok-btn');
  await expect(newNames(page).nth(0)).toContainText('krod.dem');
  // The file in the way is not at the name the row plans now.
  await expect(newNames(page).nth(0)).toContainText('not renamed to krod_2.dem: a file with the new name is already there');
  // Another type's template changes nothing of it.
  await page.fill('#rename-hltv-template', '{map}');
  await expect(newNames(page).nth(0)).toContainText('not renamed to krod_2.dem');
});

test('a cancelled list gives no match numbers, also once {match} is typed after it', async ({ page }) => {
  await loadHarness(page);
  await page.evaluate((list) => {
    window.__mockInvokeHandlers.demo_rename_cancel = () => null;
    window.__mockInvokeHandlers.demo_rename_list = () => new Promise((resolve) => { window.__finishList = () => resolve(list); });
  }, FACTS);
  await page.click('#rename-list-btn');
  await page.click('#rename-cancel-btn');
  await page.evaluate(() => window.__finishList());
  await expect(page.locator('#rename-status')).toHaveText('Stopped. The demos read so far are listed.');
  await expect(page.locator('#rename-apply-btn')).toBeEnabled();
  await page.fill('#rename-pov-template', '{match}_{name}');
  await page.fill('#rename-hltv-template', '{match}_{map}');
  await expect(newNames(page).nth(0)).toHaveText('{match} and {half} need the whole folder: click List Demos and let it finish');
  await expect(page.locator('#rename-apply-btn')).toBeDisabled();
});

test('the last line of a Rename stays when the folder changed meanwhile', async ({ page }) => {
  await loadHarness(page);
  await page.evaluate(() => {
    window.__mockInvokeHandlers.demo_rename_apply = ({ renames }) => new Promise((resolve) => {
      window.__finishRename = () => resolve({ renamed: renames, failed: [], log: null, without_undo: renames.length });
    });
  });
  await page.click('#rename-list-btn');
  await page.click('#rename-apply-btn');
  await page.click('#themed-confirm-ok-btn');
  await page.fill('#audit-target-folder-input', 'E:\\new');
  await page.evaluate(() => window.__finishRename());
  await expect(page.locator('#rename-status')).toContainText("These can't be undone");
  await expect(page.locator('#rename-body td')).toHaveText('Choose a Target Folder above and click List Demos.');
});

test('a demo an Undo could not put back says why, and names the file in the way', async ({ page }) => {
  await loadHarness(page, { undoable: { log: 'l', count: 1, created_unix_secs: 1 } });
  await page.evaluate(() => {
    window.__mockInvokeHandlers.demo_rename_undo = () => ({
      renamed: [], failed: [{ from: 'C:\\demos\\pov1.dem', to: 'C:\\demos\\old.dem', error: 'a file named old.dem is there now' }], log: 'l', without_undo: 0,
    });
  });
  await page.click('#rename-list-btn');
  await page.click('#rename-undo-btn');
  await expect(newNames(page).nth(0)).toContainText('not put back: a file named old.dem is there now');
});

test('an Undo of an older batch, logged with the other slashes, still reaches its row', async ({ page }) => {
  await loadHarness(page, { undoable: { log: 'l', count: 2, created_unix_secs: 1 } });
  await page.evaluate((list) => {
    window.__mockInvokeHandlers.demo_rename_list = () => list;
    window.__mockInvokeHandlers.demo_rename_undo = () => ({
      renamed: [{ from: 'C:/demos\\a_new.dem', to: 'C:/demos\\a_old.dem' }],
      failed: [{ from: 'C:/demos\\b_new.dem', to: 'C:/demos\\b_old.dem', error: 'in use' }],
      log: 'l', without_undo: 0, given_up: [],
    });
  }, [facts('a_new.dem'), facts('b_new.dem')]);
  await page.click('#rename-list-btn');
  await page.click('#rename-undo-btn');
  await expect(page.locator('#rename-body tr td:nth-child(2)')).toHaveText(['a_old.dem', 'b_new.dem']);
  await expect(newNames(page).nth(1)).toContainText('not put back: in use');
  // Both are still in one folder, so they can't be offered one name.
  await expect(newNames(page).nth(0)).toContainText('krod_31k_v_dicE_anzio.dem');
  await expect(newNames(page).nth(1)).toContainText('krod_31k_v_dicE_anzio_2.dem');
});
