import { describe, it, expect } from 'vitest';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  suggestions, typedName, acceptSuggestion, tierNote, droppedFromDemo,
  OWNED_BY_STUDIO, GAME_QUITS_OVER, FREEZES_THE_GAME, SCHEDULED_BANNED, MID_DEMO_HAZARDS, NOOP_IN_INIT, FAST_FORWARD_CVARS,
  DEMO_FILTER_NAME_CONTAINS, DEMO_FILTER_NAME_STARTS_WITH, DEMO_FILTER_LINE_STARTS_WITH,
  DEMO_FILTER_LINE_CONTAINS, DEMO_FILTER_WORD_STARTS_WITH,
} from './command_suggest.js';
import { DODSTUDIO_NAMES } from './console_commands_data.js';
import { STRINGS } from './strings.js';

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');

describe('suggestions (#215)', () => {
  it('matches the start of a name, an exact match first, any case', () => {
    const names = suggestions('mirv_movie_f').map((s) => s.name);
    expect(names).toEqual(expect.arrayContaining(['mirv_movie_ffmpeg', 'mirv_movie_filename', 'mirv_movie_fps']));
    expect(names.every((n) => n.startsWith('mirv_movie_f'))).toBe(true);
    expect(suggestions('FPS_MAX')[0].name).toBe('fps_max');
    expect(suggestions('sensitivity')[0].name).toBe('sensitivity');
    expect(suggestions('')).toEqual([]);
    expect(suggestions('zzzz_not_a_name')).toEqual([]);
  });

  it('knows the game, HLAE and DoD Studio names', () => {
    const one = (p) => suggestions(p, { limit: 1 })[0];
    expect(one('cl_xhair_style')).toMatchObject({ source: 'game', kind: 'cvar' });
    expect(one('viewdemo')).toMatchObject({ source: 'game', kind: 'cmd' });
    expect(one('mirv_fov')).toMatchObject({ source: 'hlae' });
    expect(one('ds_spec_lock')).toMatchObject({ source: 'dodstudio' });
    expect(one('gl_use_shaders')).toMatchObject({ builds: 'post' });
  });

  it('lists the new name for a name typed the pre-#555 way', () => {
    expect(suggestions('dodstudio_spec_lo')[0].name).toBe('ds_spec_lock');
    expect(suggestions('DodStudio_hide_scoreboard')[0].name).toBe('ds_hud_hide_scoreboard');
    expect(suggestions('dodstudio_pov_live').map((s) => s.name)).toEqual(['ds_view_follow_cl_bob']);
    expect(suggestions('dodstudio_seek_')[0].name).toBe('ds_demo_seek_by');
    expect(suggestions('dodstudio_hd').map((s) => s.name)).toEqual(['ds_hd_enabled', 'ds_hd_style']);
    expect(acceptSuggestion('dodstudio_spec_lock 1', 'ds_spec_lock')).toBe('ds_spec_lock 1');
    expect(suggestions('dodstudio_').every((s) => s.name.startsWith('ds_'))).toBe(true);
    // A ds_ name renamed since #555 (#1819): its old spelling lists the new one.
    expect(suggestions('ds_hud_hide_hints').map((s) => s.name)).toEqual(['ds_hud_hide_mg_hint']);
    expect(suggestions('ds_hud_hide_hi').map((s) => s.name)).toContain('ds_hud_hide_mg_hint');
    expect(acceptSuggestion('ds_hud_hide_hints 1', 'ds_hud_hide_mg_hint')).toBe('ds_hud_hide_mg_hint 1');
    // #1847: the old bob name, whole or begun, lists only its new name.
    expect(suggestions('ds_view_use').map((s) => s.name)).toEqual(['ds_view_follow_cl_bob']);
    expect(acceptSuggestion('ds_view_use_cl_bob 1', 'ds_view_follow_cl_bob')).toBe('ds_view_follow_cl_bob 1');
    expect(suggestions('ds_hud_hide_vo').map((s) => s.name)).toEqual(['ds_hud_hide_command_menus']);
  });

  it('stops at the limit', () => {
    expect(suggestions('cl_', { limit: 5 })).toHaveLength(5);
  });

  it('says what Studio does with a name, per list', () => {
    expect(tierNote('host_framerate', { scheduled: false }).level).toBe('refused');
    expect(tierNote('cl_lw', { scheduled: true }).level).toBe('refused');
    for (const scheduled of [false, true]) {
      const note = tierNote('ds_debug_hang_test', { scheduled });
      expect(note.level).toBe('refused');
      expect(note.text).toContain('stops the game on purpose');
    }
    expect(tierNote('r_decals', { scheduled: true }).level).toBe('refused');
    expect(tierNote('r_decals', { scheduled: false }).level).toBe('warned');
    expect(tierNote('mirv_movie_filename', { scheduled: false }).level).toBe('noop');
    expect(tierNote('exec', { scheduled: true, seeks: false }).level).toBe('noop');
    expect(tierNote('sensitivity', { scheduled: true })).toBeNull();
    // #1021: an ordinary user command, in Initial and Scheduled alike.
    expect(tierNote('ds_player_change_name', { scheduled: false })).toBeNull();
    expect(tierNote('ds_player_change_name', { scheduled: true })).toBeNull();
  });

  it("knows the fast-forward's cvars (#724): r_norefresh refused, fps_max honoured in Initial, short-lived scheduled", () => {
    expect(tierNote('r_norefresh', { scheduled: false }).level).toBe('refused');
    for (const name of FAST_FORWARD_CVARS) {
      expect(tierNote(name, { scheduled: false })).toBeNull();
      const note = tierNote(name, { scheduled: true });
      expect(note.level).toBe('warned');
      expect(note.text).toContain('next clip');
    }
  });

  it("says when the game drops a name from a demo (#679), in either list, with Seek Between Clips off", () => {
    for (const scheduled of [false, true]) {
      const note = tierNote('mirv_matte_setcolor', { scheduled, seeks: false });
      expect(note.level).toBe('noop');
      expect(note.text).toContain("'_set'");
      expect(note.text).toContain('Seek Between Clips is off');
    }
    expect(tierNote('kill', { scheduled: true, seeks: false }).text).toContain("'kill'");
  });

  it('says nothing about the demo filter while Seek Between Clips is on: the hook runs both lists', () => {
    for (const scheduled of [false, true]) {
      expect(tierNote('exec', { scheduled })).toBeNull();
      expect(tierNote('exec', { scheduled, seeks: true })).toBeNull();
      expect(tierNote('mirv_matte_setcolor', { scheduled, seeks: true })).toBeNull();
    }
    // The other tiers don't depend on it.
    expect(tierNote('host_framerate', { scheduled: false, seeks: true }).level).toBe('refused');
    expect(suggestions('exec', { seeks: false })[0].note.level).toBe('noop');
    expect(suggestions('exec', { seeks: true })[0].note).toBeNull();
  });
});

