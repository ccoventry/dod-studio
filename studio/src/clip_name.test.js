import { describe, it, expect } from 'vitest';
import {
  DEFAULT_TEMPLATE, parseTemplate, buildName, highlightValues, clipNameFor,
  automaticClipName, uniqueNames, clipNamesForTakes, maxNameLength, timeWord, highlightRow,
} from './clip_name.js';
import { streakUid } from './take_index.js';
import { emptyProjectTeams, renameTeam, mergeTeam } from './project_teams.js';

function streak(overrides = {}) {
  return {
    player_index: 3,
    target_player: 'krod',
    start_tick: 1000,
    end_tick: 1600,
    kill_count: 4,
    kills: [[1000, 754.2, 'Garand'], [1200, 756, 'Garand'], [1400, 758, 'MP40'], [1600, 760, 'Garand']],
    viewdemo_times: [754.2, 756, 758, 760],
    start_index: 0,
    end_index: 3,
    faction: 'Allies',
    victims: ['dicE: Hub', 'bajko', 'dicE: Hub', 'element'],
    victim_factions: ['Axis', 'Axis', 'Axis', 'Axis'],
    ...overrides,
  };
}

function demo(streaks, overrides = {}) {
  return {
    path: 'C:/d/scrim-anzio_h1.dem',
    name: 'scrim-anzio_h1.dem',
    map_name: 'dod_anzio',
    local_player_index: 3,
    modified_unix_secs: Date.UTC(2026, 8, 20, 12) / 1000,
    streaks,
    ...overrides,
  };
}

describe('parseTemplate', () => {
  it('accepts the default template and every placeholder with modifiers', () => {
    expect(parseTemplate(DEFAULT_TEMPLATE).errors).toEqual([]);
    expect(parseTemplate('{faction:lower}_{map:upper}_{opponent:lower|mix}_{row}').errors).toEqual([]);
  });

  it('reads placeholder and modifier names in any case, and keeps the fallback as typed', () => {
    expect(parseTemplate('{MAP}_{Map:UPPER}_{Opponent|MiX}_{row}').errors).toEqual([]);
    const s = streak();
    const v = highlightValues(demo([s]), s);
    expect(buildName(parseTemplate('{MAP}_{row}'), v).name).toBe(buildName(parseTemplate('{map}_{row}'), v).name);
    expect(buildName(parseTemplate('{Team_Name|MiX}_{row}'), v).name).toBe('MiX_01');
  });

  it('flags unknown placeholders and modifiers, braces and bad characters', () => {
    expect(parseTemplate('{oponent}_{row}').errors[0]).toContain('{oponent}');
    expect(parseTemplate('{map:title}_{row}').errors[0]).toContain('{map:title}');
    expect(parseTemplate('{map_{row}').errors[0]).toContain('never closed');
    expect(parseTemplate('map}_{row}').errors[0]).toContain('no "{"');
    expect(parseTemplate('{map}?{row}').errors[0]).toContain("Windows doesn't allow");
    expect(parseTemplate('{map|x}_{row}').errors[0]).toContain('only the name, faction, team, half and match placeholders');
    expect(parseTemplate('   ').errors[0]).toContain('empty');
  });

  it('warns, without refusing, when nothing tells highlights apart', () => {
    const parsed = parseTemplate('{map}_{player}');
    expect(parsed.errors).toEqual([]);
    expect(parsed.warnings).toHaveLength(1);
  });
});

