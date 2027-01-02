// The picked players' chips are drawn anew at each change, so the × just
// pressed is gone: by key, the focus goes to the × in its place (part of #2273).
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { createHltvPicker } from './review_hltv_picker.js';

/** Just enough of an element: children, a class, listeners and the focus. */
function el() {
  let text = '';
  const classes = [];
  const node = {
    children: [],
    listeners: {},
    dataset: {},
    options: [],
    classList: { add: (name) => classes.push(name) },
    set className(name) { classes.splice(0, classes.length, name); },
    get textContent() { return text; },
    set textContent(value) { text = value; node.children = []; },
    append: (...nodes) => node.children.push(...nodes),
    appendChild: (child) => node.children.push(child),
    setAttribute: () => {},
    addEventListener: (type, fn) => { node.listeners[type] = fn; },
    querySelectorAll: (sel) => node.children.flatMap((c) => [...(c.is(sel) ? [c] : []), ...c.querySelectorAll(sel)]),
    is: (sel) => classes.includes(sel.slice(1)),
    focus: () => { document.activeElement = node; },
  };
  return node;
}

let page;
beforeEach(() => {
  page = Object.fromEntries(['select', 'pick', 'chips', 'add-player', 'add-team'].map((name) => [`#review-hltv-${name}`, el()]));
  vi.stubGlobal('document', { activeElement: null, querySelector: (sel) => page[sel], createElement: el });
});
afterEach(() => vi.unstubAllGlobals());

function pickerWith(...ids) {
  const picker = createHltvPicker({ getDemos: () => [], getProjectTeams: () => null });
  picker.setState({ hltv: 'picked', hltv_players: ids.map((id) => ({ id, names: [id] })) });
  return picker;
}
const crosses = () => page['#review-hltv-chips'].querySelectorAll('.review-hltv-chip-x');
/** Presses the × at `at`: `detail` 0 is a key, 1 the mouse. */
const press = (at, detail) => crosses()[at].listeners.click({ detail });

describe('the × of a picked player', () => {
  it('pressed by key leaves the focus to the × in its place, then the last one, then a list', () => {
    const picker = pickerWith('steam:1', 'steam:2', 'steam:3');
    expect(crosses()).toHaveLength(3);
    press(1, 0);
    expect(picker.players().map((p) => p.id)).toEqual(['steam:1', 'steam:3']);
    expect(document.activeElement).toBe(crosses()[1]);
    press(1, 0);
    expect(document.activeElement).toBe(crosses()[0]);
    press(0, 0);
    // No HLTV demo in the queue: both lists to add from are greyed out.
    expect(document.activeElement).toBe(page['#review-hltv-select']);
  });

  it('pressed with the mouse moves no focus', () => {
    pickerWith('steam:1', 'steam:2');
    press(0, 1);
    expect(crosses()).toHaveLength(1);
    expect(document.activeElement).toBe(null);
  });
});
