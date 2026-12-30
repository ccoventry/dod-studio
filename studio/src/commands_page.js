// commands_page.js
// The Commands page (#1325): what each command that changes a clip does,
// with a line to copy. A reference only: it sets and saves nothing. The list is
// commands_page_data.js's, the words strings/commands_page.js's, the diagrams
// commands_page_pictures.js's.

import { currentDial, copyLine, defaultText, findCommands, PAGE_COMMANDS, rangeText, startState, textOf, whereToPaste } from './commands_page_logic.js';
import { comparePicture, dialPicture } from './commands_page_pictures.js';
import { logFrontendEvent } from './ipc_bridge.js';
import { placesNow } from './place_names.js';
import { STRINGS } from './strings.js';
import { showToast } from './toast.js';

const S = STRINGS.COMMANDS_PAGE;
const SVG = 'http://www.w3.org/2000/svg';

/** A new element with a class and text or children. */
function el(tag, className = '', content = null) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (typeof content === 'string') node.textContent = content;
  else if (content) node.append(...content);
  return node;
}

function button(label, className, onClick) {
  const node = el('button', className, label);
  node.type = 'button';
  node.addEventListener('click', onClick);
  return node;
}

function svgNode({ tag, attrs, children = [], content = '' }) {
  const node = document.createElementNS(SVG, tag);
  Object.entries(attrs).forEach(([key, value]) => node.setAttribute(key, value));
  if (content) node.textContent = content;
  node.append(...children.map(svgNode));
  return node;
}

/** Draws `picture` (commands_page_pictures.js) into a `pictureFrame`, named
 *  for screen readers. */
function drawPicture({ svg, tag }, picture, label) {
  tag.textContent = S.DIAGRAM[picture.part];
  svg.setAttribute('viewBox', picture.view.join(' '));
  svg.setAttribute('role', 'img');
  svg.setAttribute('aria-label', label);
  svg.replaceChildren(...picture.shapes.map(svgNode));
}

async function copyText(line) {
  try {
    await navigator.clipboard.writeText(line);
    showToast(S.copied(line), 'success');
  } catch (err) {
    showToast(S.COPY_FAILED, 'error');
    logFrontendEvent(S.copyFailedLog(line, err));
  }
}

/** A console line and its Copy button; `update` changes the line. */
function lineBox(line) {
  const code = el('code', '', line);
  const node = el('div', 'cp-copy', [code, button(S.COPY, 'primary-btn', () => copyText(code.textContent))]);
  return { node, update: (next) => { code.textContent = next; } };
}

/** A picture's frame with the tag that says what it shows; `extra` goes on top. */
function pictureFrame(extra = []) {
  const svg = document.createElementNS(SVG, 'svg');
  const tag = el('span', 'cp-tag');
  return { svg, tag, node: el('div', 'cp-picture', [svg, tag, ...extra]) };
}

/** Buttons of which one is on; `onPick` gets its key. */
function choiceRow(choices, selected, onPick) {
  const buttons = choices.map(([key, label]) => {
    const node = button(label, 'cp-choice', () => {
      buttons.forEach((b) => b.setAttribute('aria-pressed', String(b === node)));
      onPick(key);
    });
    node.setAttribute('aria-pressed', String(key === selected));
    return node;
  });
  return el('div', 'cp-choices', buttons);
}

/** The Off/On picture with a divider to drag. Off and On move it to an end. */
function compareView(command) {
  const words = textOf(command);
  const slider = el('input', 'cp-compare');
  Object.assign(slider, { type: 'range', min: '0', max: '100', value: '50' });
  slider.setAttribute('aria-label', S.COMPARE_LABEL);
  const frame = pictureFrame([slider]);
  const draw = () => {
    const percent = Number(slider.value);
    const value = S.compareValue(percent);
    slider.setAttribute('aria-valuetext', value);
    drawPicture(frame, comparePicture(command.name, percent / 100, words.compare), S.pictureLabel(words.title, value));
  };
  slider.addEventListener('input', draw);
  draw();
  const showValue = (value) => {
    slider.value = value === '1' ? '0' : '100';
    draw();
  };
  return { node: el('div', '', [frame.node, el('p', 'cp-hint', `${S.COMPARE_HINT} ${words.sample}`)]), showValue };
}

/** The Off/On or value buttons, with the comparison above them when there is one. */
function valueView(command, state, onChange) {
  const words = textOf(command);
  const compare = command.compare ? compareView(command) : null;
  const choices = command.values.map((value, i) => {
    const name = command.kind === 'onoff' ? [S.OFF, S.ON][i] : words.values[i];
    return [value, name === value ? value : `${name}, ${value}`];
  });
  const row = choiceRow(choices, state.value, (value) => {
    state.value = value;
    compare?.showValue(value);
    onChange();
  });
  return [...(compare ? [compare.node] : []), row];
}

