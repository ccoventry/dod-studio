import { describe, it, expect } from 'vitest';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { COMMAND_GROUPS } from './commands_page_data.js';
import {
  copyLine, currentDial, defaultText, findCommands, PAGE_COMMANDS, rangeText, startState, textOf, whereToPaste,
} from './commands_page_logic.js';
import { comparePicture, dialPicture, SAMPLE_CROSSHAIR_PX } from './commands_page_pictures.js';
import { suggestions } from './command_suggest.js';
import { STRINGS } from './strings.js';

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const read = (file) => fs.readFileSync(path.join(repo, file), 'utf8').replace(/\r\n/g, '\n');
const S = STRINGS.COMMANDS_PAGE;
const command = (name) => PAGE_COMMANDS.find((c) => c.name === name);
/** The page's own commands of DoD Studio: all but the last group's. */
const OURS = PAGE_COMMANDS.filter((c) => c.name.startsWith('ds_'));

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
    expect(OURS.map((c) => c.name).sort()).toEqual(wanted);
  });

  it('sit under the heading the in-game list has them under', () => {
    const misplaced = COMMAND_GROUPS.filter((g) => g.key !== 'PLAIN').flatMap(({ key, commands }) => commands
      .filter((c) => !list.some((l) => l.name === c.name && l.group === key))
      .map((c) => c.name));
    expect(misplaced).toEqual([]);
  });

  it('are on/off exactly when the in-game list says 0/1', () => {
    const wrong = OURS.filter((c) => {
      const hint = list.find((l) => l.name === c.name).hint;
      return (c.kind === 'onoff') !== (hint === '0/1');
    });
    expect(wrong.map((c) => c.name)).toEqual([]);
  });

  it('offer only values inside the in-game list\'s range', () => {
    const picks = OURS.filter((c) => c.kind === 'pick');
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
    const wrong = OURS.filter((c) => c.def !== (defaults[c.name] ?? null));
    expect(wrong.map((c) => `${c.name}: ${c.def}, the hook has ${defaults[c.name]}`)).toEqual([]);
  });

  it('end with five of the game\'s and HLAE\'s own (#1390)', () => {
    const plain = PAGE_COMMANDS.filter((c) => !OURS.includes(c)).map((c) => c.name);
    expect(plain).toEqual(['mirv_fov', 'hud_draw', 'r_drawviewmodel', 'r_decals', 'mirv_movie_sound_volume']);
    expect(COMMAND_GROUPS.at(-1).commands.map((c) => c.name)).toEqual(plain);
    const names = plain.map((name) => suggestions(name, { limit: 1 })[0]);
    expect(names.map((n) => `${n.name} ${n.source}`)).toEqual([
      'mirv_fov hlae', 'hud_draw game', 'r_drawviewmodel game', 'r_decals game', 'mirv_movie_sound_volume hlae',
    ]);
  });

  it('have the game\'s own defaults, and HLAE\'s', () => {
    const defaultsIn = (file) => Object.fromEntries(read(`native/src/game_config/cvar_defaults/${file}`).split('\n')
      .filter((line) => line.includes('\t=')).map((line) => line.split(/\t=?/)));
    expect(command('hud_draw').def).toBe(defaultsIn('client.tsv').hud_draw);
    const engine = defaultsIn('engine.tsv');
    expect(command('r_drawviewmodel').def).toBe(engine.r_drawviewmodel);
    expect(textOf(command('r_decals')).defaultText).toMatch(new RegExp(`mp_decals: ${engine.mp_decals} unless`));
    expect(read('docs/goldsrc_dod_quirks.md')).toContain(`default string \`"${command('r_decals').def}"\``);
    // HLAE's two have no list in the repo: AfxHookGoldSrc's own.
    expect([command('mirv_fov').def, command('mirv_movie_sound_volume').def]).toEqual(['90', '0.4']);
  });
});

/** What each slider's setting takes, from the hook's own source: the file and
 *  the constants of its ends (a number where the source has it as a plain one). */