describe('highlightValues', () => {
  it('reads every placeholder over the chosen kill range', () => {
    const s = streak({ start_index: 1, end_index: 2 });
    const v = highlightValues(demo([s]), s);
    expect(v).toMatchObject({
      name: 'krod', full_name: 'krod', faction: 'Allies', enemy_faction: 'Axis', map: 'anzio', kills: '2',
      weapons: 'garand-mp40', first_weapon: 'garand', victims: 'bajko-dicE: Hub',
      first_victim: 'bajko', row: '01', time: '12m36s', demo: 'scrim-anzio_h1',
      date: '2026-09-20', team_name: null, opponent: null, allies: null, axis: null, demo_type: null,
    });
  });

  it('gives {name} without the team tag, {full_name} as it is, and the side teams (#751)', () => {
    const s = streak({ target_player: '[dicE] m00cat' });
    const d = demo([s], { is_pov: false, teams: [{ side: 'Allies', tag: 'dicE' }, { side: 'Axis', tag: 'gskiLL' }] });
    expect(highlightValues(d, s)).toMatchObject({
      name: 'm00cat', full_name: '[dicE] m00cat', allies: 'dicE', axis: 'gskiLL',
      team1: 'dicE', team2: 'gskiLL', demo_type: 'hltv',
    });
  });

  it('numbers rows in the order the scan listed them', () => {
    const second = streak({ start_tick: 5000 });
    const d = demo([streak(), second]);
    expect(highlightRow(d, second)).toBe(2);
  });
});

describe('{headshots} (#1128)', () => {
  it('counts the headshots in the chosen kill range', () => {
    const s = streak({ start_index: 1, end_index: 3, headshots: ['yes', 'no', 'yes', 'yes'] });
    expect(automaticClipName(demo([s]), s, '{headshots}hs').name).toBe('2hs');
  });

  it('gives unknown for a highlight scanned before headshots were kept', () => {
    const s = streak({});
    expect(automaticClipName(demo([s]), s, '{headshots}hs').name).toBe('unknownhs');
  });
});

describe('{player}, the old name (#751)', () => {
  it('still parses and gives the name as it is, tag included, as {full_name} does', () => {
    const s = streak({ target_player: 'dicE: m00cat' });
    const d = demo([s], { teams: [{ side: 'Allies', tag: 'dicE' }] });
    expect(parseTemplate('{player}_{row}').errors).toEqual([]);
    expect(automaticClipName(d, s, '{player}_{row}').name).toBe(automaticClipName(d, s, '{full_name}_{row}').name);
    expect(automaticClipName(d, s, '{map}_{player}_{kills}k_{weapons}_{time}').name).toBe('anzio_dicE_ m00cat_4k_garand-mp40_12m34s');
    expect(automaticClipName(d, s, '{name}_{row}').name).toBe('m00cat_01');
  });
});

describe('buildName', () => {
  it('cleans values, applies modifiers and falls back for missing teams', () => {
    const s = streak();
    const v = highlightValues(demo([s]), s);
    const { name } = buildName(parseTemplate('{player}_v_{opponent:lower|mix}_{victims}_{faction:upper}'), v);
    expect(name).toBe('krod_v_mix_dicE_ Hub-bajko-element_ALLIES');
    expect(buildName(parseTemplate('{team_name}_{row}'), v).name).toBe('unknown_01');
  });

  it(':first keeps the first word, read before the value is cleaned', () => {
    const s = streak();
    const v = { ...highlightValues(demo([s]), s), name: 'm00cat :D', full_name: 'm00cat :D' };
    expect(buildName(parseTemplate('{name:first}_{row}'), v).name).toBe('m00cat_01');
    expect(buildName(parseTemplate('{player:first}_{row}'), v).name).toBe('m00cat_01');
    // A one-word value is kept whole; a missing one still falls back.
    expect(buildName(parseTemplate('{map:first}_{team_name:first}_{row}'), v).name).toMatch(/^[a-z0-9]+_unknown_01$/);
  });

  it('cuts victims, demo, then weapons to fit, never row or time', () => {
    const s = streak({ victims: ['a'.repeat(40), 'b'.repeat(40), 'c', 'd'] });
    const v = highlightValues(demo([s]), s);
    const parsed = parseTemplate('{victims}_{demo}_{weapons}_{row}_{time}');
    const full = buildName(parsed, v).name;
    const { name, trimmed } = buildName(parsed, v, { maxLength: 40 });
    expect(trimmed).toBe(true);
    expect(name.length).toBeLessThanOrEqual(40);
    expect(name.endsWith('_01_12m34s')).toBe(true);
    expect(full.length).toBeGreaterThan(40);
  });

  it('shows an unknown placeholder as typed', () => {
    const s = streak();
    expect(buildName(parseTemplate('{oops}_{row}'), highlightValues(demo([s]), s)).name).toBe('{oops}_01');
  });
});

