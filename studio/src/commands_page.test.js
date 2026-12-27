import { describe, it, expect } from 'vitest';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { COMMAND_GROUPS } from './commands_page_data.js';
import {
  copyLine, currentDial, defaultText, findCommands, PAGE_COMMANDS, startState, textOf, whereToPaste,
} from './commands_page_logic.js';
import { comparePicture, dialPicture, SAMPLE_CROSSHAIR_PX } from './commands_page_pictures.js';
import { suggestions } from './command_suggest.js';
import { STRINGS } from './strings.js';

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const read = (file) => fs.readFileSync(path.join(repo, file), 'utf8').replace(/\r\n/g, '\n');
const S = STRINGS.COMMANDS_PAGE;
const command = (name) => PAGE_COMMANDS.find((c) => c.name === name);

// The headings of the in-game list whose commands change how a clip looks or
// sounds. The rest (DEMO PLAYBACK, CAPTURE, DOD STUDIO WINDOW, DEBUG) don't.
const LOOK_GROUPS = ['SPECTATING', 'HUD', 'VIEW', 'PLAYERS', 'MAP', 'SOUND', 'HD'];
const OTHER_GROUPS = ['DEMO', 'CAPTURE', 'DOD', 'DEBUG'];

/** The in-game list as `[{ group, name, hint }]`, the first place a name is in. */
function inGameList() {
  const found = [];
  let group = '';
  read('goldsrc-hooks/ui/Commands.txt').split('\n').forEach((line) => {
    if (/^[A-Z]/.test(line)) [group] = line.split(' ');
    const entry = /^ {2}(ds_\w+) ?(.*)$/.exec(line);
    if (entry) found.push({ group, name: entry[1], hint: entry[2] });
  });
  return found;
}

describe('the commands on the page (#1325)', () => {
  const list = inGameList();

  it('knows every heading of the in-game list', () => {
    const unknown = [...new Set(list.map((c) => c.group))].filter((g) => !LOOK_GROUPS.includes(g) && !OTHER_GROUPS.includes(g));
    expect(unknown, 'add the new heading to the page or to OTHER_GROUPS').toEqual([]);
  });

  it('are the in-game list\'s that change a clip, each once', () => {
    const wanted = [...new Set(list.filter((c) => LOOK_GROUPS.includes(c.group)).map((c) => c.name))].sort();
    expect(PAGE_COMMANDS.map((c) => c.name).sort()).toEqual(wanted);
  });

  it('sit under the heading the in-game list has them under', () => {
    const misplaced = COMMAND_GROUPS.flatMap(({ key, commands }) => commands
      .filter((c) => !list.some((l) => l.name === c.name && l.group === key))
      .map((c) => c.name));
    expect(misplaced).toEqual([]);
  });

  it('are on/off exactly when the in-game list says 0/1', () => {
    const wrong = PAGE_COMMANDS.filter((c) => {
      const hint = list.find((l) => l.name === c.name).hint;
      return (c.kind === 'onoff') !== (hint === '0/1');
    });
    expect(wrong.map((c) => c.name)).toEqual([]);
  });

  it('offer only values inside the in-game list\'s range', () => {
    const picks = PAGE_COMMANDS.filter((c) => c.kind === 'pick');
    expect(picks.length).toBeGreaterThan(5);
    picks.forEach((c) => {
      const [, min, max] = /^(\d+)-(\d+)$/.exec(list.find((l) => l.name === c.name).hint);
      c.values.forEach((v) => {
        expect(Number(v), c.name).toBeGreaterThanOrEqual(Number(min));
        expect(Number(v), c.name).toBeLessThanOrEqual(Number(max));
      });
      // A short range shows every value; a long one (the gun's FOV) a few.
      if (Number(max) < 10) expect(c.values.length, c.name).toBe(Number(max) - Number(min) + 1);
    });
  });

  it('have the hook\'s own defaults', () => {
    const defaults = Object.fromEntries(read('goldsrc-hooks/cvar_defaults.tsv').split('\n')
      .filter((line) => line.startsWith('ds_')).map((line) => line.split('\t=')));
    const wrong = PAGE_COMMANDS.filter((c) => c.def !== (defaults[c.name] ?? null));
    expect(wrong.map((c) => `${c.name}: ${c.def}, the hook has ${defaults[c.name]}`)).toEqual([]);
  });
});