describe('droppedFromDemo (#679)', () => {
  it('finds a filtered piece anywhere in the name, any case', () => {
    expect(droppedFromDemo('mirv_matte_setcolor')).toBe('_set');
    expect(droppedFromDemo('MIRV_Draw_SV_Hitboxes_SetUColor')).toBe('_set');
    expect(droppedFromDemo('cl_killsound')).toBe('kill');
    expect(droppedFromDemo('unbindall')).toBe('bind');
    expect(droppedFromDemo('writecfg')).toBe('writecfg');
  });

  it('drops a name starting with connect, but not reconnect', () => {
    expect(droppedFromDemo('connect')).toBe('connect');
    expect(droppedFromDemo('reconnect')).toBeNull();
  });

  it('drops alias and anything with exec in it', () => {
    expect(droppedFromDemo('alias')).toBe('alias');
    expect(droppedFromDemo('aliases')).toBeNull();
    expect(droppedFromDemo('exec')).toBe('exec');
  });

  it('lets ordinary names through', () => {
    for (const name of ['echo', 'sensitivity', 'mirv_fov', 'spec_autodirector', 'ds_spec_lock']) {
      expect(droppedFromDemo(name)).toBeNull();
    }
  });

  it('never fires for a name another tier already covers', () => {
    for (const name of [...OWNED_BY_STUDIO, ...GAME_QUITS_OVER, ...FREEZES_THE_GAME, ...SCHEDULED_BANNED, ...MID_DEMO_HAZARDS, ...NOOP_IN_INIT,
      ...FAST_FORWARD_CVARS]) {
      expect(droppedFromDemo(name)).toBeNull();
    }
  });
});

describe('typing', () => {
  it('suggests only while the cursor is in the first word', () => {
    expect(typedName('mirv_fo')).toBe('mirv_fo');
    expect(typedName('  r_dec')).toBe('r_dec');
    expect(typedName('mirv_fov 90')).toBeNull();
    expect(typedName('mirv_fov 90', 4)).toBe('mirv');
  });

  it('a taken name replaces the first word and keeps the rest', () => {
    expect(acceptSuggestion('mirv_fo', 'mirv_fov')).toBe('mirv_fov ');
    expect(acceptSuggestion('mirv 90', 'mirv_fov')).toBe('mirv_fov 90');
  });
});

describe('a command that does nothing in Initial Commands', () => {
  it('has a reason of its own in the warning', () => {
    for (const name of NOOP_IN_INIT) expect(STRINGS.CFG.NOOP_REASONS[name], name).toBeTruthy();
  });

  it('says whose jumps ds_demo_seek_skip_between is for', () => {
    const { level, text } = tierNote('ds_demo_seek_skip_between', { scheduled: false });
    expect(level).toBe('noop');
    expect(text).toContain('jumps you type');
    expect(tierNote('mirv_movie_filename', { scheduled: false }).text).toContain('sets it before');
  });
});

