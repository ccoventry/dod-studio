import { describe, it, expect } from 'vitest';
import {
  INSTALLED, defaultTicks, needsAttention, attentionCount, idsToInstall, selectAllState, toggleAll, scriptText,
  hasStudioScripts, newScripts, SCRIPTS_BEFORE_NEW_MARK,
} from './vegas_scripts_logic.js';

const row = (id, installed, oldCopies = []) => ({ id, file_name: `[DoD Studio] ${id}.cs`, installed, old_copies: oldCopies });

describe('defaultTicks (#2067, #1928)', () => {
  it('ticks every script on a first install', () => {
    const rows = [row('a', INSTALLED.MISSING), row('b', INSTALLED.MISSING)];
    expect([...defaultTicks(rows)]).toEqual(['a', 'b']);
  });

  it('ticks only copies that differ once anything is installed', () => {
    const rows = [row('a', INSTALLED.CURRENT), row('b', INSTALLED.DIFFERENT), row('c', INSTALLED.MISSING)];
    expect([...defaultTicks(rows)]).toEqual(['b']);
  });

  it('ticks nothing when every installed copy is current', () => {
    expect(defaultTicks([row('a', INSTALLED.CURRENT), row('b', INSTALLED.MISSING)]).size).toBe(0);
  });

  it('ticks a renamed script whose only copy is under its earlier name, and not the others', () => {
    const rows = [row('a', INSTALLED.MISSING, ['DoD Studio a.cs']), row('b', INSTALLED.MISSING)];
    expect([...defaultTicks(rows)]).toEqual(['a']);
  });

  it('leaves an online-only copy unticked, and it is no first install', () => {
    const rows = [row('a', INSTALLED.IN_CLOUD), row('b', INSTALLED.MISSING)];
    expect(defaultTicks(rows).size).toBe(0);
  });

  it('ticks nothing for no rows', () => {
    expect(defaultTicks(null).size).toBe(0);
  });
});

describe('needsAttention and attentionCount', () => {
  it('counts a copy that differs and one with an old copy beside it, once each', () => {
    const rows = [
      row('a', INSTALLED.DIFFERENT),
      row('b', INSTALLED.CURRENT, ['DoD Studio b.cs']),
      row('c', INSTALLED.DIFFERENT, ['c.cs']),
      row('d', INSTALLED.CURRENT),
      row('e', INSTALLED.MISSING),
      row('f', INSTALLED.IN_CLOUD),
      row('g', INSTALLED.MISSING, ['DoD Studio g.cs']),
    ];
    expect(rows.map(needsAttention)).toEqual([true, true, true, false, false, false, true]);
    expect(attentionCount(rows)).toBe(4);
  });

  it('counts nothing for no rows', () => {
    expect(attentionCount(undefined)).toBe(0);
  });
});

describe('idsToInstall', () => {
  it('sends the ticked ids in the window order, whatever order they were ticked in', () => {
    const rows = [row('a', INSTALLED.MISSING), row('b', INSTALLED.MISSING), row('c', INSTALLED.MISSING)];
    expect(idsToInstall(rows, new Set(['c', 'a', 'gone']))).toEqual(['a', 'c']);
  });
});

describe('Select all', () => {
  const rows = [row('a', INSTALLED.MISSING), row('b', INSTALLED.CURRENT)];

  it('reads none, some or all', () => {
    expect(selectAllState(rows, new Set())).toBe('none');
    expect(selectAllState(rows, new Set(['b']))).toBe('some');
    expect(selectAllState(rows, new Set(['a', 'b']))).toBe('all');
  });

  it('ticks everything unless everything was ticked', () => {
    expect([...toggleAll(rows, new Set(['a']))]).toEqual(['a', 'b']);
    expect(toggleAll(rows, new Set(['a', 'b'])).size).toBe(0);
  });
});

describe('scriptText', () => {
  it('reads the title and description by id', () => {
    const text = scriptText(row('a', INSTALLED.MISSING), { a: { title: 'A', description: 'Does A.' } });
    expect(text).toEqual({ title: 'A', description: 'Does A.' });
  });

  it('shows the file name, square brackets and all, for a script with no text', () => {
    expect(scriptText(row('x', INSTALLED.MISSING), {})).toEqual({ title: '[DoD Studio] x.cs', description: '' });
  });
});

describe('newScripts: what an update added that the user lacks (#2067)', () => {
  const ids = (rows) => rows.map((s) => s.id);

  it('lists a script missing under every name that the user was never shown', () => {
    const rows = [row('nameplates', INSTALLED.CURRENT), row('relink_clips', INSTALLED.CURRENT), row('kill_markers', INSTALLED.MISSING)];
    expect(ids(newScripts(rows, SCRIPTS_BEFORE_NEW_MARK))).toEqual(['kill_markers']);
  });

  it('lists nothing for someone with none of the scripts', () => {
    const rows = [row('nameplates', INSTALLED.MISSING), row('kill_markers', INSTALLED.MISSING)];
    expect(newScripts(rows, ['nameplates'])).toEqual([]);
  });

  it('leaves out a script the user was already shown, such as one left unticked', () => {
    const rows = [row('nameplates', INSTALLED.CURRENT), row('relink_clips', INSTALLED.MISSING)];
    expect(newScripts(rows, SCRIPTS_BEFORE_NEW_MARK)).toEqual([]);
  });

  it('leaves out a new script that is already there, under its name or an earlier one', () => {
    const rows = [
      row('nameplates', INSTALLED.CURRENT),
      row('kill_markers', INSTALLED.IN_CLOUD),
      row('timeline_audit', INSTALLED.MISSING, ['Timeline Audit.cs']),
    ];
    expect(newScripts(rows, ['nameplates'])).toEqual([]);
  });

  it('counts an old copy or an online-only copy as having the scripts', () => {
    expect(hasStudioScripts([row('a', INSTALLED.MISSING, ['DoD Studio a.cs'])])).toBe(true);
    expect(hasStudioScripts([row('a', INSTALLED.IN_CLOUD)])).toBe(true);
    expect(hasStudioScripts([row('a', INSTALLED.MISSING)])).toBe(false);
    expect(hasStudioScripts(null)).toBe(false);
  });
});
