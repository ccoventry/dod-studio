// page_shell.js
// The new look's frame: a sidebar and a top bar around today's pages. Today's bars
// stay in the page, hidden (new_ui.css). A line in the sidebar presses their
// buttons, so everything that listens to those still hears them, and the sidebar
// marks the page those buttons say is open, whoever opened it. The File and Help
// menus and the update button are moved in whole, and moved back on hide.

import { STRINGS } from './strings.js';
import { shellPages, pageAt, configTabFor, isSettingsTab, projectCard } from './page_shell_logic.js';

const SVG = 'http://www.w3.org/2000/svg';
const GAME_ICON = 'M7 7h10a5 5 0 0 1 5 5v0a5 5 0 0 1-5 5H7a5 5 0 0 1-5-5v0a5 5 0 0 1 5-5zM7 10v4M5 12h4M15.5 11h.01M18 13h.01';
const HELP_ICON = 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18M9.5 9.5a2.5 2.5 0 1 1 3.5 2.3c-.6.3-1 .8-1 1.5M12 17h.01';
const CHEVRON_ICON = 'M7 10l5-5 5 5M7 14l5 5 5-5';

/** Today's bars, whose active button says where the window is. */
const BARS = {
  nav: { bar: '.nav-tabs', button: '.nav-tab-btn', key: 'nav' },
  subtab: { bar: '#capture-detail-subtabs', button: '.capture-detail-subtab-btn', key: 'captureSubtab' },
  configTab: { bar: '.config-tabs-nav', button: '.config-tab-btn', key: 'tab' },
};

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function icon(path, className = 'shell-icon') {
  const svg = document.createElementNS(SVG, 'svg');
  svg.setAttribute('viewBox', '0 0 24 24');
  svg.setAttribute('class', className);
  svg.setAttribute('aria-hidden', 'true');
  const shape = document.createElementNS(SVG, 'path');
  shape.setAttribute('d', path);
  svg.append(shape);
  return svg;
}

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

/** Moves `node` to the end of `parent`; the answer puts it back where it was. */
function borrow(node, parent) {
  const home = document.createComment('');
  node.before(home);
  parent.append(node);
  return () => home.replaceWith(node);
}

/**
 * @param {object} app  getProject() gives what the project card shows
 *   (`projectCard` in page_shell_logic.js).
 * @returns {{ show: () => void, hide: () => void }}  Each does nothing when
 *   the frame is already that way.
 */
export function createPageShell({ getProject }) {
  // What hide() undoes, last first; null while hidden.
  let undo = null;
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
      const line = sidebarItem({ label: page.label, iconPath: page.icon, title: page.reason, onPick: () => openPage(page, lastSettingsTab) });
      line.dataset.page = page.id;
      line.disabled = !page.opens;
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
        const isOpen = id === open?.id;
        // Into view only on a change of page: the list may be scrolled meanwhile.
        if (isOpen && !line.hasAttribute('aria-current')) line.scrollIntoView({ block: 'nearest' });
        if (isOpen) line.setAttribute('aria-current', 'page');
        else line.removeAttribute('aria-current');
      }),
      count: (project) => counts.forEach(([key, node]) => { node.textContent = project[key] || ''; }),
    };
  }

  /** The foot above Settings: the update button, Open the game and Help. */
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
    follow(['#btn-launch-standalone-game'], { childList: true, attributeFilter: ['disabled'] }, () => {
      const label = launch.disabled ? launch.textContent : STRINGS.NEW_UI.OPEN_GAME;
      game.disabled = launch.disabled;
      game.querySelector('.shell-item-label').textContent = label;
      game.setAttribute('aria-label', label);
    });
    const help = document.querySelector('.menu-dropdown[data-menu="help"]');
    const helpIcon = icon(HELP_ICON);
    help.querySelector('.menu-dropdown-btn').prepend(helpIcon);
    undo.push(borrow(help, foot), () => helpIcon.remove());
  }

  /** Runs `update` now, and again whenever `targets` change. */
  function follow(targets, options, update) {
    const observer = new MutationObserver(update);
    targets.forEach((selector) => observer.observe(document.querySelector(selector), options));
    undo.push(() => observer.disconnect());
    update();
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
    const note = el('span', 'shell-note');
    topbar.append(title, note);

    const drawCard = addProjectCard(sidebar);
    addFoot(foot);
    const tabs = [...document.querySelectorAll(BARS.nav.button)].map((b) => ({ nav: b.dataset.nav, label: b.textContent.trim() }));
    const pages = shellPages(tabs);
    const lines = addPages(pages, nav, foot);
    sidebar.append(nav, foot);
    document.querySelector('#app-container').prepend(sidebar, topbar);
    root.classList.add('new-ui');
    undo.push(() => {
      sidebar.remove();
      topbar.remove();
      root.classList.remove('new-ui');
      delete root.dataset.page;
    });

    follow(Object.values(BARS).map((b) => b.bar), { subtree: true, attributeFilter: ['class'] }, () => {
      const place = currentPlace();
      if (isSettingsTab(place.configTab)) lastSettingsTab = place.configTab;
      const page = pageAt(pages, place);
      root.dataset.page = page?.id ?? '';
      title.textContent = page?.label ?? '';
      note.textContent = page?.note ?? '';
      lines.mark(page);
    });
    // The header's session line is written again at every change to the project
    // (project_session.js) and the queue's footer whenever its demos change
    // (queue_footer.js), so they say when the card is out of date.
    follow(['#session-file-indicator', '#demo-list-footer'], { childList: true }, () => {
      const project = getProject();
      drawCard(project);
      lines.count(project);
    });
    window.dispatchEvent(new Event('resize'));
  }

  function hide() {
    if (!undo) return;
    undo.reverse().forEach((step) => step());
    undo = null;
    window.dispatchEvent(new Event('resize'));
  }

  return { show, hide };
}
