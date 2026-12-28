// settings_page.js
// The new look's Settings page: every setting of today's Configuration on one page, in
// sections with a list of them beside it. The settings are today's own controls, moved
// here while the look is on (settings_page_rows.js says which go where), so they save,
// check and warn as they do in today's tabs. Those tabs stay, hidden: Studio's own
// jumps to a setting press one, and the page scrolls to the section that took it.

import { STRINGS } from './strings.js';
import { borrow, button, el, find } from './shell_nodes.js';
import { follow } from './follow.js';
import { PAGE_PICKED } from './nav.js';
import { refreshCommandWarningsIfShown } from './nav_tabs.js';
import { SETTINGS_GROUPS, sectionOfTab, tabOfSection } from './settings_page_rows.js';

const S = STRINGS.SETTINGS_PAGE;
const TABS = '.config-tabs-nav';
const PLAYERS = '[data-tab="tab-players"]';
/** On a label of today's that the page's own text replaces (page_cards.css). */
const LEFT_OFF = 'leftOff';
/** How far under the top of the page a section still counts as the one being read. */
const READING_LINE_PX = 90;

const isError = (node) => !!node?.classList.contains('field-error-line');

/** `borrow`, with the message field_error.js puts right after a field's line. */
function borrowWithError(node, parent) {
  const line = node.nextElementSibling;
  const putBack = borrow(node, parent);
  if (isError(line)) parent.append(line);
  return () => {
    const now = node.nextElementSibling;
    putBack();
    if (isError(now)) node.after(now);
  };
}

const nodeOf = (spec) => (Array.isArray(spec) ? find(spec[0]).closest(spec[1]) : find(spec));

const isOn = (selectors) => selectors.some((selector) => find(selector).style.display !== 'none');

/** Today's labels in `nodes` that name the row's own field: not one that holds a
 *  control, nor one the row keeps. */
function labelsToLeaveOff(nodes, { keepLabels, keep = [], leaveOff = [] }) {
  const labels = keepLabels ? [] : nodes.flatMap((node) => [...node.querySelectorAll('label')])
    .filter((label) => !label.querySelector('input, select') && !keep.some((selector) => label.matches(selector)));
  return [...labels, ...leaveOff.map(find)];
}

/**
 * @returns {{ show: () => void, hide: () => void }}  Moves the settings onto the page,
 *   and back into today's tabs.
 */
