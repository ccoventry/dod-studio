// clip_name.js
// A highlight's clip name (#441): built from a user-set template, or typed on
// its Highlight Details row, and used to name the finished file. Pure, so it
// can be tested on its own.
//
// Template syntax: literal text plus `{placeholder}`, `{placeholder:lower}`
// or `{placeholder:upper}`. The placeholders that can be missing also take
// a fallback word after `|`: `{opponent:lower|mix}`. Which placeholders
// there are is placeholder_catalogue.js's, shared with Rename Demos (#751).

import { streakUid, resolveTake } from './take_index.js';
import {
  placeholderNames, CLIP_ALIASES, MODIFIERS, WITH_FALLBACK,
} from './placeholder_catalogue.js';
import { nameWithoutTag, sideTag, sideTeams, teamsForHighlight } from './project_teams.js';
import { headshotsPlaceholder } from './headshots.js';
import { useAsName } from './player_alias.js';
import { STRINGS } from './strings.js';

export { MODIFIERS, WITH_FALLBACK };

/** Keep in step with `default_clip_name_template` in settings_manager.rs. */
export const DEFAULT_TEMPLATE = '{map}_{name}_{kills}k_{weapons}_{time}';

export const PLACEHOLDERS = placeholderNames('clip');
/** What tells two highlights apart. */
const DISTINGUISHING = ['row', 'time', 'demo'];
/** Cut first, in this order, when a name is too long for its path. */
const TRIM_ORDER = ['victims', 'demo', 'weapons'];
/** Never cut: they keep names unique and readable. */
const NEVER_TRIM = new Set(['row', 'time']);

