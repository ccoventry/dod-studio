import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ vegasScriptsStatus: vi.fn(), vegasInstallScripts: vi.fn(), vegasRemoveOldCopy: vi.fn() }));
vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: vi.fn() }));
const showToast = vi.fn();
vi.mock('./toast.js', () => ({ showToast: (...args) => showToast(...args) }));

const { startVegasScriptInstall } = await import('./vegas_script_install.js');
const { STRINGS } = await import('./strings.js');

const flush = () => new Promise((resolve) => setTimeout(resolve, 0));

/** The element the fake page last focused. */
let focused = null;

/** Just enough of an element for the window: text, flags, children, classes,
 *  focus and listeners. */
function fakeElement(tag = 'div') {
  const classes = new Set();
  const el = {
    tagName: tag.toUpperCase(),
    textContent: '',
    title: '',
    hidden: false,
    disabled: false,
    checked: false,
    indeterminate: false,
    type: '',
    style: {},
    dataset: {},
    children: [],
    handlers: {},
    get className() { return [...classes].join(' '); },
    set className(v) { classes.clear(); String(v).split(/\s+/).filter(Boolean).forEach((c) => classes.add(c)); },
    classList: { toggle: (c, on) => (on ? classes.add(c) : classes.delete(c)), contains: (c) => classes.has(c) },
    append(...kids) { el.children.push(...kids); },
    replaceChildren(...kids) { el.children = kids; },
    addEventListener(type, fn) { el.handlers[type] = fn; },
    click() { return el.handlers.click?.(); },
    focus() { focused = el; },
    getClientRects: () => (el.style.display === 'none' ? [] : [{}]),
  };
  return el;
}

/** Every element below `el`, depth first. */
function descendants(el) {
  return el.children.flatMap((kid) => [kid, ...descendants(kid)]);
}

const IDS = [
  'vegas-script-install-btn', 'vegas-script-install-mark', 'vegas-script-install-mark-text', 'vegas-scripts-modal', 'vegas-scripts-folder',
  'vegas-scripts-all', 'vegas-scripts-list', 'vegas-scripts-status', 'vegas-scripts-install-btn',
  'vegas-scripts-close-btn', 'vegas-scripts-help-btn',
];

let page;
let doc;
let docHandlers;
beforeEach(() => {
  showToast.mockClear();
  focused = null;
  docHandlers = {};
  page = Object.fromEntries(IDS.map((id) => [id, fakeElement()]));
  // As index.html has it.
  page['vegas-scripts-modal'].style.display = 'none';
  doc = {
    querySelector: (sel) => page[sel.slice(1)] ?? null,
    get activeElement() { return focused; },
    createElement: fakeElement,
    addEventListener: (type, fn) => { docHandlers[type] = fn; },
  };
});

const pressKey = (key) => docHandlers.keydown?.({ key });

const row = (id, installed, oldCopies = []) => ({ id, file_name: `DoD Studio ${id}.cs`, installed, old_copies: oldCopies });
const report = (...scripts) => ({ folder: 'D:\\Docs\\Vegas Script Menu', scripts });

/** The rows drawn in the list, by script id. */
function rows() {
  return Object.fromEntries(page['vegas-scripts-list'].children.map((li) => [li.dataset.scriptId, li]));
}
const boxOf = (li) => descendants(li).find((el) => el.type === 'checkbox');

function start(overrides) {
  return startVegasScriptInstall({ doc, openHelp: vi.fn(), ...overrides });
}

