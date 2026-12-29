// The Maps needed list drawn again keeps the keyboard and its scroll (#2273).
import { describe, it, expect, beforeEach } from 'vitest';
import { keepBannerFocus } from './map_banner_focus.js';

const box = { focus: () => { document.activeElement = box; } };
const modal = { querySelector: () => box };
const button = (className, key) => {
  const b = { id: '', className, dataset: { key }, focus: () => { document.activeElement = b; } };
  return b;
};

/** A list with a Download and a × per map, drawn by `draw(keys)`. */
function banner() {
  const el = {
    buttons: [],
    wrap: null,
    contains: (b) => el.buttons.includes(b),
    closest: () => modal,
    querySelector: () => el.wrap,
    querySelectorAll: (sel) => el.buttons.filter((b) => sel === 'button' || sel === `.${b.className}`),
    draw: (keys) => {
      el.wrap = { scrollTop: 0 };
      el.buttons = keys.flatMap((k) => [button('map-download-btn', k), button('map-row-dismiss', k)]);
    },
    at: (className, key) => el.buttons.find((b) => b.className === className && b.dataset.key === key),
  };
  el.draw(['x', 'y', 'z']);
  return el;
}

describe('the Maps needed list drawn again', () => {
  let el;
  beforeEach(() => {
    globalThis.document = { activeElement: null };
    el = banner();
  });

  it('keeps the focus on the same button, and the table where it was scrolled to', () => {
    el.at('map-download-btn', 'y').focus();
    el.wrap.scrollTop = 90;
    keepBannerFocus(el, () => el.draw(['x', 'y', 'z']), null);
    expect(document.activeElement).toBe(el.at('map-download-btn', 'y'));
    expect(el.wrap.scrollTop).toBe(90);
  });

  it('goes to the row that took the place of one just dismissed, or the one before the last', () => {
    el.at('map-row-dismiss', 'y').focus();
    keepBannerFocus(el, () => el.draw(['x', 'z']), 'y');
    expect(document.activeElement).toBe(el.at('map-row-dismiss', 'z'));
    keepBannerFocus(el, () => el.draw(['x']), 'z');
    expect(document.activeElement).toBe(el.at('map-row-dismiss', 'x'));
  });

  it("goes to the window's box when a row leaves by itself, or the last one is dismissed", () => {
    el.at('map-row-dismiss', 'y').focus();
    keepBannerFocus(el, () => el.draw(['x', 'z']), null);
    expect(document.activeElement).toBe(box);
    el.at('map-row-dismiss', 'x').focus();
    keepBannerFocus(el, () => el.draw([]), 'x');
    expect(document.activeElement).toBe(box);
  });

  it('leaves the focus alone when it is elsewhere', () => {
    const other = { focus: () => {} };
    document.activeElement = other;
    keepBannerFocus(el, () => el.draw(['x']), 'y');
    expect(document.activeElement).toBe(other);
  });
});