/** Characters Windows refuses in a file name. */
const INVALID_CHARS = /[\\/:*?"<>|]/;
const INVALID_CHARS_ALL = /[\\/:*?"<>|\x00-\x1f]/g;

/** A file name past this is flagged in the preview. */
export const NAME_WARN_LENGTH = 120;
/** The full output path is kept under this, below Windows' 260. */
export const PATH_LIMIT = 250;
/** Room for what the renderer adds: `_hud`, a wav suffix, `_NN`, extension,
 *  and the `.partial` mark the file carries until it is finished (#1439);
 *  `name_room` in renderer.rs counts the mark too, so a name cut here isn't
 *  cut again at render for it. */
const RENDER_SUFFIX_MARGIN = 28;

/** What a template may hold, and what to warn about. A clip name's by
 *  default; the Demo Auditor's renamer (#469) passes its own. */
const CLIP_RULES = {
  placeholders: PLACEHOLDERS,
  withFallback: WITH_FALLBACK,
  aliases: CLIP_ALIASES,
  distinguishing: DISTINGUISHING,
  noDistinguishing: () => STRINGS.CLIP_NAME.NO_DISTINGUISHING,
  fallbackNotAllowed: (raw) => STRINGS.PLACEHOLDERS.fallbackNotAllowed(raw),
};

/**
 * Splits a template into literal text and placeholders, with everything
 * wrong with it. `errors` stop it being used; `warnings` don't.
 */
export function parseTemplate(template, rules = CLIP_RULES) {
  const { placeholders, withFallback, distinguishing, aliases = {} } = rules;
  // Folded first, so a full-width colon or slash in the literal text is
  // refused like the plain one, and the preview shows the file name.
  const text = foldName(template);
  const parts = [];
  const errors = [];
  const warnings = [];
  let literal = '';
  const flushLiteral = () => {
    if (literal) parts.push({ text: literal });
    literal = '';
  };

  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (c === '}') {
      errors.push(STRINGS.CLIP_NAME.strayBrace(i + 1));
      continue;
    }
    if (c !== '{') {
      literal += c;
      continue;
    }
    const close = text.indexOf('}', i + 1);
    const nextOpen = text.indexOf('{', i + 1);
    if (close === -1 || (nextOpen !== -1 && nextOpen < close)) {
      errors.push(STRINGS.CLIP_NAME.unclosedBrace(i + 1));
      literal += c;
      continue;
    }
    flushLiteral();
    const raw = text.slice(i, close + 1);
    const inner = text.slice(i + 1, close);
    const [spec, fallback] = inner.split('|', 2);
    const [name, modifier] = spec.split(':', 2);
    // {MAP}, {Map} and {map} are the same placeholder: the case of a name
    // never changes the value's case (that's :lower / :upper). The fallback
    // word keeps the case it was typed in. An old name reads as the one it
    // stands for.
    const typedName = name.trim().toLowerCase();
    const part = {
      raw,
      name: aliases[typedName] ?? typedName,
      modifier: modifier?.trim().toLowerCase() || null,
      fallback: fallback ?? null,
    };
    if (!part.name) errors.push(STRINGS.CLIP_NAME.EMPTY_PLACEHOLDER);
    else if (!placeholders.includes(part.name)) errors.push(STRINGS.CLIP_NAME.unknownPlaceholder(raw));
    else if (part.modifier !== null && !MODIFIERS.includes(part.modifier)) errors.push(STRINGS.CLIP_NAME.unknownModifier(raw));
    else if (part.fallback !== null && !withFallback.has(part.name)) errors.push(rules.fallbackNotAllowed(raw));
    else if (part.fallback !== null && INVALID_CHARS.test(part.fallback)) errors.push(STRINGS.CLIP_NAME.invalidCharacters(raw));
    parts.push(part);
    i = close;
  }
  flushLiteral();

  const bad = parts.filter((p) => p.text !== undefined && INVALID_CHARS.test(p.text));
  if (bad.length) errors.push(STRINGS.CLIP_NAME.invalidCharacters(bad.map((p) => p.text).join(' ')));
  if (!parts.some((p) => p.name || (p.text && p.text.trim()))) errors.push(STRINGS.CLIP_NAME.EMPTY_TEMPLATE);
  else if (distinguishing.length && !parts.some((p) => distinguishing.includes(p.name))) warnings.push(rules.noDistinguishing());

  return { parts, errors, warnings, placeholders, folded: text !== String(template ?? '') };
}

/**
 * A text with its compatibility forms folded to plain ASCII, one character
 * at a time (Unicode NFKC): full-width letters become plain (`Ｉ` to `I`),
 * ligatures and circled digits their plain letters. A fold is kept only when
 * it comes out as plain ASCII, so the Windows-1252 characters NFKC would
 * turn into a space and a combining mark or a Greek letter (`´ ¨ µ ½`) stay
 * as typed. VEGAS 14 refused two clips whose names held full-width letters
 * from a player's name; the likely cause is that it opens media through the
 * system code page (#1739, not yet confirmed). Only file names are folded,
 * never the player name shown in the app; letters with no plain form
 * (Cyrillic, CJK, accents) stay as they are.
 */
export function foldName(text) {
  return [...String(text ?? '')].map((c) => {
    const folded = c.normalize('NFKC');
    return folded !== c && /^[ -~]+$/.test(folded) ? folded : c;
  }).join('');
}

/** A value made safe for a file name. */
export function cleanValue(value) {
  return foldName(value).replace(INVALID_CHARS_ALL, '_').trim();
}

function weaponWord(weapon) {
  return String(weapon || '').toLowerCase().replace(/\s+/g, '');
}

function distinct(values) {
  return [...new Set(values.filter(Boolean))];
}

function mostCommon(values) {
  const counts = new Map();
  values.forEach((v) => counts.set(v, (counts.get(v) || 0) + 1));
  return [...counts.entries()].sort((a, b) => b[1] - a[1])[0]?.[0] || null;
}

/** Seconds into the demo as `12m34s`. */
export function timeWord(seconds) {
  const total = Math.max(0, Math.floor(Number(seconds) || 0));
  return `${Math.floor(total / 60)}m${String(total % 60).padStart(2, '0')}s`;
}

/** `{date}`'s day, YYYY-MM-DD in local time; also the queue's Group by Date. */
export function localDate(unixSecs) {
  if (!unixSecs) return null;
  const d = new Date(unixSecs * 1000);
  const pad = (n) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

/** The highlight's row number, 1-based, stable whatever the Player filter
 *  shows: its place in the demo's highlights, the rows Highlight Details
 *  numbers with every player shown (whose they are is the scan's decision,
 *  #573). */
export function highlightRow(demo, streak) {
  const index = (demo?.streaks || []).indexOf(streak);
  return index === -1 ? 1 : index + 1;
}

/**
 * Every placeholder's value for one highlight, over its chosen Kill Range.
 * `null` means missing (only the team placeholders, or data a project saved
 * before #441 doesn't have until the demo is scanned again).
 *
 * The team placeholders come from the project's Teams list (#445):
 * `context.projectTeams` resolves them per highlight, or `context.teams`
 * gives them ready-made. `context.useAs` looks a SteamID up in the Players
 * tab's Use as names (player_alias.js); tests pass their own.
 */
export function highlightValues(demo, streak, context = {}) {
  const kills = streak?.kills || [];
  const start = Math.min(streak?.start_index ?? 0, Math.max(kills.length - 1, 0));
  const end = Math.max(start, Math.min(streak?.end_index ?? kills.length - 1, kills.length - 1));
  const range = kills.slice(start, end + 1);
  const victims = (streak?.victims || []).slice(start, end + 1);
  const victimSides = (streak?.victim_factions || []).slice(start, end + 1).filter((f) => f && f !== 'Unknown');
  const seconds = streak?.viewdemo_times?.[start] ?? range[0]?.[1] ?? 0;
  const map = demo?.map_name ? demo.map_name.replace(/^dod_/i, '') : null;
  const row = context.row ?? highlightRow(demo, streak);
  const teams = context.teams
    || (context.projectTeams ? teamsForHighlight(demo, streak, context.projectTeams) : {});
  // The Players tab's Use as name (#686) stands for both the player's name
  // and the full one; the tag is already out of it.
  const useAs = (context.useAs || useAsName)(streak?.steam_id);
  const player = streak?.target_player || null;
  return {
    name: useAs || nameWithoutTag(player, sideTag(demo, streak?.faction)),
    full_name: useAs || player,
    faction: streak?.faction || null,
    enemy_faction: mostCommon(victimSides),
    map,
    kills: String(range.length || streak?.kill_count || 0),
    headshots: headshotsPlaceholder(streak),
    weapons: distinct(range.map((k) => weaponWord(k[2]))).join('-') || null,
    first_weapon: weaponWord(range[0]?.[2]) || null,
    victims: distinct(victims).join('-') || null,
    first_victim: victims[0] || null,
    row: String(row).padStart(2, '0'),
    time: timeWord(seconds),
    demo: demo?.name ? demo.name.replace(/\.dem$/i, '') : null,
    date: localDate(demo?.modified_unix_secs),
    team_name: teams.team_name || null,
    opponent: teams.opponent || null,
    ...sideTeams(demo, context.projectTeams),
    demo_type: demoType(demo),
    // The Master Queue's match grouping (#685, queue_match_groups.js) keeps
    // these on the demo; `null` until it has run, or when nothing decided
    // the half.
    half: halfWord(demo?.match_info?.half),
    match: demo?.match_info?.match ? String(demo.match_info.match) : null,
  };
}

/** `{demo_type}`: pov or hltv, or null for a demo from a project saved
 *  before it was known. */
function demoType(demo) {
  if (demo?.is_pov === true) return 'pov';
  if (demo?.is_pov === false) return 'hltv';
  return null;
}

/** `{half}`'s word for a half number: h1, h2, or null when unknown. */
export function halfWord(half) {
  return half === 1 ? 'h1' : half === 2 ? 'h2' : null;
}

function applyModifier(value, modifier) {
  if (modifier === 'lower') return value.toLowerCase();
  if (modifier === 'upper') return value.toUpperCase();
  return value;
}

/** `:first`: the value up to its first space, read before the value is
 *  cleaned (so "m00cat :D" gives "m00cat", not "m00cat_D"). */
function firstWord(value) {
  const text = String(value ?? '').trim();
  return text.split(/\s+/)[0] || text;
}

/**
 * Builds a name from a parsed template. Each placeholder's value is cleaned
 * for a file name; a missing one gives its fallback word, else `unknown`.
 * With `maxLength`, long parts are cut (victims, demo, weapons first) until
 * it fits; `{row}`, `{time}` and literal text are never cut.
 */
export function buildName(parsed, values, { maxLength } = {}) {
  let folded = parsed.folded === true;
  let fellBack = false;
  const pieces = parsed.parts.map((p) => {
    // Literal text was folded by parseTemplate.
    if (p.text !== undefined) return { text: p.text, name: null };
    // Shown as typed, so the preview points at it (the error says why).
    if (!(parsed.placeholders || PLACEHOLDERS).includes(p.name)) return { text: p.raw, name: null };
    const value = values[p.name];
    const missing = value === null || value === undefined || value === '';
    const raw = missing ? (p.fallback ?? STRINGS.CLIP_NAME.MISSING_VALUE) : value;
    const source = p.modifier === 'first' ? firstWord(raw) : raw;
    if (foldName(source) !== String(source ?? '')) folded = true;
    let text = cleanValue(source);
    if (isBlankName(text)) {
      // A name that is nothing (or only dots, which Windows strips from the
      // end of a file name) is a missing one, never an empty file name.
      fellBack = true;
      const word = cleanValue(p.fallback ?? '');
      text = isBlankName(word) ? STRINGS.CLIP_NAME.MISSING_VALUE : word;
    }
    return { text: applyModifier(text, p.modifier), name: p.name };
  });
  const joined = () => pieces.map((p) => p.text).join('').replace(/[. ]+$/, '');
  let trimmed = false;
  if (maxLength) {
    const cutOrder = [
      ...TRIM_ORDER,
      ...pieces.filter((p) => p.name && !NEVER_TRIM.has(p.name) && !TRIM_ORDER.includes(p.name))
        .sort((a, b) => b.text.length - a.text.length).map((p) => p.name),
    ];
    for (const name of distinct(cutOrder)) {
      for (const piece of pieces.filter((p) => p.name === name)) {
        const over = joined().length - maxLength;
        if (over <= 0) break;
        const keep = Math.max(1, piece.text.length - over);
        if (keep < piece.text.length) {
          piece.text = piece.text.slice(0, keep).replace(/[-_ ]+$/, '');
          trimmed = true;
        }
      }
    }
  }
  return { name: joined(), trimmed, folded, fellBack };
}

/** A cleaned value with nothing in it, or only dots and spaces. */
function isBlankName(text) {
  return /^[. ]*$/.test(text);
}

/** The longest file name that keeps every export folder's path under the limit. */
export function maxNameLength(exportDirs) {
  const longest = Math.max(0, ...(exportDirs || []).map((d) => String(d).replace(/[\\/]+$/, '').length));
  return PATH_LIMIT - longest - 1 - RENDER_SUFFIX_MARGIN;
}

/**
 * A highlight's clip name: the one typed on its row, else the template's.
 * `{ name, typed, trimmed }`.
 */
export function clipNameFor(demo, streak, template, options = {}) {
  const typedRaw = String(streak?.clipName ?? '');
  const typed = cleanValue(typedRaw).replace(/[. ]+$/, '');
  const folded = foldName(typedRaw) !== typedRaw;
  if (typed) return { name: typed, typed: true, trimmed: false, folded, fellBack: false };
  // A typed name that came to nothing is dropped for the template's.
  const auto = automaticClipName(demo, streak, template, options);
  return { ...auto, fellBack: auto.fellBack || typedRaw.trim() !== '' };
}

/** The template's name for a highlight, ignoring any typed one. A template
 *  with errors gives the default template's name. `projectTeams` (or a
 *  ready `teams`) fills `{team_name}` and `{opponent}`. */
export function automaticClipName(demo, streak, template, { maxLength, teams, projectTeams } = {}) {
  const parsed = parseTemplate(template);
  const source = parsed.errors.length ? parseTemplate(DEFAULT_TEMPLATE) : parsed;
  const values = highlightValues(demo, streak, { teams, projectTeams });
  return { ...buildName(source, values, { maxLength }), typed: false };
}

/** Makes names unique (ignoring case) by adding `_2`, `_3`, ... to repeats. */
export function uniqueNames(names) {
  const seen = new Set();
  return names.map((name) => {
    let candidate = name;
    for (let n = 2; seen.has(candidate.toLowerCase()); n++) candidate = `${name}_${n}`;
    seen.add(candidate.toLowerCase());
    return candidate;
  });
}

/**
 * Clip names for every recorded take the project knows (`take key -> name`),
 * for Render Studio's queue. A take that covers several highlights (an
 * overlap merge) is named after its first one. Names come out unique.
 * `options` are `clipNameFor`'s (`maxLength`, `projectTeams`), and
 * `onReport({ total, folded, fellBack })`, called once with the counts of
 * names changed (#1739), for the caller to log.
 */
export function clipNamesForTakes(takeIndex, demos, template, options = {}) {
  const byUid = new Map();
  (demos || []).forEach((demo) => (demo.streaks || []).forEach((streak) => {
    byUid.set(streakUid(demo.path, streak), { demo, streak });
  }));
  const keys = [];
  let total = 0;
  let foldedCount = 0;
  let fellBackCount = 0;
  const names = [];
  Object.keys(takeIndex || {}).sort().forEach((key) => {
    const highlights = resolveTake(takeIndex, key).map((uid) => byUid.get(uid)).filter(Boolean);
    if (!highlights.length) return;
    highlights.sort((a, b) => a.streak.start_tick - b.streak.start_tick);
    const { demo, streak } = highlights[0];
    const { name, folded, fellBack } = clipNameFor(demo, streak, template, options);
    total += 1;
    if (folded) foldedCount += 1;
    if (fellBack) fellBackCount += 1;
    if (!name) return;
    keys.push(key);
    names.push(name);
  });
  const unique = uniqueNames(names);
  options.onReport?.({ total, folded: foldedCount, fellBack: fellBackCount });
  return Object.fromEntries(keys.map((key, i) => [key, unique[i]]));
}