const HOOK_LIMITS = {
  ds_hud_crosshair_scale: { SCALE: ['crosshair_scale.rs', 0, 'MAX_SCALE'] },
  ds_hud_crosshair_outline_size: { SIZE: ['crosshair_outline.rs', 0, 'MAX_SIZE'] },
  ds_hud_chat_move_up: { UP: ['chat_position.rs', '-MAX_PIXELS', 'MAX_PIXELS'] },
  ds_hud_deathmsg: {
    MAX: ['deathmsg.rs', 'STOCK_MAX', 'MAX_LINES'],
    OFFSET: ['deathmsg.rs', 'MIN_OFFSET', 'MAX_OFFSET'],
    SCALE: ['deathmsg/scale.rs', 'MIN_SCALE', 'MAX_SCALE'],
    GAP: ['deathmsg/even.rs', 0, 'MAX_GAP'],
    OUTLINE: ['deathmsg/backdrop.rs', 0, 'MAX_OUTLINE'],
    BACKGROUND: ['deathmsg/backdrop.rs', 0, 255],
  },
  ds_hud_objectives: {
    SCALE: ['objicons/scale.rs', 'MIN_SCALE', 'MAX_SCALE'],
    COUNT_SCALE: ['objicons/scale.rs', 'MIN_SCALE', 'MAX_SCALE'],
    OFFSET: ['objicons.rs', 'MIN_COORD', 'MAX_COORD'],
    XOFFSET: ['objicons.rs', 'MIN_COORD', 'MAX_COORD'],
    TIMER: ['objicons.rs', 'MIN_COORD', 'MAX_COORD'],
  },
};

/** A number, or the value of the Rust constant called `end` in `file`. */
function hookNumber(file, end) {
  if (typeof end === 'number') return end;
  const name = end.replace('-', '');
  const found = new RegExp(`const ${name}: \\w+ = (-?[\\d.]+);`).exec(read(`goldsrc-hooks/src/${file}`));
  expect(found, `${name} in ${file}`).not.toBeNull();
  return (end.startsWith('-') ? -1 : 1) * Number(found[1]);
}