describe('kept in step with the code', () => {
  const rustList = (source, name) => {
    const body = source.match(new RegExp(`pub const ${name}: &\\[&str\\] = &\\[([^\\]]*)\\]`))[1];
    return [...body.matchAll(/"([^"]+)"/g)].map((m) => m[1]).sort();
  };
  const cfgScan = fs.readFileSync(path.join(repo, 'native', 'src', 'game_config', 'cfg_scan.rs'), 'utf8');

  it("matches native::game_config::cfg_scan's tiers", () => {
    expect([...OWNED_BY_STUDIO, ...GAME_QUITS_OVER, ...FREEZES_THE_GAME].sort()).toEqual(rustList(cfgScan, 'BANNED_COMMANDS'));
    expect([...SCHEDULED_BANNED].sort()).toEqual(rustList(cfgScan, 'SCHEDULED_BANNED_COMMANDS'));
    expect([...MID_DEMO_HAZARDS].sort()).toEqual(rustList(cfgScan, 'MID_DEMO_HAZARDS'));
    expect([...DEMO_FILTER_NAME_CONTAINS].sort()).toEqual(rustList(cfgScan, 'DEMO_FILTER_NAME_CONTAINS'));
    expect([...DEMO_FILTER_NAME_STARTS_WITH].sort()).toEqual(rustList(cfgScan, 'DEMO_FILTER_NAME_STARTS_WITH'));
    expect([...DEMO_FILTER_LINE_STARTS_WITH].sort()).toEqual(rustList(cfgScan, 'DEMO_FILTER_LINE_STARTS_WITH'));
    expect([...DEMO_FILTER_LINE_CONTAINS].sort()).toEqual(rustList(cfgScan, 'DEMO_FILTER_LINE_CONTAINS'));
    expect([...DEMO_FILTER_WORD_STARTS_WITH].sort()).toEqual(rustList(cfgScan, 'DEMO_FILTER_WORD_STARTS_WITH'));
    expect([...NOOP_IN_INIT].sort()).toEqual(rustList(cfgScan, 'NOOP_IN_INIT_COMMANDS'));
    expect([...FAST_FORWARD_CVARS].sort()).toEqual(rustList(cfgScan, 'FAST_FORWARD_CVARS'));
  });

  it("has every console_name! in goldsrc-hooks (re-run goldsrc-hooks/tools/console_names.py when this fails)", () => {
    const names = new Set();
    const walk = (dir) => fs.readdirSync(dir, { withFileTypes: true }).forEach((e) => {
      const p = path.join(dir, e.name);
      if (e.isDirectory()) walk(p);
      else if (p.endsWith('.rs')) {
        // Code only, as console_names.py reads it: names.rs's doc comment shows the macro with made-up names.
        const code = fs.readFileSync(p, 'utf8').split('\n').filter((l) => !l.trimStart().startsWith('//')).join('\n');
        for (const m of code.matchAll(/console_name!\("([a-z0-9_]+)"\)/g)) names.add(`ds_${m[1]}`);
      }
    });
    walk(path.join(repo, 'goldsrc-hooks', 'src'));
    const listed = new Set(DODSTUDIO_NAMES.map(([n]) => n));
    expect([...names].filter((n) => !listed.has(n))).toEqual([]);
  });
});

describe('stock movie cvars (#1087)', () => {
  const stock = ['hud_saytext_internal', 'cl_hud_objectives', 'cl_hud_objtimer', 'cl_hud_reinforcements', 'hud_deathnotice_time', 'hud_draw',
    'cl_fog', 'cl_fog_start', 'cl_fog_end', 'cl_weatherdis', 'cl_bulletejects', 'cl_dynamiclights', 'cl_corpsestay', 'cl_particlefx', 'room_off'];

  it('lists each with a plain one-line hint, in Initial and Scheduled Commands', () => {
    for (const name of stock) {
      for (const scheduled of [false, true]) {
        const hit = suggestions(name, { scheduled })[0];
        expect(hit.name).toBe(name);
        expect(hit.source).toBe('game');
        expect(hit.hint.length).toBeGreaterThan(10);
        expect(hit.hint).not.toContain('\n');
        expect(hit.note).toBeNull();
      }
    }
  });

  it('says which are saved to config.cfg', () => {
    const hint = (n) => suggestions(n)[0].hint;
    expect(hint('cl_hud_objtimer')).toContain('Saved to config.cfg');
    expect(hint('hud_deathnotice_time')).toContain('Saved to config.cfg');
    expect(hint('hud_saytext_internal')).toContain('Not saved');
    expect(hint('hud_draw')).not.toMatch(/saved/i);
  });

  it('gives other game names no hint', () => {
    expect(suggestions('fps_max')[0].hint).toBe('');
  });

  it('leaves out the fog colour and density, which change nothing (#1131)', () => {
    for (const name of ['cl_fog_red', 'cl_fog_green', 'cl_fog_blue', 'cl_fog_density']) {
      const hit = suggestions(name).find((e) => e.name === name);
      expect(hit.hint).toBe('');
    }
  });
});