describe('clipNameFor', () => {
  it('a typed name wins, cleaned; clearing it goes back to the template', () => {
    const s = streak({ clipName: 'anzio: wallbang?' });
    const d = demo([s]);
    expect(clipNameFor(d, s, DEFAULT_TEMPLATE)).toMatchObject({ name: 'anzio_ wallbang_', typed: true });
    delete s.clipName;
    expect(clipNameFor(d, s, DEFAULT_TEMPLATE).name).toBe('anzio_krod_4k_garand-mp40_12m34s');
  });

  it('a template with errors gives the default template\'s name', () => {
    const s = streak();
    expect(automaticClipName(demo([s]), s, '{oops}').name).toBe('anzio_krod_4k_garand-mp40_12m34s');
  });

  it('a project saved before #441 still gets a name', () => {
    const s = streak({ faction: undefined, victims: undefined, victim_factions: undefined });
    const d = demo([s], { map_name: undefined, modified_unix_secs: undefined });
    expect(clipNameFor(d, s, '{map}_{faction}_{player}_{row}').name).toBe('unknown_unknown_krod_01');
  });
});

describe('team placeholders through the Teams list (#445)', () => {
  const TEMPLATE = '{player}_{team_name}_v_{opponent}_{map}';
  const tagged = (s) => demo([s], { teams: [{ side: 'Allies', tag: 'KROD' }, { side: 'Axis', tag: 'dicE' }] });

  it('uses a renamed tag, and a merged tag, as the team names', () => {
    const teams = emptyProjectTeams();
    renameTeam(teams, 'KROD', 'krod');
    const s = streak();
    expect(automaticClipName(tagged(s), s, TEMPLATE, { projectTeams: teams }).name).toBe('krod_krod_v_dicE_anzio');
    mergeTeam(teams, 'dicE', 'DICE');
    renameTeam(teams, 'DICE', 'dice');
    expect(clipNameFor(tagged(s), s, TEMPLATE, { projectTeams: teams }).name).toBe('krod_krod_v_dice_anzio');
  });

  it('a tag with no name is used as it is', () => {
    const s = streak();
    expect(automaticClipName(tagged(s), s, TEMPLATE, { projectTeams: emptyProjectTeams() }).name)
      .toBe('krod_KROD_v_dicE_anzio');
  });

  it('an untagged side gives unknown, or the word after |, never the faction', () => {
    const s = streak();
    const pug = demo([s], { teams: [{ side: 'Allies', tag: 'krod' }, { side: 'Axis', tag: null }] });
    const teams = emptyProjectTeams();
    expect(automaticClipName(pug, s, TEMPLATE, { projectTeams: teams }).name).toBe('krod_krod_v_unknown_anzio');
    expect(automaticClipName(pug, s, '{player}_v_{opponent|mix}_{map}', { projectTeams: teams }).name)
      .toBe('krod_v_mix_anzio');
  });

  it('without a Teams list the team placeholders stay unknown', () => {
    const s = streak();
    expect(automaticClipName(tagged(s), s, TEMPLATE).name).toBe('krod_unknown_v_unknown_anzio');
  });

  it('names for takes go through the Teams list too', () => {
    const teams = emptyProjectTeams();
    renameTeam(teams, 'dicE', 'dice');
    const s = streak();
    const d = tagged(s);
    const takeIndex = { 'sess/dodstudio_chain_01_b0': [streakUid(d.path, s)] };
    expect(clipNamesForTakes(takeIndex, [d], '{player}_v_{opponent}', { projectTeams: teams }))
      .toEqual({ 'sess/dodstudio_chain_01_b0': 'krod_v_dice' });
  });
});