describe('the button mark (#1928)', () => {
  it('marks the button at start-up when a copy is out of date or has an old copy beside it', async () => {
    start({ status: async () => report(row('nameplates', 'different'), row('relink_clips', 'current', ['Relink Clips.cs'])) });
    await flush();
    const mark = page['vegas-script-install-mark'];
    expect(mark.hidden).toBe(false);
    expect(mark.textContent).toBe('⚠ 2');
    expect(mark.title).toContain('2 of your VEGAS scripts are out of date');
  });

  it("puts the mark's hover text in the button's description, and none at 0", async () => {
    let rowsNow = [row('nameplates', 'different')];
    const ui = start({ status: async () => report(...rowsNow) });
    await flush();
    const described = page['vegas-script-install-mark-text'];
    expect(described.textContent).toBe(STRINGS.VEGAS_SCRIPTS.buttonMarkTitle(1));
    rowsNow = [row('nameplates', 'current')];
    await ui.checkForMark();
    expect(described.textContent).toBe('');
    expect(page['vegas-script-install-mark'].textContent).toBe('');
  });

  it('counts a renamed script whose only copy is under its earlier name (#2067)', async () => {
    start({ status: async () => report(row('nameplates', 'missing', ['DoD Studio Nameplates.cs']), row('relink_clips', 'missing')) });
    await flush();
    expect(page['vegas-script-install-mark'].textContent).toBe('⚠ 1');
  });

  it('shows no mark for an online-only copy', async () => {
    start({ status: async () => report(row('nameplates', 'in_cloud'), row('relink_clips', 'current')) });
    await flush();
    expect(page['vegas-script-install-mark'].hidden).toBe(true);
  });

  it('shows no mark when every copy is current or missing', async () => {
    start({ status: async () => report(row('nameplates', 'current'), row('relink_clips', 'missing')) });
    await flush();
    expect(page['vegas-script-install-mark'].hidden).toBe(true);
  });

  it('shows no mark and no toast when the menu cannot be read at start-up', async () => {
    start({ status: async () => { throw 'no Documents'; } });
    await flush();
    expect(page['vegas-script-install-mark'].textContent).toBe('');
    expect(showToast).not.toHaveBeenCalled();
  });
});

