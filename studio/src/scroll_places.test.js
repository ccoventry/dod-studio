import { it, expect } from 'vitest';
import { createScrollPlaces } from './scroll_places.js';

it('puts each page back where it was left, a new one at its top', () => {
  const scroller = new EventTarget();
  let page = 'settings';
  const places = createScrollPlaces(scroller, () => page);
  const scrollTo = (top) => {
    scroller.scrollTop = top;
    scroller.dispatchEvent(new Event('scroll'));
  };
  scrollTo(900);
  page = 'demos';
  places.goTo('demos');
  expect(scroller.scrollTop).toBe(0);
  scrollTo(120);
  page = 'settings';
  places.goTo('settings');
  expect(scroller.scrollTop).toBe(900);
  places.stop();
  scrollTo(50);
  places.goTo('settings');
  expect(scroller.scrollTop).toBe(900);
});