describe('their words', () => {
  it('are there for every command and no other', () => {
    expect(Object.keys(S.COMMANDS).sort()).toEqual(PAGE_COMMANDS.map((c) => c.name).sort());
    PAGE_COMMANDS.forEach((c) => {
      expect(textOf(c).title, c.name).toBeTruthy();
      expect(textOf(c).what, c.name).toMatch(/\.$|!$/);
    });
  });

  it('give no two commands the same title', () => {
    const titles = PAGE_COMMANDS.map((c) => textOf(c).title);
    expect(new Set(titles).size).toBe(titles.length);
  });

  it('name every value, slider and example line', () => {
    PAGE_COMMANDS.forEach((c) => {
      const words = textOf(c);
      if (c.kind === 'pick') expect(words.values.length, c.name).toBe(c.values.length);
      expect(words.lines?.length ?? 0, c.name).toBe(c.lines?.length ?? 0);
      expect(Object.keys(words.dials ?? {}), c.name).toEqual((c.dials ?? []).map((d) => d.key));
      expect(Object.keys(words.caption ?? {}), c.name).toEqual((c.dials ?? []).map((d) => d.key));
      if (c.works) expect(S.WORKS[c.works], c.name).toBeTruthy();
    });
  });
});

describe('the lines to copy', () => {
  const ends = (c) => (c.dials ?? []).flatMap((d) => [d.min, d.start, d.max].map((v) => d.line(v)));
  const allLines = PAGE_COMMANDS.flatMap((c) => [
    ...(c.values ?? []).map((v) => `${c.name} ${v}`), ...ends(c), ...(c.lines ?? []),
  ]);

  it('fit a demo\'s command frame', () => {
    // MAX_CONSOLE_CMD_SAFE_LEN: 64 bytes less the closing NUL.
    expect(allLines.filter((line) => line.length > 63)).toEqual([]);
  });

  it('start with a name the hook has', () => {
    allLines.flatMap((line) => line.split('; ')).forEach((line) => {
      const name = line.split(' ')[0];
      expect(suggestions(name, { limit: 1 })[0]?.name, line).toBe(name);
    });
  });

  it('open on a value that changes something', () => {
    expect(copyLine(command('ds_spec_hide_bars'), startState(command('ds_spec_hide_bars')))).toBe('ds_spec_hide_bars 1');
    expect(copyLine(command('ds_map_run_cfgs'), startState(command('ds_map_run_cfgs')))).toBe('ds_map_run_cfgs 0');
    expect(copyLine(command('ds_hud_crosshair_scale'), startState(command('ds_hud_crosshair_scale')))).toBe('ds_hud_crosshair_scale 3');
    expect(copyLine(command('ds_map_clear_decals'), startState(command('ds_map_clear_decals')))).toBeNull();
  });

  it('follow the slider that is picked', () => {
    const feed = command('ds_hud_deathmsg');
    const state = { ...startState(feed), dialKey: 'GAP' };
    state.dialValues.GAP = 12;
    expect(currentDial(feed, state).key).toBe('GAP');
    expect(copyLine(feed, state)).toBe('ds_hud_deathmsg layout even; ds_hud_deathmsg gap 12');
  });

  it('say where a refused one goes', () => {
    expect(whereToPaste('ds_player_spray')).toBe(S.PASTE_CONSOLE_ONLY);
    expect(whereToPaste('ds_hud_crosshair_scale')).toBe(S.PASTE_ANYWHERE);
  });
});

describe('defaults as text', () => {
  it('say what the value means', () => {
    expect(defaultText(command('ds_spec_hide_bars'))).toBe('0, off');
    expect(defaultText(command('ds_map_run_cfgs'))).toBe('1, on');
    expect(defaultText(command('ds_map_weather'))).toBe("0, the map's own");
    expect(defaultText(command('ds_hud_crosshair_scale'))).toBe('1');
    expect(defaultText(command('ds_hd_enabled'))).toBe(textOf(command('ds_hd_enabled')).defaultText);
    expect(defaultText(command('ds_map_clear_decals'))).toBeNull();
  });
});

