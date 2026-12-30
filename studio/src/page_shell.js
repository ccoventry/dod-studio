// page_shell.js
// The new look's frame: a sidebar and a top bar around today's pages. Today's bars
// stay in the page, hidden (new_ui.css). A line in the sidebar presses their
// buttons, so everything that listens to those still hears them, and the sidebar
// marks the page those buttons say is open, whoever opened it. The File menu and
// the update button are moved in whole, and moved back on hide. A page that none of
// today's buttons open (Help, Setup) is one of the frame's own: it covers the page
// they show until one of them is pressed.

import { STRINGS } from './strings.js';
import { borrow, el, find, icon } from './shell_nodes.js';
import { follow } from './follow.js';
import { PAGE_PICKED, isPageOff, setPageCovered } from './nav.js';
import { drawPageOff, nameOfTab } from './page_off.js';
import { createScrollPlaces } from './scroll_places.js';
import { MENU_OPEN_EVENT, PAGE_MENU } from './app_menu.js';
import { isAnyDialogOpen } from './themed_confirm.js';
import { shellPages, pageAt, coversToday, configTabFor, isSettingsTab, ownPage, projectCard } from './page_shell_logic.js';

const GAME_ICON = 'M7 7h10a5 5 0 0 1 5 5v0a5 5 0 0 1-5 5H7a5 5 0 0 1-5-5v0a5 5 0 0 1 5-5zM7 10v4M5 12h4M15.5 11h.01M18 13h.01';
const CHEVRON_ICON = 'M7 10l5-5 5 5M7 14l5 5 5-5';

/** Today's bars, whose active button says where the window is. */
const BARS = {
  nav: { bar: '.nav-tabs', button: '.nav-tab-btn', key: 'nav' },
  subtab: { bar: '#capture-detail-subtabs', button: '.capture-detail-subtab-btn', key: 'captureSubtab' },
  configTab: { bar: '.config-tabs-nav', button: '.config-tab-btn', key: 'tab' },
};

/** A line of the sidebar. Its label is its tooltip too, for the narrow window's
 *  icons, unless `title` says more. */
function sidebarItem({ label, iconPath, title = label, onPick }) {
  const button = el('button', 'shell-item');
  button.type = 'button';
  button.title = title;
  button.setAttribute('aria-label', label);
  button.append(icon(iconPath), el('span', 'shell-item-label', label));
  button.addEventListener('click', onPick);
  return button;
}

const barButton = (part, value) =>
  [...document.querySelectorAll(BARS[part].button)].find((b) => b.dataset[BARS[part].key] === value);

const activeValue = (part) => document.querySelector(`${BARS[part].button}.active`)?.dataset[BARS[part].key];

/** Where the window is, read off today's bars. */
const currentPlace = () => ({ nav: activeValue('nav'), subtab: activeValue('subtab'), configTab: activeValue('configTab') });

/** Goes to a page by pressing today's buttons, outermost first. */
function openPage(page, lastSettingsTab) {
  const configTab = configTabFor(page, activeValue('configTab'), lastSettingsTab);
  const opens = { ...page.opens, configTab };
  Object.keys(BARS).filter((part) => opens[part]).forEach((part) => barButton(part, opens[part])?.click());
}

/**
 * @param {object} app  getProject() gives what the project card shows
 *   (`projectCard` in page_shell_logic.js).
 * @returns {{ show: () => void, hide: () => void,
 *   openOwn: (id: string, onLeave?: () => void) => void, closeOwn: (id: string) => void }}
 *   show and hide do nothing when the frame is already that way. openOwn opens one of
 *   the frame's own pages; onLeave runs when another page takes its place. closeOwn
 *   goes back, if that own page is still the open one: to Help if it was opened there,
 *   else to the page beneath.
 */