describe('the window (#2067)', () => {
  it('lists each script with its title, description and state, ticking the out-of-date one', async () => {
    const ui = start({ status: async () => report(row('nameplates', 'current'), row('relink_clips', 'different')) });
    await ui.open();
    expect(page['vegas-scripts-modal'].style.display).toBe('flex');
    expect(page['vegas-scripts-folder'].textContent).toContain('D:\\Docs\\Vegas Script Menu');
    const { nameplates, relink_clips: relink } = rows();
    expect(descendants(nameplates).some((el) => el.textContent === STRINGS.VEGAS_SCRIPTS.SCRIPTS.nameplates.title)).toBe(true);
    expect(descendants(relink).some((el) => el.textContent === STRINGS.VEGAS_SCRIPTS.SCRIPTS.relink_clips.description)).toBe(true);
    expect(descendants(relink).some((el) => el.textContent === 'Out of date')).toBe(true);
    expect(relink.classList.contains('attention')).toBe(true);
    expect(boxOf(nameplates).checked).toBe(false);
    expect(boxOf(relink).checked).toBe(true);
    expect(page['vegas-scripts-install-btn'].textContent).toBe('Install 1 script');
    expect(page['vegas-scripts-install-btn'].disabled).toBe(false);
    expect(page['vegas-scripts-all'].indeterminate).toBe(true);
  });

  it('installs only the ticked scripts, toasts where they went and reads the menu again', async () => {
    let installed = 'missing';
    const install = vi.fn(async () => { installed = 'current'; return 'D:\\Docs\\Vegas Script Menu'; });
    const ui = start({ status: async () => report(row('nameplates', installed), row('relink_clips', installed)), install });
    await ui.open();
    // A first install ticks both; untick one.
    const box = boxOf(rows().nameplates);
    box.checked = false;
    box.handlers.change();
    expect(page['vegas-scripts-install-btn'].textContent).toBe('Install 1 script');
    await page['vegas-scripts-install-btn'].click();
    expect(install).toHaveBeenCalledWith(['relink_clips']);
    expect(showToast.mock.calls[0][0]).toContain('1 script copied to D:\\Docs\\Vegas Script Menu');
    expect(showToast.mock.calls[0][1]).toBe('success');
    expect(descendants(rows().relink_clips).some((el) => el.textContent === 'Installed')).toBe(true);
    expect(page['vegas-scripts-install-btn'].disabled).toBe(true);
  });

  it('keeps every control off while the copy runs', async () => {
    let finish;
    const ui = start({ status: async () => report(row('nameplates', 'missing')), install: () => new Promise((resolve) => { finish = resolve; }) });
    await ui.open();
    const running = page['vegas-scripts-install-btn'].click();
    expect(page['vegas-scripts-install-btn'].disabled).toBe(true);
    expect(page['vegas-scripts-all'].disabled).toBe(true);
    expect(boxOf(rows().nameplates).disabled).toBe(true);
    expect(page['vegas-scripts-status'].textContent).toBe(STRINGS.VEGAS_SCRIPTS.INSTALLING);
    finish('x');
    await running;
    expect(page['vegas-scripts-all'].disabled).toBe(false);
  });

  it('a failed install shows no success toast and leaves the window usable', async () => {
    const ui = start({ status: async () => report(row('nameplates', 'missing')), install: async () => { throw 'denied'; } });
    await ui.open();
    await page['vegas-scripts-install-btn'].click();
    expect(showToast).not.toHaveBeenCalled();
    expect(page['vegas-scripts-install-btn'].disabled).toBe(false);
  });

  it('Select all ticks every script, then none', async () => {
    const ui = start({ status: async () => report(row('nameplates', 'current'), row('relink_clips', 'missing')) });
    await ui.open();
    page['vegas-scripts-all'].handlers.change();
    expect(page['vegas-scripts-install-btn'].textContent).toBe('Install 2 scripts');
    expect(page['vegas-scripts-all'].checked).toBe(true);
    page['vegas-scripts-all'].handlers.change();
    expect(page['vegas-scripts-install-btn'].textContent).toBe('Install');
    expect(page['vegas-scripts-install-btn'].title).toBe(STRINGS.VEGAS_SCRIPTS.INSTALL_NONE_TITLE);
  });

  it('says in the window when the menu cannot be read', async () => {
    const ui = start({ status: async () => { throw 'Windows did not say where your Documents folder is'; } });
    await ui.open();
    expect(page['vegas-scripts-status'].textContent).toContain("Couldn't check the VEGAS scripts: Windows did not say");
    expect(page['vegas-scripts-install-btn'].disabled).toBe(true);
  });

  it('sends an old copy to the Recycle Bin only on its own button, then reads the menu again', async () => {
    let old = ['[DoD Studio] Old Name.cs'];
    const removeOldCopy = vi.fn(async () => { old = []; });
    const ui = start({ status: async () => report(row('nameplates', 'current', old)), removeOldCopy });
    await ui.open();
    expect(removeOldCopy).not.toHaveBeenCalled();
    const line = descendants(rows().nameplates).find((el) => el.className === 'vegas-scripts-old');
    expect(line.children[0].textContent).toBe('Old copy: [DoD Studio] Old Name.cs');
    await line.children[1].click();
    expect(removeOldCopy).toHaveBeenCalledWith('[DoD Studio] Old Name.cs');
    expect(showToast.mock.calls[0][0]).toContain('[DoD Studio] Old Name.cs is in the Recycle Bin');
    expect(descendants(rows().nameplates).some((el) => el.className === 'vegas-scripts-old')).toBe(false);
    expect(page['vegas-script-install-mark'].hidden).toBe(true);
  });

  it('shows an online-only copy as such, unticked', async () => {
    const ui = start({ status: async () => report(row('nameplates', 'in_cloud'), row('relink_clips', 'current')) });
    await ui.open();
    const { nameplates } = rows();
    expect(descendants(nameplates).some((el) => el.textContent === STRINGS.VEGAS_SCRIPTS.STATE_IN_CLOUD)).toBe(true);
    expect(boxOf(nameplates).checked).toBe(false);
  });

  it('ticks the new name of a script found only under its earlier one', async () => {
    const ui = start({ status: async () => report(row('nameplates', 'missing', ['DoD Studio Nameplates.cs']), row('relink_clips', 'current')) });
    await ui.open();
    expect(boxOf(rows().nameplates).checked).toBe(true);
    expect(boxOf(rows().relink_clips).checked).toBe(false);
  });

  it('Close hides the window and the help button opens the scripts page', async () => {
    const openHelp = vi.fn(async () => {});
    const ui = start({ status: async () => report(), openHelp });
    await ui.open();
    page['vegas-scripts-close-btn'].click();
    expect(page['vegas-scripts-modal'].style.display).toBe('none');
    page['vegas-scripts-help-btn'].click();
    expect(openHelp).toHaveBeenCalledWith(STRINGS.VEGAS_SCRIPTS.HELP_URL);
  });
});