describe('the search', () => {
  const names = (query) => findCommands(query).flatMap((g) => g.commands.map((c) => c.name));

  it('finds by name, title, sentence and group, any case and order', () => {
    expect(names('')).toEqual(PAGE_COMMANDS.map((c) => c.name));
    expect(names('crosshair SIZE')).toContain('ds_hud_crosshair_scale');
    expect(names('ds_map_wind')).toEqual(['ds_map_wind']);
    expect(names('snow')).toEqual(['ds_map_weather', 'ds_map_wind']);
    expect(names('sound headshots')).toHaveLength(4);
    expect(findCommands('no such thing')).toEqual([]);
  });
});

/** Every shape of a picture, groups opened. */
const flat = (shapes) => shapes.flatMap((s) => [s, ...flat(s.children ?? [])]);

describe('the diagrams', () => {
  it('draw every slider from end to end', () => {
    PAGE_COMMANDS.filter((c) => c.kind === 'dial').forEach((c) => c.dials.forEach((d) => {
      [d.min, d.stock ?? d.min, d.start, d.max].forEach((v) => {
        const { view, shapes } = dialPicture(c.name, d.key, v);
        expect(view, `${c.name} ${d.key}`).toHaveLength(4);
        expect(view[2] / view[3]).toBeCloseTo(16 / 9, 1);
        expect(JSON.stringify(shapes), `${c.name} ${d.key} ${v}`).not.toMatch(/null|NaN|undefined/);
        flat(shapes).filter((s) => s.tag === 'rect').forEach((s) => {
          expect(s.attrs.width, `${c.name} ${d.key} ${v}`).toBeGreaterThanOrEqual(0);
        });
      });
    }));
  });

  it('keep the biggest crosshair inside the close-up', () => {
    const { shapes } = dialPicture('ds_hud_crosshair_scale', 'SCALE', 8);
    const closeUp = flat(shapes).map((s) => /translate\(\S+ \S+\) scale\((\S+)\)/.exec(s.attrs.transform ?? '')).find(Boolean);
    expect(SAMPLE_CROSSHAIR_PX * 8 * Number(closeUp[1])).toBeLessThan(840);
  });

  it('end the kill feed at the right edge, and 16 px clear of it once scaled', () => {
    const rightEnd = (picture) => Math.max(...flat(picture.shapes).filter((s) => s.tag === 'text').map((s) => s.attrs.x + s.attrs.textLength));
    expect(rightEnd(dialPicture('ds_hud_deathmsg', 'MAX', 4))).toBe(2560);
    expect(rightEnd(dialPicture('ds_hud_deathmsg', 'SCALE', 2))).toBe(2544);
  });

  it('keep every line, icon and count on screen at the far end', () => {
    const lowest = (picture) => Math.max(...flat(picture.shapes).filter((s) => s.tag === 'text').map((s) => s.attrs.y));
    const feed = dialPicture('ds_hud_deathmsg', 'MAX', 15);
    expect(lowest(feed)).toBeLessThan(feed.view[1] + feed.view[3]);
    const chat = dialPicture('ds_hud_chat_move_up', 'UP', 600);
    expect(Math.min(...flat(chat.shapes).filter((s) => s.tag === 'text').map((s) => s.attrs.y))).toBeGreaterThan(chat.view[1]);
    expect(lowest(dialPicture('ds_hud_chat_move_up', 'UP', -100))).toBeLessThan(1440);
  });

  it('show the bars left of the divider only', () => {
    const words = textOf(command('ds_spec_hide_bars')).compare;
    const bars = (split) => comparePicture('ds_spec_hide_bars', split, words).shapes.filter((s) => s.attrs.class === 'cp-bar').map((s) => s.attrs.width);
    expect(bars(1)).toEqual([2560, 2560]);
    expect(bars(0.5)).toEqual([1280, 1280]);
    expect(bars(0)).toEqual([0, 0]);
    expect(comparePicture('ds_spec_lock', 0.5, words)).toBeNull();
  });

  it('exist for every command that compares off and on', () => {
    const comparing = PAGE_COMMANDS.filter((c) => c.compare);
    expect(comparing.map((c) => c.name)).toEqual(['ds_spec_hide_bars']);
    comparing.forEach((c) => expect(comparePicture(c.name, 0.5, textOf(c).compare)).not.toBeNull());
  });
});