describe('names for takes', () => {
  it('names each take after its first highlight, uniquely', () => {
    const a = streak();
    const b = streak({ start_tick: 900, kills: [[900, 700, 'Garand']], viewdemo_times: [700], start_index: 0, end_index: 0 });
    const c = streak({ start_tick: 3000, kills: [[3000, 900, 'Garand']], viewdemo_times: [900], end_index: 0 });
    const d = demo([a, b, c]);
    const takeIndex = {
      'sess/dodstudio_chain_01_b0': [streakUid(d.path, a), streakUid(d.path, b)],
      'sess/dodstudio_chain_01_b1': [streakUid(d.path, c)],
      'sess/dodstudio_chain_02_b0': [streakUid(d.path, c)],
      'sess/gone': ['nothing'],
    };
    expect(clipNamesForTakes(takeIndex, [d], '{player}_{kills}k')).toEqual({
      'sess/dodstudio_chain_01_b0': 'krod_1k',
      'sess/dodstudio_chain_01_b1': 'krod_1k_2',
      'sess/dodstudio_chain_02_b0': 'krod_1k_3',
    });
  });

  it('uniqueNames ignores case', () => {
    expect(uniqueNames(['a', 'A', 'a', 'b'])).toEqual(['a', 'A_2', 'a_3', 'b']);
  });

  it('leaves room for the longest export folder', () => {
    expect(maxNameLength(['D:\\Clips\\', 'E:\\Some\\Much\\Longer\\Folder'])).toBe(250 - 26 - 1 - 28);
    expect(timeWord(754.9)).toBe('12m34s');
  });
});

describe('Use as names (#686)', () => {
  const ID = '76561197961831029';
  const useAs = (id) => (id === ID ? 'Chris' : null);

  it('replace both {name} and {player} for a player with one', () => {
    const s = streak({ target_player: 'dicE[: :]m00cat :D', steam_id: ID });
    const v = highlightValues(demo([s]), s, { useAs });
    expect(v.name).toBe('Chris');
    expect(v.full_name).toBe('Chris');
  });

  it('leave everyone else, and a player without a SteamID, as they were', () => {
    const other = streak({ steam_id: '76561197960265729' });
    expect(highlightValues(demo([other]), other, { useAs }).name).toBe('krod');
    const none = streak();
    expect(highlightValues(demo([none]), none, { useAs }).full_name).toBe('krod');
  });

  it(':first, :lower and :upper apply after it, and file-name characters are cleaned', () => {
    const s = streak({ steam_id: ID });
    const name = (template, alias) => {
      const values = highlightValues(demo([s]), s, { useAs: () => alias });
      return buildName(parseTemplate(template), values).name;
    };
    expect(name('{name:first}', 'Chris D')).toBe('Chris');
    expect(name('{name:lower}', 'Chris')).toBe('chris');
    expect(name('{player:upper}', 'Chris')).toBe('CHRIS');
    expect(name('{name}', 'a/b:c')).toBe('a_b_c');
  });
});