describe('keyboard and focus (#2067)', () => {
  it('focuses Install when something is ticked', async () => {
    const ui = start({ status: async () => report(row('nameplates', 'different')) });
    await ui.open();
    expect(focused).toBe(page['vegas-scripts-install-btn']);
  });

  it('focuses the first tick box when nothing starts ticked, and Close when there are no rows', async () => {
    const ui = start({ status: async () => report(row('nameplates', 'current'), row('relink_clips', 'current')) });
    await ui.open();
    expect(page['vegas-scripts-install-btn'].disabled).toBe(true);
    expect(focused).toBe(boxOf(rows().nameplates));
    const empty = start({ status: async () => { throw 'no Documents'; } });
    await empty.open();
    expect(focused).toBe(page['vegas-scripts-close-btn']);
  });

  it('Close and Escape give the focus back to Add Scripts to VEGAS…', async () => {
    const ui = start({ status: async () => report(row('nameplates', 'different')) });
    await ui.open();
    page['vegas-scripts-close-btn'].click();
    expect(focused).toBe(page['vegas-script-install-btn']);
    await ui.open();
    focused = null;
    pressKey('Escape');
    expect(page['vegas-scripts-modal'].style.display).toBe('none');
    expect(focused).toBe(page['vegas-script-install-btn']);
  });

  it("Close and Escape give the focus back to what opened the window where the button is out of sight, as in the new look", async () => {
    page['vegas-script-install-btn'].style.display = 'none';
    const exportMenu = fakeElement('button');
    const ui = start({ status: async () => report(row('nameplates', 'different')) });
    exportMenu.focus();
    await ui.open();
    expect(focused).toBe(page['vegas-scripts-install-btn']);
    page['vegas-scripts-close-btn'].click();
    expect(focused).toBe(exportMenu);
    await ui.open();
    pressKey('Escape');
    expect(focused).toBe(exportMenu);
  });

  it('Escape does nothing while the window is shut', async () => {
    start({ status: async () => report(row('nameplates', 'different')) });
    pressKey('Escape');
    expect(focused).toBeNull();
  });

  it('keeps the focus in the window after Install', async () => {
    let installed = 'different';
    const install = vi.fn(async () => { installed = 'current'; return 'D:\\Docs'; });
    const ui = start({ status: async () => report(row('nameplates', installed)), install });
    await ui.open();
    await page['vegas-scripts-install-btn'].click();
    expect(page['vegas-scripts-install-btn'].disabled).toBe(true);
    expect(focused).toBe(page['vegas-scripts-close-btn']);
  });

  it("puts the focus on the row's tick box after Send to Recycle Bin", async () => {
    let old = ['DoD Studio Nameplates.cs'];
    const removeOldCopy = vi.fn(async () => { old = []; });
    const ui = start({ status: async () => report(row('nameplates', 'current', old), row('relink_clips', 'current')), removeOldCopy });
    await ui.open();
    const line = descendants(rows().nameplates).find((el) => el.className === 'vegas-scripts-old');
    await line.children[1].click();
    expect(focused).toBe(boxOf(rows().nameplates));
  });
});
