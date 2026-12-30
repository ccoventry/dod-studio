import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { watchTypedBox } from './half_typed.js';

describe('watchTypedBox', () => {
  let box;
  let clock;
  let text;
  const fire = (name) => box.on[name].forEach((heard) => heard());
  const type = (value) => { box.value = value; fire('input'); };

  beforeEach(() => {
    clock = 0;
    box = { value: '-c:v mpeg4', on: {}, addEventListener(name, heard) { (this.on[name] ||= []).push(heard); } };
    vi.stubGlobal('document', { querySelector: () => box, activeElement: null });
    text = watchTypedBox('#box', { now: () => clock });
  });
  afterEach(() => vi.unstubAllGlobals());

  const enter = () => { document.activeElement = box; fire('focus'); };

  it('gives the text from before while it is being typed over', () => {
    enter();
    type('-c:v h26');
    clock += 500;
    type('-c:v h264');
    expect(text()).toBe('-c:v mpeg4');
  });

  it('gives the new text once Enter is pressed or the box is left', () => {
    enter();
    type('-c:v h264');
    fire('change');
    expect(text()).toBe('-c:v h264');
    type('-c:v h26');
    expect(text()).toBe('-c:v h264');
    document.activeElement = null;
    expect(text()).toBe('-c:v h26');
  });

  it('gives it too once the typing has stopped, with the box never left', () => {
    enter();
    type('-c:v h264');
    clock += 10_000;
    expect(text()).toBe('-c:v h264');
    type('-c:v h264 -crf 1');
    expect(text()).toBe('-c:v h264');
  });

  it('gives what a preset put in the box at once', () => {
    type('-c:v libx265');
    expect(text()).toBe('-c:v libx265');
  });
});