describe('the sliders', () => {
  const dials = PAGE_COMMANDS.flatMap((c) => (c.dials ?? []).map((d) => ({ c, d, id: `${c.name} ${d.key}` })));

  it('take what the hook takes, and go no further', () => {
    dials.forEach(({ c, d, id }) => {
      const [file, low, high] = HOOK_LIMITS[c.name][d.key];
      const wanted = [hookNumber(file, low), hookNumber(file, high)];
      expect(d.limits ?? [d.min, d.max], id).toEqual(wanted);
      expect(d.min, id).toBeGreaterThanOrEqual(wanted[0]);
      expect(d.max, id).toBeLessThanOrEqual(wanted[1]);
    });
    // The crosshair's size has no smallest value, only "above 0".
    const size = command('ds_hud_crosshair_scale');
    expect(size.dials[0].min).toBeGreaterThan(0);
    expect(rangeText(size, size.dials[0])).toBe('Above 0, up to 8');
  });

  it('say the range as the console takes it', () => {
    const objectives = command('ds_hud_objectives');
    expect(rangeText(objectives, objectives.dials.find((d) => d.key === 'TIMER'))).toBe('-4096 to 4096');
  });

  it('start between their ends, on a step', () => {
    dials.forEach(({ d, id }) => [d.start, ...(d.stock === null ? [] : [d.stock])].forEach((v) => {
      expect(v, id).toBeGreaterThanOrEqual(d.min);
      expect(v, id).toBeLessThanOrEqual(d.max);
      if (v === d.start) expect((v - d.min) % d.step, id).toBe(0);
    }));
  });

  it('have the defaults the docs give', () => {
    const docs = read('docs/dodstudio_commands.md');
    const [lines] = /shown at once \(default \d+\)/.exec(docs);
    const [top] = /y the feed starts at \(default \d+\)/.exec(docs);
    const stock = (name, key) => command(name).dials.find((d) => d.key === key).stock;
    expect(lines).toContain(`default ${stock('ds_hud_deathmsg', 'MAX')})`);
    expect(top).toContain(`default ${stock('ds_hud_deathmsg', 'OFFSET')})`);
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

  it('say what a diagram makes up, for every command with one', () => {
    const drawn = PAGE_COMMANDS.filter((c) => c.dials || c.compare);
    expect(drawn.length).toBeGreaterThan(5);
    drawn.forEach((c) => expect(textOf(c).sample, c.name).toMatch(/sample/));
  });

  it('send a line that only prints a list to the console', () => {
    const LIST_ONLY = /^ds_\w+( (list|players))?$/;
    const ACTIONS = ['ds_map_clear_decals', 'ds_map_reload_lighting'];
    PAGE_COMMANDS.forEach((c) => (c.lines ?? []).forEach((line, i) => {
      const listOnly = LIST_ONLY.test(line) && !ACTIONS.includes(line);
      expect(/in the console$/.test(textOf(c).lines[i]), line).toBe(listOnly);
    }));
  });

  it('say where the ones that need a kind of demo work', () => {
    const works = (name) => command(name).works;
    expect(works('ds_hud_hide_scoreboard')).toBe('POV');
    expect(works('ds_view_hide_screen_shake')).toBe('POV_LIVE');
    expect(works('ds_spec_lock')).toBe('HLTV');
    expect(works('ds_hud_overview_layout')).toBe('HLTV_LIVE');
    expect(works('ds_spec_hide_bars')).toBe('SPEC');
    expect(works('ds_spec_xray_show')).toBe('BOTH');
    // In a row of the docs' table that starts "POV demos:", the page says so too.
    // (Some of those act in live play as well.)
    const docs = read('docs/dodstudio_commands.md');
    const povRows = [...docs.matchAll(/^\| `(ds_\w+)` \| `[^`]*` \| POV demos: /gm)].map((m) => m[1]);
    expect(povRows).toContain('ds_hud_crosshair_follow_dynamic');
    povRows.filter((name) => command(name)).forEach((name) => expect(works(name), name).toMatch(/^POV(_LIVE)?$/));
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

  it('use subcommands the docs list', () => {
    const docs = read('docs/dodstudio_commands.md');
    ['ds_hud_deathmsg', 'ds_hud_objectives'].forEach((name) => {
      const lines = allLines.flatMap((line) => line.split('; ')).filter((line) => line.startsWith(`${name} `));
      expect(lines.length).toBeGreaterThan(10);
      lines.forEach((line) => expect(docs, line).toContain(`| \`${name} ${line.split(' ')[1]}`));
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
    expect(whereToPaste(command('ds_player_spray'))).toBe(S.PASTE_CONSOLE_ONLY);
    expect(whereToPaste(command('ds_hud_crosshair_scale'))).toContain(S.PASTE_ANYWHERE);
  });

  it('say when only Scheduled Commands refuse it', () => {
    const refused = PAGE_COMMANDS.filter((c) => whereToPaste(c).startsWith(S.PASTE_NOT_SCHEDULED)).map((c) => c.name);
    expect(refused).toEqual(['mirv_fov', 'r_decals']);
    refused.forEach((name) => expect(whereToPaste(command(name))).toContain(S.PASTE_ORDER));
  });

  it('say Initial Commands win only where they do', () => {
    const wins = (name) => whereToPaste(command(name)).includes(S.PASTE_ORDER);
    ['ds_hud_crosshair_scale', 'ds_hud_deathmsg', 'ds_map_weather', 'ds_hd_enabled', 'ds_map_wind'].forEach((name) => expect(wins(name), name).toBe(true));
    // One that does something once has nothing to win.
    ['ds_map_clear_decals', 'ds_spec_target', 'ds_player_change_name'].forEach((name) => expect(wins(name), name).toBe(false));
    // A capture sets this one itself (native patch::builder's SPEC_LOCK), and a
    // note that says to set it before the demo can't stand beside it.
    expect(wins('ds_spec_lock')).toBe(false);
    const early = PAGE_COMMANDS.filter((c) => /Set it before/.test(textOf(c).note));
    expect(early.length).toBe(3);
    early.forEach((c) => expect(wins(c.name), c.name).toBe(false));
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

  it('follow the slider when the command has several', () => {
    const of = (name, dialKey) => defaultText(command(name), { ...startState(command(name)), dialKey });
    expect(of('ds_hud_deathmsg', 'MAX')).toBe('4 lines');
    expect(of('ds_hud_deathmsg', 'GAP')).toBe('5 px before the icon, none after it');
    expect(of('ds_hud_objectives', 'COUNT_SCALE')).toBe('The same as the icons');
    // The ones with words of their own still give the number the diagram marks.
    // Spectating has others, so they say it is a POV demo's.
    [['ds_hud_deathmsg', 'OFFSET'], ...['OFFSET', 'XOFFSET', 'TIMER'].map((key) => ['ds_hud_objectives', key])].forEach(([name, key]) => {
      const dial = command(name).dials.find((d) => d.key === key);
      expect(of(name, key)).toMatch(new RegExp(`^${dial.stock} px .*in a POV demo`));
    });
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

  it('finds by a slider, a value, a note and an example line', () => {
    ['font', 'height', 'border'].forEach((word) => expect(names(word), word).toContain('ds_hud_deathmsg'));
    expect(names('cl_particlefx')).toEqual(['ds_map_weather']);
    expect(names('nobody')).toEqual(['ds_hud_overview_players']);
    expect(names('ds_hud_deathmsg clear')).toEqual(['ds_hud_deathmsg']);
    expect(names('kills even')).toEqual(['ds_hud_deathmsg']);
    expect(names('HLTV demos')).toContain('ds_spec_lock');
    expect(names('outside')).toContain('ds_hud_crosshair_outline_size');
  });

  it('finds a command by any line its page can copy', () => {
    PAGE_COMMANDS.forEach((c) => {
      const lines = [
        ...(c.values ?? []).map((v) => `${c.name} ${v}`), ...(c.lines ?? []),
        ...(c.dials ?? []).flatMap((d) => [d.min, d.start, d.max].map((v) => d.line(v))),
      ];
      lines.forEach((line) => expect(names(line), line).toContain(c.name));
    });
    expect(names('ds_hud_crosshair_outline_color "12 200 7"')).toContain('ds_hud_crosshair_outline_color');
    expect(names('ds_spec_lock 1;')).toEqual(['ds_spec_lock']);
    expect(names('mirv_fov 105')).toEqual(['mirv_fov']);
    expect(names('mp_decals')).toEqual(['r_decals']);
    // Without a name, a number still counts.
    expect(names('90')).toContain('ds_view_gun_fov');
    expect(names('90').length).toBeLessThan(PAGE_COMMANDS.length);
  });
});

/** Every shape of a picture, groups opened. */
const flat = (shapes) => shapes.flatMap((s) => [s, ...flat(s.children ?? [])]);

/** The rifles of a kill-feed picture, in screen pixels. */
const icons = (shapes) => flat(shapes).flatMap((s) => {
  const found = /translate\((\S+) (\S+)\) scale\((\S+) (\S+)\)/.exec(s.attrs.transform ?? '');
  if (!found) return [];
  const [x, y, wide, tall] = found.slice(1).map(Number);
  return [{ x, y, w: wide * 201, h: tall * 34 }];
});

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
    expect(rightEnd(dialPicture('ds_hud_deathmsg', 'GAP', 16))).toBe(2544);
    // A border or a box keeps its own reach clear of the edge too.
    expect(rightEnd(dialPicture('ds_hud_deathmsg', 'OUTLINE', 0))).toBe(2560);
    expect(rightEnd(dialPicture('ds_hud_deathmsg', 'OUTLINE', 4))).toBe(2540);
    expect(rightEnd(dialPicture('ds_hud_deathmsg', 'BACKGROUND', 150))).toBe(2540);
  });

  it('lay a kill-feed line out as the hook does', () => {
    const names = (key, v) => flat(dialPicture('ds_hud_deathmsg', key, v).shapes).filter((s) => s.tag === 'text' && s.content === 'Player 1').map((s) => s.attrs.y);
    // The lines step by the icon: 16 px, twice that at 2x, 26 in the even layout.
    const step = (key, v) => names(key, v)[1] - names(key, v)[0];
    expect([step('MAX', 4), step('SCALE', 2), step('GAP', 16)]).toEqual([16, 32, 26]);
    // The even layout keeps the icon's size: 85 px and the space on both sides.
    const [first, second] = flat(dialPicture('ds_hud_deathmsg', 'GAP', 16).shapes).filter((s) => s.tag === 'text').map((s) => s.attrs);
    expect(second.x - first.x - first.textLength).toBe(85 + 2 * 16);
    const [, wide, tall] = /scale\((\S+) (\S+)\)/.exec(flat(dialPicture('ds_hud_deathmsg', 'GAP', 16).shapes).find((s) => /scale/.test(s.attrs.transform)).attrs.transform);
    expect([Number(wide) * 201, Number(tall) * 34].map(Math.round)).toEqual([85, 16]);
    // At 2x the 25 px name sits in the middle of the 32 px line.
    expect(names('SCALE', 2)[0] - names('MAX', 4)[0]).toBe(3);
    // The box goes 4 px past the line on both sides.
    const shapes = flat(dialPicture('ds_hud_deathmsg', 'BACKGROUND', 150).shapes);
    const box = shapes.find((s) => 'fill-opacity' in s.attrs).attrs;
    const killer = shapes.find((s) => s.content === 'Player 1').attrs;
    const victim = shapes.find((s) => s.content === 'Player 2').attrs;
    expect([killer.x - box.x, box.x + box.width - victim.x - victim.textLength]).toEqual([4, 4]);
    // It covers the names, which hang below a rifle, so the next line's box
    // (drawn after them) darkens their feet, as in the game.
    expect([box.y, box.height]).toEqual([20, 23]);
    const order = shapes.filter((s) => 'fill-opacity' in s.attrs || s.tag === 'text').map((s) => s.content ?? 'box');
    expect(order.slice(0, 6)).toEqual(['box', 'Player 1', 'Player 2', 'box', 'Player 1', 'Player 2']);
  });

  it('draw the rifle and the names at the size the docs give', () => {
    const docs = read('docs/goldsrc_death_notices.md');
    const [, w, h] = /`d_garand` is\s+(\d+)×(\d+)/.exec(docs);
    const [, capital, foot] = /capitals\s+are\s+(\d+)\s+px\s+tall,\s+their\s+foot\s+(\d+)\s+px/.exec(docs);
    const name = flat(dialPicture('ds_hud_deathmsg', 'MAX', 4).shapes).find((s) => s.tag === 'text').attrs;
    // A capital is 0.7 of the page's font size.
    expect([name['font-size'] * 0.7, name.y - 20].map(Math.round)).toEqual([Number(capital), Number(foot)]);
    const [, wide, tall] = /scale\((\S+) (\S+)\)/.exec(flat(dialPicture('ds_hud_deathmsg', 'MAX', 4).shapes).find((s) => /scale/.test(s.attrs.transform)).attrs.transform);
    expect([Number(wide) * 201, Number(tall) * 34].map(Math.round)).toEqual([Number(w), Number(h)]);
  });

  it('keep every kill-feed line whole inside the picture', () => {
    command('ds_hud_deathmsg').dials.forEach((d) => [d.min, d.start, d.max].forEach((v) => {
      const { view, shapes } = dialPicture('ds_hud_deathmsg', d.key, v);
      const id = `${d.key} ${v}`;
      const inside = (x, y, w, h) => {
        expect(x, id).toBeGreaterThanOrEqual(view[0]);
        expect(y, id).toBeGreaterThanOrEqual(view[1]);
        expect(x + w, id).toBeLessThanOrEqual(view[0] + view[2]);
        expect(y + h, id).toBeLessThanOrEqual(view[1] + view[3]);
      };
      flat(shapes).filter((s) => s.tag === 'text').forEach((s) => inside(s.attrs.x, s.attrs.y - 19, s.attrs.textLength, 25));
      flat(shapes).filter((s) => s.attrs.class === 'cp-stock').forEach((s) => inside(s.attrs.x, s.attrs.y, s.attrs.width, s.attrs.height));
      icons(shapes).forEach((i) => inside(i.x, i.y, i.w, i.h));
    }));
  });

  it('place the names and the icon in a line', () => {
    const first = (key, v) => {
      const { shapes } = dialPicture('ds_hud_deathmsg', key, v);
      return { icon: icons(shapes)[0], name: flat(shapes).find((s) => s.tag === 'text').attrs };
    };
    const stock = first('MAX', 4);
    expect([stock.icon.y, stock.name.y, stock.name['font-size']]).toEqual([20, 39, 20]);
    // A border or a box leaves the names where they are.
    ['OUTLINE', 'BACKGROUND'].forEach((key) => expect(first(key, 4).name.y, key).toBe(39));
    // The even layout has the barrel on row 8, and a scale grows both ways.
    expect(first('GAP', 16).icon.y).toBe(28);
    const twice = first('SCALE', 2).icon;
    expect([twice.w, twice.h].map(Math.round)).toEqual([170, 32]);
    // The dashed box ends where the names do, less the line's own width.
    const { shapes } = dialPicture('ds_hud_deathmsg', 'MAX', 8);
    const box = flat(shapes).find((s) => s.attrs.class === 'cp-stock').attrs;
    expect(box.x + box.width).toBe(2559);
  });

  it('turn the box off with default, which gives the edge back too', () => {
    const line = command('ds_hud_deathmsg').dials.find((d) => d.key === 'BACKGROUND').line;
    expect([line(0), line(5)]).toEqual(['ds_hud_deathmsg background default', 'ds_hud_deathmsg background 5']);
  });

  it('put the space on both sides of the icon', () => {
    const [killer, victim] = flat(dialPicture('ds_hud_deathmsg', 'GAP', 16).shapes).filter((s) => s.tag === 'text');
    const [none, noneVictim] = flat(dialPicture('ds_hud_deathmsg', 'GAP', 0).shapes).filter((s) => s.tag === 'text');
    expect((victim.attrs.x - killer.attrs.x) - (noneVictim.attrs.x - none.attrs.x)).toBe(32);
  });

  it('make the box darker as its number goes up', () => {
    const boxes = (v) => flat(dialPicture('ds_hud_deathmsg', 'BACKGROUND', v).shapes).filter((s) => 'fill-opacity' in s.attrs).map((s) => s.attrs['fill-opacity']);
    expect(boxes(0)).toEqual([]);
    expect(boxes(255)).toEqual([1, 1, 1, 1]);
    expect(boxes(51)[0]).toBeCloseTo(0.2);
  });

  it('mark where the game has it, from the same number as the default', () => {
    const box = (name, key, v) => flat(dialPicture(name, key, v).shapes).find((s) => s.attrs.class?.startsWith('cp-stock'))?.attrs;
    expect(box('ds_hud_deathmsg', 'OFFSET', 200).y).toBe(20);
    expect(box('ds_hud_deathmsg', 'MAX', 8).height).toBe(3 * 16 + 25);
    const { x, y } = box('ds_hud_objectives', 'OFFSET', 200);
    expect([x, y]).toEqual([82, 6]);
    expect(box('ds_hud_objectives', 'TIMER', 200).y).toBe(2);
    expect(box('ds_hud_crosshair_scale', 'SCALE', 0.5).width).toBe(SAMPLE_CROSSHAIR_PX);
    expect(box('ds_hud_crosshair_scale', 'SCALE', 1)).toBeUndefined();
  });

  it('have a tag that says which part of the screen it is', () => {
    PAGE_COMMANDS.filter((c) => c.kind === 'dial').forEach((c) => c.dials.forEach((d) => {
      const { part, view, shapes } = dialPicture(c.name, d.key, d.start);
      const corner = /top right|top left|bottom left/.test(S.DIAGRAM[part]);
      expect(corner, `${c.name} ${d.key}`).toBe(view[2] < 2560);
      expect(S.DIAGRAM[part]).toContain('1440p');
      if (c.name !== 'ds_hud_objectives') {
        // What the diagram is about is in the part it shows.
        flat(shapes).filter((s) => s.tag === 'text').forEach((s) => {
          expect(s.attrs.x, `${c.name} ${d.key}`).toBeGreaterThanOrEqual(view[0]);
          expect(s.attrs.x + s.attrs.textLength, `${c.name} ${d.key}`).toBeLessThanOrEqual(view[0] + view[2]);
          expect(s.attrs.y, `${c.name} ${d.key}`).toBeGreaterThan(view[1]);
          expect(s.attrs.y, `${c.name} ${d.key}`).toBeLessThanOrEqual(view[1] + view[3]);
        });
      }
      const place = [view[1] === 0 ? 'top' : 'bottom', view[0] === 0 ? 'left' : 'right'].join(' ');
      if (corner) expect(S.DIAGRAM[part], `${c.name} ${d.key}`).toContain(place);
      // The objectives are placed by groups, from the screen's top left.
      if (corner && c.name === 'ds_hud_objectives') expect(place).toBe('top left');
    }));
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
    // 64 of the game's 480 lines, at the top and at the bottom.
    const [top, bottom] = comparePicture('ds_spec_hide_bars', 1, words).shapes.filter((s) => s.attrs.class === 'cp-bar').map((s) => s.attrs);
    expect([top.y, top.height, bottom.y, bottom.height]).toEqual([0, 192, 1248, 192]);
    expect(comparePicture('ds_spec_lock', 0.5, words)).toBeNull();
  });

  it('exist for every command that compares off and on', () => {
    const comparing = PAGE_COMMANDS.filter((c) => c.compare);
    expect(comparing.map((c) => c.name)).toEqual(['ds_spec_hide_bars']);
    comparing.forEach((c) => expect(comparePicture(c.name, 0.5, textOf(c).compare)).not.toBeNull());
  });
});
