import { describe, it, expect } from 'vitest';
import { readFileSync } from 'node:fs';
import { SETTINGS_GROUPS, sectionOfTab, tabOfSection } from './settings_page_rows.js';
import { STRINGS } from './strings.js';

const S = STRINGS.SETTINGS_PAGE;
const html = readFileSync(new URL('../index.html', import.meta.url), 'utf8');
const sections = SETTINGS_GROUPS.flatMap((g) => g.sections);
const rows = sections.flatMap((s) => s.rows);

describe('the Settings page', () => {
  it('has a text for every group, section and row, and none left over', () => {
    expect(SETTINGS_GROUPS.map((g) => g.group).sort()).toEqual(Object.keys(S.GROUPS).sort());
    expect(sections.map((s) => s.id).sort()).toEqual(Object.keys(S.SECTIONS).sort());
    expect(rows.map((r) => r.id).filter(Boolean).sort()).toEqual(Object.keys(S.ROWS).sort());
  });

  it("doesn't say that a clip's settings are every project's: a saved project keeps its own (#1085)", () => {
    expect(S.GROUPS.CLIPS).toContain('this project');
    expect(S.GROUPS.CLIPS).not.toContain('every project');
  });

  it('gives every tab of Configuration but Players a section to go to', () => {
    const tabs = [...html.matchAll(/class="config-tab-btn[^"]*" data-tab="([^"]+)"/g)].map((m) => m[1]);
    expect(tabs.length).toBeGreaterThan(8);
    const ids = sections.map((s) => s.id);
    const lost = tabs.filter((tab) => tab !== 'tab-players' && !ids.includes(sectionOfTab(tab)));
    expect(lost).toEqual([]);
    expect(sectionOfTab('tab-players')).toBe(null);
    expect([tabOfSection('commands'), tabOfSection('names')]).toEqual(['tab-custom-commands', null]);
  });

  it('shows no control twice', () => {
    const nodes = rows.flatMap((r) => r.nodes).map((n) => (Array.isArray(n) ? n[0] : n));
    expect(new Set(nodes).size).toBe(nodes.length);
  });
});
