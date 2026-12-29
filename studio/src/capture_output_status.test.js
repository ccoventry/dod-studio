// The chip wording; the repainting is covered by tests/e2e/capture-output-status.spec.js.
import { describe, it, expect } from 'vitest';
import { rowStatusFor, createCaptureOutputStatus } from './capture_output_status.js';

describe('rowStatusFor', () => {
  it('says checking until there is an answer', () => {
    expect(rowStatusFor(undefined).text).toBe('Checking…');
  });
  it('maps each status to a tone', () => {
    expect(rowStatusFor({ status: 'ok', usable: true }).tone).toBe('ok');
    expect(rowStatusFor({ status: 'not_found', usable: true })).toMatchObject({ tone: 'note', text: 'Will be created' });
    expect(rowStatusFor({ status: 'not_found', usable: false })).toMatchObject({ tone: 'bad', text: "Drive can't be used" });
    expect(rowStatusFor({ status: 'not_absolute', usable: false }).tone).toBe('bad');
    expect(rowStatusFor({ status: 'not_a_directory', usable: false }).text).toBe('That is a file');
    expect(rowStatusFor({ status: 'malformed', usable: false }).text).toBe('Not a valid path');
    expect(rowStatusFor({ status: 'not_found', usable: false }).detail).toContain('drive');
    expect(rowStatusFor({ status: 'ok', usable: true }).detail).toBeUndefined();
  });
});

describe('a folder on a network drive', () => {
  it('is not said to be only on an unplugged drive while the folder is still to be made', () => {
    const { title, detail } = rowStatusFor({ status: 'not_found', usable: false });
    expect(title).toContain('network drive');
    expect(detail).toContain('network drive');
  });

  it('is marked as one captures cannot use when the folder is there, as the batch leaves it out', () => {
    const row = rowStatusFor({ status: 'ok', usable: false });
    expect(row.tone).toBe('bad');
    expect(row.detail).toContain('network drive');
    expect(row.detail).not.toContain("isn't connected");
  });
});

describe('createCaptureOutputStatus', () => {
  const fakeEl = () => ({ hidden: false, className: '', textContent: '', title: '' });
  const fakeRow = () => {
    const parts = { '.output-row-status': fakeEl(), '.output-row-detail': fakeEl() };
    const classes = new Set();
    return {
      parts,
      classes,
      querySelector: (sel) => parts[sel],
      appendChild() {},
      classList: { toggle: (name, on) => (on ? classes.add(name) : classes.delete(name)) },
    };
  };
  function setup(paths, diagnose) {
    const rows = paths.map(fakeRow);
    const chips = rows.map((r) => r.parts['.output-row-status']);
    globalThis.document = { createElement: fakeEl };
    const status = createCaptureOutputStatus({
      getPaths: () => paths,
      diagnose,
      container: { querySelectorAll: () => rows },
    });
    return { chips, rows, status };
  }

  it('marks a bad row and says what is wrong with that path, leaving good rows alone', async () => {
    const { rows, status } = setup(['E:/a', 'relative'], async (p) => p.map((path) => (
      path === 'relative'
        ? { path, status: 'not_absolute', usable: false }
        : { path, status: 'ok', usable: true })));
    await status.refresh();
    expect(rows[0].classes.has('output-row-invalid')).toBe(false);
    expect(rows[0].parts['.output-row-detail'].hidden).toBe(true);
    expect(rows[1].classes.has('output-row-invalid')).toBe(true);
    expect(rows[1].parts['.output-row-detail'].textContent).toContain('drive letter');
  });

  it('does not mark a folder that will simply be created', async () => {
    const { rows, status } = setup(['E:/new'], async (p) => p.map((path) => ({ path, status: 'not_found', usable: true })));
    await status.refresh();
    expect(rows[0].classes.has('output-row-invalid')).toBe(false);
  });

  it('hides the chip of a blank row instead of leaving it on Checking', async () => {
    const { chips, status } = setup(['E:/a', ''], async (p) => p.map((path) => ({ path, status: 'ok', usable: true })));
    await status.refresh();
    expect(chips[0].textContent).toBe('Found');
    expect(chips[1].hidden).toBe(true);
  });

  it('only the newest check draws', async () => {
    const paths = ['E:/a'];
    let release;
    const slow = new Promise((r) => { release = r; });
    let n = 0;
    const { chips, status } = setup(paths, (p) => (++n === 1
      ? slow
      : Promise.resolve(p.map((path) => ({ path, status: 'not_found', usable: true })))));
    const first = status.refresh();
    await status.refresh();
    release([{ path: 'E:/a', status: 'ok', usable: true }]);
    await first;
    expect(chips[0].textContent).toBe('Will be created');
  });

  it('hides the chips when the check fails', async () => {
    const { chips, status } = setup(['E:/a'], async () => { throw new Error('x'); });
    await status.refresh();
    expect(chips[0].hidden).toBe(true);
  });
});