describe('full-width letters in file names (#1739)', () => {
  const fullWidth = 'dicE+ＩCY+ＴHUN'; // dicE+ＩCY+ＴHUN
  const withName = (name) => {
    const s = streak({ target_player: name });
    return { s, d: demo([s]) };
  };

  it('folds full-width letters in a player name to plain ones', () => {
    const { s, d } = withName(fullWidth);
    expect(clipNameFor(d, s, '{full_name}_{kills}k_{time}').name).toBe('dicE+ICY+THUN_4k_12m34s');
  });

  it('folds a typed name and literal template text too', () => {
    const { s, d } = withName('krod');
    s.clipName = 'ＣLINIC wall';
    expect(clipNameFor(d, s, DEFAULT_TEMPLATE)).toMatchObject({ name: 'CLINIC wall', typed: true });
    delete s.clipName;
    expect(clipNameFor(d, s, 'ＡB_{row}').name).toBe('AB_01');
  });

  it('folds other compatibility forms, keeps letters with no plain form', () => {
    const { s, d } = withName('①ﬁx Ж中é');
    expect(clipNameFor(d, s, '{full_name}').name).toBe('1fix Ж中é');
  });

  it('a name of only odd characters never gives an empty file name', () => {
    const { s, d } = withName('：？');
    // Full-width colon and question mark fold to the ones Windows refuses:
    // the name's own two characters become two underscores.
    expect(clipNameFor(d, s, '{full_name}-{row}').name).toBe('__-01');
  });

  it('a name that folds to only dots or spaces falls back to unknown, visibly', () => {
    for (const odd of ['․․', '．．', '…', '　']) {
      const { s, d } = withName(odd);
      const built = clipNameFor(d, s, '{full_name}');
      expect(built.name).toBe('unknown');
      expect(built.fellBack).toBe(true);
    }
    const { s, d } = withName('　');
    expect(clipNameFor(d, s, '{full_name}_{row}').name).toBe('unknown_01');
  });

  it('a dots-only name uses its own fallback word', () => {
    const { s, d } = withName('…');
    expect(clipNameFor(d, s, '{full_name|nobody}').name).toBe('nobody');
  });

  it('a typed name of only dots is dropped for the template and says so', () => {
    const { s, d } = withName('krod');
    s.clipName = '…';
    const built = clipNameFor(d, s, '{full_name}');
    expect(built).toMatchObject({ name: 'krod', typed: false, fellBack: true });
  });

  it('keeps the Windows-1252 characters NFKC would turn into non-ASCII ones', () => {
    const kept = 'it´s ¨¯¸˜ µ¼½¾';
    const { s, d } = withName(kept);
    const built = clipNameFor(d, s, '{full_name}');
    expect(built.name).toBe(kept);
    expect(built.folded).toBe(false);
    s.clipName = kept;
    expect(clipNameFor(d, s, '{full_name}').name).toBe(kept);
  });

  it('folds one character at a time: a kept character beside a full-width one', () => {
    const { s, d } = withName('´Ｉ½');
    expect(clipNameFor(d, s, '{full_name}').name).toBe('´I½');
  });

  it('a full-width colon in the template text is refused like the plain one', () => {
    const parsed = parseTemplate('a：b／{row}');
    expect(parsed.errors.length).toBe(1);
    expect(parsed.errors[0]).toContain("Windows doesn't allow");
    // The preview shows the file name, folded.
    expect(buildName(parseTemplate('ＡＢ_{row}'), { row: '01' }).name).toBe('AB_01');
  });

  it('says a name was changed, and not when nothing was', () => {
    const a = withName('ＫＲＯＤ');
    expect(clipNameFor(a.d, a.s, '{full_name}').folded).toBe(true);
    const b = withName('KROD');
    expect(clipNameFor(b.d, b.s, '{full_name}').folded).toBe(false);
    expect(clipNameFor(b.d, b.s, 'Ａ{full_name}').folded).toBe(true);
  });

  it('two names that fold to the same file name stay two files', () => {
    const a = withName('ＫＲＯＤ');
    const b = withName('KROD');
    const nameA = clipNameFor(a.d, a.s, '{full_name}').name;
    const nameB = clipNameFor(b.d, b.s, '{full_name}').name;
    expect(nameA).toBe(nameB);
    expect(uniqueNames([nameA, nameB])).toEqual(['KROD', 'KROD_2']);
  });

  it('never changes the player name the app shows', () => {
    const { s, d } = withName(fullWidth);
    expect(highlightValues(d, s).full_name).toBe(fullWidth);
  });
});