export function createPageShell({ getProject }) {
  // What hide() undoes, last first; null while hidden.
  let undo = null;
  // The frame's own page that is open, `{ id, onLeave, from }`, or null. `from` is the
  // own page it was opened from, where that one has nothing to end when it is left.
  let own = null;
  // Marks and names the open page, while the frame shows.
  let drawPage = () => {};
  // Puts the keyboard on the page's title when what it was on is gone, never out of
  // an open window.
  let focusTitle = () => {};
  // Configuration's tab to go back to after Players: its first until another is open.
  let lastSettingsTab = document.querySelector(BARS.configTab.button).dataset[BARS.configTab.key];

  /** The File menu as the project card, kept in step with the project. */
  function addProjectCard(sidebar) {
    const menu = document.querySelector('.menu-dropdown[data-menu="file"]');
    const button = menu.querySelector('.menu-dropdown-btn');
    const badge = el('span', 'shell-badge', STRINGS.NEW_UI.PROJECT_BADGE);
    const dot = el('span', 'shell-unsaved-dot');
    badge.append(dot);
    const text = el('span', 'shell-project-text');
    const name = el('span', 'shell-project-name');
    const line = el('span', 'shell-project-line');
    text.append(name, line);
    const chevron = icon(CHEVRON_ICON, 'shell-icon shell-chevron');
    undo.push(borrow(menu, sidebar));
    button.append(badge, text, chevron);
    undo.push(() => {
      [badge, text, chevron].forEach((part) => part.remove());
      button.removeAttribute('title');
      button.removeAttribute('aria-label');
    });
    return (project) => {
      const card = projectCard(project);
      name.textContent = card.name;
      line.textContent = card.line;
      line.classList.toggle('shell-project-newer', card.newer);
      dot.hidden = !card.unsaved;
      button.title = card.title;
      button.setAttribute('aria-label', `${card.title}, ${card.line}`);
    };
  }

  /** The page lines: `{ mark(page) }` and `{ count({ clips, demos }) }` update them. */
  function addPages(pages, nav, foot) {
    const lines = new Map();
    const counts = [];
    const addPage = (page, parent) => {
      const line = sidebarItem({ label: page.label, iconPath: page.icon, onPick: () => (page.own ? openOwn(page.id) : openPage(page, lastSettingsTab)) });
      line.dataset.page = page.id;
      // Pressing it presses today's tab, which opens nothing.
      if (page.off) drawPageOff(line, STRINGS.NAV.pageOffReason(page.label), 'shell-item-count');
      if (page.count) {
        const count = el('span', 'shell-item-count');
        line.append(count);
        counts.push([page.count, count]);
      }
      lines.set(page.id, line);
      parent.append(line);
    };
    pages.groups.forEach((group) => {
      nav.append(el('div', 'shell-group', group.label));
      group.pages.forEach((page) => addPage(page, nav));
    });
    pages.foot.forEach((page) => addPage(page, foot));
    return {
      mark: (open) => lines.forEach((line, id) => {
        const isOpen = id === (open?.under ?? open?.id);
        // Into view only on a change of page: the list may be scrolled meanwhile.
        if (isOpen && !line.hasAttribute('aria-current')) line.scrollIntoView({ block: 'nearest' });
        if (isOpen) line.setAttribute('aria-current', 'page');
        else line.removeAttribute('aria-current');
      }),
      count: (project) => counts.forEach(([key, node]) => { node.textContent = project[key] || ''; }),
    };
  }

  /** The foot above Help and Settings: the update button and Open the game. */
  function addFoot(foot) {
    undo.push(borrow(document.querySelector('#update-chip'), foot));
    // Presses Highlight Details' Launch Game, and shows what that button does
    // while the game starts: its text, and no second press.
    const launch = document.querySelector('#btn-launch-standalone-game');
    const game = sidebarItem({
      label: STRINGS.NEW_UI.OPEN_GAME,
      iconPath: GAME_ICON,
      title: STRINGS.HIGHLIGHTS.LAUNCH_STANDALONE_TITLE,
      onPick: () => launch.click(),
    });
    game.dataset.action = 'open-game';
    foot.append(game);
    undo.push(follow(['#btn-launch-standalone-game'], { childList: true, attributeFilter: ['disabled'] }, () => {
      const label = launch.disabled ? launch.textContent : STRINGS.NEW_UI.OPEN_GAME;
      game.disabled = launch.disabled;
      game.querySelector('.shell-item-label').textContent = label;
      game.setAttribute('aria-label', label);
    }));
  }

  /** Help is a page here, so Alt + H and the arrows from the File menu open no menu
   *  (app_menu.js). */
  function openHelpAsPage() {
    const menu = document.querySelector('.menu-dropdown[data-menu="help"]');
    const open = () => openOwn('help');
    menu.dataset[PAGE_MENU] = '';
    menu.addEventListener(MENU_OPEN_EVENT, open);
    undo.push(() => {
      delete menu.dataset[PAGE_MENU];
      menu.removeEventListener(MENU_OPEN_EVENT, open);
    });
  }

  function openOwn(id, onLeave) {
    if (!undo || own?.id === id) return;
    const last = own;
    own = { id, onLeave, from: last && !last.onLeave ? last : null };
    last?.onLeave?.();
    drawPage();
    focusTitle();
  }

  function closeOwn(id) {
    if (own?.id === id) backTo(own.from);
  }

  function backTo(page) {
    own = page;
    drawPage();
    focusTitle();
    // What it covered may have been drawn while it had no size.
    window.dispatchEvent(new Event('resize'));
  }

  /** One of today's pages was picked, by the sidebar or by any of Studio's jumps. */
  function leaveOwn() {
    if (!own) {
      // Now, not when the bars are next looked at: a jump scrolls to its setting next.
      drawPage();
      return;
    }
    const { onLeave } = own;
    backTo(null);
    onLeave?.();
  }

  function show() {
    if (undo) return;
    undo = [];
    const root = document.documentElement;
    const sidebar = el('aside', 'shell-sidebar');
    const nav = el('nav', 'shell-nav');
    nav.setAttribute('aria-label', STRINGS.NEW_UI.SIDEBAR_LABEL);
    const foot = el('div', 'shell-foot');
    const topbar = el('div', 'shell-topbar');
    const title = el('h1', 'shell-title');
    title.tabIndex = -1;
    const note = el('span', 'shell-note');
    topbar.append(title, note);

    const drawCard = addProjectCard(sidebar);
    addFoot(foot);
    const tabs = [...document.querySelectorAll(BARS.nav.button)].map((b) => ({ nav: b.dataset.nav, label: nameOfTab(b), off: isPageOff(b) }));
    const pages = shellPages(tabs);
    const lines = addPages(pages, nav, foot);
    sidebar.append(nav, foot);
    document.querySelector('#app-container').prepend(sidebar, topbar);
    root.classList.add('new-ui');
    undo.push(() => {
      sidebar.remove();
      topbar.remove();
      root.classList.remove('new-ui', 'shell-own');
      delete root.dataset.page;
    });

    const places = createScrollPlaces(find('#pane-details-config'), () => root.dataset.page);
    undo.push(places.stop);
    drawPage = () => {
      const place = currentPlace();
      if (isSettingsTab(place.configTab)) lastSettingsTab = place.configTab;
      const page = own ? ownPage(own.id) : pageAt(pages, place);
      root.classList.toggle('shell-own', !!own);
      setPageCovered(coversToday(page));
      const id = page?.id ?? '';
      const another = root.dataset.page !== id;
      root.dataset.page = id;
      if (another) places.goTo(id);
      title.textContent = page?.label ?? '';
      note.textContent = page?.note ?? '';
      lines.mark(page);
    };
    undo.push(follow(Object.values(BARS).map((b) => b.bar), { subtree: true, attributeFilter: ['class'] }, drawPage));
    focusTitle = () => {
      if (isAnyDialogOpen() || sidebar.contains(document.activeElement)) return;
      // Demos and Clips have a title of their own in the page, and no top bar.
      const shown = document.querySelector(`.${root.dataset.page}-title`) ?? title;
      shown.tabIndex = -1;
      shown.focus({ preventScroll: true });
    };
    // Players and Settings differ by one of Configuration's tabs, which sends no
    // PAGE_PICKED: drawn as it is pressed, for the same reason as leaveOwn's.
    const configTabs = find(BARS.configTab.bar);
    const drawNow = () => drawPage();
    configTabs.addEventListener('click', drawNow);
    undo.push(() => configTabs.removeEventListener('click', drawNow));
    window.addEventListener(PAGE_PICKED, leaveOwn);
    undo.push(() => window.removeEventListener(PAGE_PICKED, leaveOwn));
    openHelpAsPage();
    // The header's session line is written again at every change to the project
    // (project_session.js) and the queue's footer whenever its demos change
    // (queue_footer.js), so they say when the card is out of date.
    undo.push(follow(['#session-file-indicator', '#demo-list-footer'], { childList: true }, () => {
      const project = getProject();
      drawCard(project);
      lines.count(project);
    }));
    window.dispatchEvent(new Event('resize'));
  }

  function hide() {
    if (!undo) return;
    leaveOwn();
    drawPage = () => {};
    focusTitle = () => {};
    setPageCovered(false);
    undo.reverse().forEach((step) => step());
    undo = null;
    window.dispatchEvent(new Event('resize'));
  }

  return { show, hide, openOwn, closeOwn };
}