export function createSettingsPage() {
  // What hide() undoes, last first; null while hidden.
  let undo = null;

  function leaveOff(node) {
    node.dataset[LEFT_OFF] = '';
    undo.push(() => delete node.dataset[LEFT_OFF]);
    // A hidden label still names its field to a screen reader, beside the row's own.
    const names = node.getAttribute('for');
    if (names === null) return;
    node.setAttribute('for', '');
    undo.push(() => node.setAttribute('for', names));
  }

  /** The row's name and what it does. Its tooltip is the one today's label has. */
  function rowHead(row, replaced) {
    const { label, hint } = S.ROWS[row.id];
    const head = el('div', 'page-row-head');
    const name = el(row.field ? 'label' : 'span', 'page-row-label', label);
    if (row.field) name.htmlFor = find(row.field).id;
    const source = replaced.find((node) => node.title) ?? replaced[0];
    if (source) undo.push(follow([source], { attributeFilter: ['title'] }, () => { name.title = source.title; }));
    head.append(name);
    if (hint) head.append(el('p', 'page-row-hint', hint));
    return head;
  }

  function addRow(row, card) {
    const node = el('div', row.id ? 'page-row' : 'page-row page-row-wide');
    const control = el('div', 'page-row-control');
    if (row.long) node.dataset.long = row.long;
    const nodes = row.nodes.map(nodeOf);
    const replaced = labelsToLeaveOff(nodes, row);
    if (row.id) {
      node.dataset.row = row.id;
      node.append(rowHead(row, replaced));
      if (!row.field) {
        node.setAttribute('role', 'group');
        node.setAttribute('aria-label', S.ROWS[row.id].label);
      }
    }
    replaced.forEach(leaveOff);
    nodes.forEach((moved) => undo.push(borrowWithError(moved, control)));
    node.append(control);
    card.append(node);
    if (row.shownWith) {
      undo.push(follow(row.shownWith, { attributeFilter: ['style'] }, () => { node.hidden = !isOn(row.shownWith); }));
    }
  }

  function addSection(section, body) {
    const { title, sub } = S.SECTIONS[section.id];
    const card = el('section', 'page-card');
    card.dataset.section = section.id;
    const heading = el('div', 'page-card-head');
    const name = el('h2', 'page-card-title', title);
    name.id = `settings-${section.id}`;
    card.setAttribute('aria-labelledby', name.id);
    heading.append(name);
    if (sub) heading.append(el('span', 'page-card-sub', sub));
    const rows = el('div', 'page-rows');
    card.append(heading, rows);
    body.append(card);
    section.rows.forEach((row) => addRow(row, rows));
    if (section.shownWith) {
      const off = el('p', 'page-card-off', S[section.off]);
      card.append(off);
      undo.push(follow(section.shownWith, { attributeFilter: ['style'] }, () => {
        const on = isOn(section.shownWith);
        rows.hidden = !on;
        off.hidden = on;
      }));
    }
    return card;
  }

  /** The list of sections; the answer, `mark(id)`, says which one is being read. */
  function addNav(nav, goTo) {
    const links = new Map();
    SETTINGS_GROUPS.forEach(({ group, sections }) => {
      nav.append(el('div', 'settings-nav-group', S.GROUPS[group]));
      sections.forEach(({ id }) => {
        const link = button('settings-nav-link', S.SECTIONS[id].title, { onClick: () => goTo(id) });
        link.dataset.section = id;
        links.set(id, link);
        nav.append(link);
      });
    });
    return (open) => links.forEach((link, id) => {
      if (id === open) link.setAttribute('aria-current', 'true');
      else link.removeAttribute('aria-current');
    });
  }

  /** Marks the section at the top of the page as it scrolls: the last one, at its end.
   *  Again whenever the page changes size, which being shown is too. */
  function markWhatIsRead(scroller, cards, mark) {
    const body = cards.get('game').parentElement;
    const update = () => {
      if (!body.offsetHeight) return;
      const { top } = scroller.getBoundingClientRect();
      const atEnd = scroller.scrollTop > 0 && scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - 2;
      const passed = [...cards].filter(([, card]) => card.getBoundingClientRect().top - top <= READING_LINE_PX);
      mark((atEnd ? [...cards].at(-1) : passed.at(-1) ?? [...cards][0])[0]);
    };
    scroller.addEventListener('scroll', update, { passive: true });
    const sized = new ResizeObserver(update);
    sized.observe(body);
    undo.push(() => {
      scroller.removeEventListener('scroll', update);
      sized.disconnect();
    });
  }

  /** Shows a section by pressing the hidden tab it took the place of, where it has
   *  one: what listens to the tabs hears it (hints_notice.js, nav_tabs.js). */
  function goToSection(id, cards) {
    const tab = tabOfSection(id);
    if (tab) find(`${TABS} [data-tab="${tab}"]`).click();
    else cards.get(id).scrollIntoView({ block: 'start' });
  }

  /** A press of one of those tabs shows its section. Players is one of them too, and
   *  takes the page's place: coming back finds it where it was (page_shell.js). */
  function followTabs(cards) {
    const bar = find(TABS);
    const players = bar.querySelector(PLAYERS);
    let back = false;
    // Captured, so before the press has changed anything.
    const before = () => { back = players.classList.contains('active'); };
    const after = (e) => {
      const section = sectionOfTab(e.target.closest('.config-tab-btn')?.dataset.tab);
      if (section && !back) cards.get(section).scrollIntoView({ block: 'start' });
    };
    bar.addEventListener('click', before, true);
    bar.addEventListener('click', after);
    undo.push(() => {
      bar.removeEventListener('click', before, true);
      bar.removeEventListener('click', after);
    });
  }

  function show() {
    if (undo) return;
    undo = [];
    const page = el('div', 'settings-page');
    const nav = el('nav', 'settings-nav');
    nav.setAttribute('aria-label', S.NAV_LABEL);
    const body = el('div', 'settings-body');
    page.append(nav, body);
    find('#export-config-panel').append(page);
    undo.push(() => page.remove());
    const cards = new Map(SETTINGS_GROUPS.flatMap((g) => g.sections).map((section) => [section.id, addSection(section, body)]));
    const scroller = find('#pane-details-config');
    markWhatIsRead(scroller, cards, addNav(nav, (id) => goToSection(id, cards)));
    followTabs(cards);
    // The game's config files may have changed since the page was last open.
    window.addEventListener(PAGE_PICKED, refreshCommandWarningsIfShown);
    undo.push(() => window.removeEventListener(PAGE_PICKED, refreshCommandWarningsIfShown));
    // The Help menu calls it View Logs: here it is a button that says what it opens.
    const logs = find('#view-logs-btn .menu-label');
    const before = logs.textContent;
    logs.textContent = S.OPEN_LOG;
    undo.push(() => { logs.textContent = before; });
  }

  function hide() {
    if (!undo) return;
    undo.reverse().forEach((step) => step());
    undo = null;
  }

  return { show, hide };
}