/** The diagram, its slider, and a button for each slider when there are several. */
function dialView(command, state, onChange) {
  const words = textOf(command);
  const frame = pictureFrame();
  // Not an <output>: the slider already says its value to a screen reader.
  const output = el('span', 'cp-value');
  const caption = el('p', 'cp-hint');
  const slider = el('input', 'cp-slider');
  slider.type = 'range';

  const draw = () => {
    const dial = currentDial(command, state);
    const value = state.dialValues[dial.key];
    const { name, value: valueText } = words.dials[dial.key];
    output.textContent = valueText(value);
    slider.setAttribute('aria-label', name);
    slider.setAttribute('aria-valuetext', valueText(value));
    caption.textContent = `${words.caption[dial.key](value)} ${words.sample}`;
    drawPicture(frame, dialPicture(command.name, dial.key, value), S.pictureLabel(words.title, `${name} ${valueText(value)}`));
    onChange();
  };
  const useDial = (key) => {
    state.dialKey = key;
    const { min, max, step } = currentDial(command, state);
    // The ends first: a range input clamps its value to the ones it has.
    Object.assign(slider, { min: String(min), max: String(max), step: String(step) });
    slider.value = String(state.dialValues[key]);
    draw();
  };
  slider.addEventListener('input', () => {
    state.dialValues[state.dialKey] = Number(slider.value);
    draw();
  });

  useDial(state.dialKey);
  const parts = command.dials.map((dial) => [dial.key, words.dials[dial.key].name]);
  return [
    ...(parts.length > 1 ? [choiceRow(parts, state.dialKey, useDial)] : []),
    frame.node,
    el('div', 'cp-dial', [output, slider]),
    caption,
  ];
}

/** The Default, Range, Works in and Good to know rows that apply. */
function factsList(command, state) {
  const dial = currentDial(command, state);
  const rows = [
    [S.DEFAULT_LABEL, defaultText(command, state)],
    [S.RANGE_LABEL, dial ? rangeText(command, dial) : null],
    [S.WORKS_LABEL, command.works ? S.WORKS[command.works] : null],
    [S.NOTE_LABEL, textOf(command).note ?? null],
  ].filter(([, value]) => value);
  return el('dl', 'cp-facts', rows.flatMap(([label, value]) => [el('dt', '', label), el('dd', '', value)]));
}

/** One command's page, into `root`. */
function drawCommand(root, command, state) {
  const words = textOf(command);
  const line = lineBox('');
  const facts = el('div');
  const refresh = () => {
    line.update(copyLine(command, state) ?? '');
    facts.replaceChildren(factsList(command, state));
  };
  refresh();
  const controls = command.kind === 'dial' ? dialView(command, state, refresh)
    : command.values ? valueView(command, state, refresh)
      : [];
  const examples = (command.lines ?? []).flatMap((text, i) => [el('p', 'cp-hint', words.lines[i]), lineBox(text).node]);
  root.replaceChildren(
    el('h2', 'cp-title', words.title),
    el('p', 'cp-what', placesNow(words.what)),
    ...controls,
    ...(copyLine(command, state) === null ? [] : [line.node]),
    ...(controls.length > 0 && examples.length > 0 ? [el('h3', 'cp-subtitle', S.EXAMPLES_TITLE)] : []),
    ...examples,
    el('p', 'cp-hint', whereToPaste(command)),
    facts,
  );
  root.scrollTop = 0;
}

/** Makes the rows of `list` one Tab stop, the row in use or else the first; the
 *  arrow keys, Home and End move between them. */
function oneTabStop(list, current) {
  const rows = [...list.querySelectorAll('.cp-row')];
  const stop = current ?? rows[0];
  rows.forEach((row) => { row.tabIndex = row === stop ? 0 : -1; });
}

function moveInList(event, list) {
  const rows = [...list.querySelectorAll('.cp-row')];
  const at = rows.indexOf(document.activeElement);
  const to = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: rows.length - 1 }[event.key];
  if (at < 0 || to === undefined) return;
  event.preventDefault();
  if (!rows[to]) return;
  oneTabStop(list, rows[to]);
  rows[to].focus();
}

/** Wires the page: the list, its search and the command on show. */
export function startCommandsPage() {
  const search = document.getElementById('commands-search');
  const list = document.getElementById('commands-list');
  const page = document.getElementById('commands-page');
  if (!search || !list || !page) return;

  // Each command keeps its values while Studio is open.
  const states = new Map(PAGE_COMMANDS.map((command) => [command.name, startState(command)]));
  let shown = PAGE_COMMANDS.find((command) => command.name === 'ds_hud_crosshair_scale');

  const rows = new Map();
  const show = (command) => {
    shown = command;
    rows.forEach((row, name) => {
      if (name === shown.name) row.setAttribute('aria-current', 'true');
      else row.removeAttribute('aria-current');
    });
    oneTabStop(list, rows.get(command.name));
    drawCommand(page, command, states.get(command.name));
  };

  const drawList = () => {
    const groups = findCommands(search.value);
    rows.clear();
    list.replaceChildren(...groups.flatMap((group) => [
      el('h4', 'cp-group', S.GROUPS[group.key]),
      ...group.commands.map((command) => {
        const row = button('', 'cp-row', () => show(command));
        row.title = command.name;
        row.append(el('span', '', textOf(command).title), el('small', '', S.KINDS[command.kind]));
        if (command === shown) row.setAttribute('aria-current', 'true');
        rows.set(command.name, row);
        return row;
      }),
    ]));
    if (groups.length === 0) list.append(el('p', 'cp-hint', S.NO_MATCH));
    oneTabStop(list, rows.get(shown.name));
  };

  search.addEventListener('input', drawList);
  list.addEventListener('keydown', (event) => moveInList(event, list));
  drawList();
  show(shown);
}
