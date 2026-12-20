import { describe, it, expect } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

// Every `${...}` that reaches innerHTML, outerHTML or insertAdjacentHTML is
// escaped (#2157): demo text (chat, player and map names, file names) and
// backend errors reach these sinks, and with the window able to call every
// backend command, injected markup is more than a broken row. The check reads
// - every template in a sink's whole right-hand side, to the end of its
//   statement (`list.innerHTML = rows.map((r) => `<tr>...`).join('')`);
// - every template with a tag in the body of a function that returns HTML
//   (a template with a tag, another such function's result or an escaper's),
//   since its HTML reaches a sink through its caller (#2195's review);
// - the value of a local variable put into either, every `x =` and `x +=` it
//   gets in the function that declares it.
// An interpolation passes when it is
// - wrapped whole in `escapeHtml(...)` (or the name html.js's escapeHtml is
//   imported under, such as `esc`);
// - a text catalog constant (`STRINGS.AREA.KEY`, `S.KEY`, a SCREAMING_CASE
//   name), a quoted string or number literal, or `x.length`;
// - a catalog function, `Number(...)`, `Math.*(...)` or `.toFixed(...)` whose
//   arguments all pass;
// - a call of an HTML helper from this file or an import, whose body is
//   checked where it is defined, or `xs.map(f).join(...)` where `f` passes;
// - a `?:`, `||`, `??` or `+` whose every part passes;
// - an expression holding template literals, whose own interpolations are
//   checked the same way.
// Anything else needs an ALLOWED entry below with the reason it can't carry
// markup (a number, a colour, a fixed class name). What it does not follow:
// a variable filled by `push` or an index, a function's parameters (except
// through ALLOWED's `name(` entries) and text set by another module.
const SRC = path.dirname(fileURLToPath(import.meta.url));

// file → reason and the interpolations (whitespace collapsed) it may leave
// unescaped. Two kinds of entry change how a call is read:
// - `exprs` ending in `(` name a helper whose arguments reach the page as
//   they are (section()'s rows): a call passes when every argument passes;
// - `safeCalls` names functions whose result can't carry markup whatever their
//   arguments: they escape, or return digits or a value from a fixed set.
// A helper defined in the same file, or imported from one under src/, needs
// no entry: its body is checked where it is defined.
const ALLOWED = {
  'analyzer_browser.js': {
    reason: 'a demo count, and a row class joined from fixed class names',
    exprs: ['count', 'classes'],
  },
  'analyzer_flags.js': {
    reason: "capture, block and point counts, and the report's own escaper, colour and time helpers (analyzer_report.js passes esc, teamColor and formatMMSS)",
    exprs: ['t.captures', 'A.flagsTeamBadge(t.captures, t.fromEnemy, t.blocks, t.attempts)', 'f.captures', 'f.blocked', 'p.caps', 'p.breaks', 'p.points'],
    safeCalls: ['h.esc', 'h.teamColor', 'h.formatMMSS'],
  },
  'analyzer_loading.js': {
    reason: "the loading view's own catalog text, never a file name (analyzerLoadingView), and its percent",
    exprs: ['view.text', 'view.pct'],
  },
  'analyzer_report.js': {
    reason: "numbers, team and keyword colours, times from the duration formatters, catalog labels passed to the steam-id and chat-filter rows, and section()'s row values, whose callers' arguments are checked",
    exprs: [
      'section(', 'val', 'label', 'value', 'String(di.demo_protocol)', 'color', 'earliest.color', 'nearest.color', 'nearest.y',
      'matchDuration', 'killsCell', 'score', 'tot[1]', 'tot[2]', 'p.stats[0]', 'p.stats[1]', 'p.stats[2]', 'k', 'tk', 'idx', 'i', 'w', 'h', 'r.count', 'allies', 'axis',
      'STRINGS.ANALYZER.connectedSlot(clientId)',
      'renderTeamWeaponSections(players, st.allies_are_british)',
    ],
    safeCalls: ['teamColor', 'durationText', 'formatDuration', 'formatGameTime', 'formatMMSS'],
  },
  'auditor_pane.js': {
    reason: 'a count, a boolean and a hex hash the auditor computes',
    exprs: ['STRINGS.AUDITOR.groupToggleLabel(isExpanded, group.files.length)', 'STRINGS.AUDITOR.identicalHash(hashStr)'],
  },
  'cfg_warnings.js': {
    reason: "NOT ESCAPED YET (#2202): a .cfg file's cvar names, values and file names and the user's typed commands go in raw; section()'s and joinSections()'s parameters carry those rows, catalog titles and advice, and an accent colour",
    exprs: [
      'STRINGS.CFG.conflictRow(c.cvar, values, c.effective.value)', 'STRINGS.CFG.tooLongRow(c, new TextEncoder().encode(c).length)',
      'STRINGS.CFG.fatalRow(f.cvar, f.value, f.required, f.file, f.line)',
      'STRINGS.CFG.bannedRowDetailed(b.command, STRINGS.CFG.BANNED_REASONS[cvarOf(b.command)])', 'f.cvar', 'f.value',
      'STRINGS.CFG.location(f.file, f.line)', 'STRINGS.CFG.decalDefaultRow(decalDefaultRing)',
      'STRINGS.CFG.noopRow(n.command, STRINGS.CFG.NOOP_REASONS[n.cvar], n.source)', 'STRINGS.CFG.hazardRow(h.command)', 'text',
      'style', 'title', 'rows', 'advice', 'html',
    ],
  },
  'detail_pane.js': {
    reason: 'row numbers, kill indexes and counts, times from clockFloor()/durationText(), status names and colours from a fixed list, and the headshot count',
    exprs: [
      'streakIdx', 'maxKillIdx', 'streak.start_index', 'streak.end_index', 'streak.kill_count', 'timeStr', 's',
      'mergedBadge',
    ],
    safeCalls: ['durationText', 'colorOfStatus', 'headshotsCell'],
  },
  'flag_tags.js': {
    reason: "a flag tag's key, one of analysis's fixed tag names (FLAG_TAG_LABELS)",
    exprs: ['tag'],
  },
  'map_warnings.js': {
    reason: 'two counts',
    exprs: ['STRINGS.MAPS.missingSummary(entries.length, demoCount)'],
  },
  'overviews_pane.js': {
    reason: "svgCursor() builds a CSS cursor value from fixed SVG strings and numbers, not HTML for a sink",
    exprs: ['body', 'x', 'y', 'fallback'],
  },
  'p47_convert_pane.js': {
    reason: 'a class name convertedNote() picks from a fixed set',
    exprs: ['note.cls'],
  },
  'roll_floors.js': {
    reason: "STRINGS.ROLLS.tooShort's own <code> markup, with the backend's binding escaped where the line is built",
    exprs: ['p'],
  },
  'setting_values.js': {
    reason: "a class name from a fixed set, and otherCell()'s values, which it escapes",
    exprs: ['cls', 'otherCell(row, live)'],
  },
  'setup_card.js': {
    reason: 'a step key from the fixed checklist and a whole-number percent',
    exprs: ['step.key', 'pct'],
  },
  'setup_window.js': {
    reason: "a status class ('ok', 'bad') and a fixed button id, step indexes and a class from fixed names, and pathHtml(), which escapes the path before adding line breaks",
    exprs: ['kind', 'buttonId', 'cls', 'i'],
    safeCalls: ['pathHtml'],
  },
  'split_pane.js': {
    reason: 'row indexes, a size from mb() and a class name picked from a fixed set',
    exprs: ['k', 'cls'],
    safeCalls: ['mb'],
  },
  'timing_diagram.js': {
    reason: 'catalog event labels and a time from the catalog',
    exprs: ['C.timingDiagramTime(e.time)', 'e.label'],
  },
};

function skipString(src, i) {
  const quote = src[i];
  i++;
  while (i < src.length && src[i] !== quote) {
    if (src[i] === '\\') i++;
    i++;
  }
  return i + 1;
}

/** Where the comment starting at `src[i]` ends, or `i` when none starts there. */
function skipComment(src, i) {
  if (src[i] !== '/') return i;
  if (src[i + 1] === '/') {
    const nl = src.indexOf('\n', i);
    return nl < 0 ? src.length : nl;
  }
  if (src[i + 1] === '*') {
    const close = src.indexOf('*/', i + 2);
    return close < 0 ? src.length : close + 2;
  }
  return i;
}

/** Where the string, template or comment starting at `src[i]` ends, or `i` when none starts there. */
function skipNonCode(src, i) {
  const c = src[i];
  if (c === "'" || c === '"') return skipString(src, i);
  if (c === '`') return readTemplate(src, i).end;
  return skipComment(src, i);
}

/** The template literal opening at `src[i]`: its `${...}` bodies with where
 *  each starts, its literal text, and where it ends. */
function readTemplate(src, i) {
  const exprs = [];
  let text = '';
  i++;
  while (i < src.length) {
    if (src[i] === '\\') { text += src.slice(i, i + 2); i += 2; continue; }
    if (src[i] === '`') return { end: i + 1, exprs, text };
    if (src[i] === '$' && src[i + 1] === '{') {
      const end = exprEnd(src, i + 2);
      exprs.push({ at: i + 2, expr: src.slice(i + 2, end) });
      i = end + 1;
      continue;
    }
    text += src[i];
    i++;
  }
  return { end: i, exprs, text };
}

/** Index of the `}` closing an interpolation whose body starts at `i`. */
function exprEnd(src, i) {
  let depth = 0;
  while (i < src.length) {
    const c = src[i];
    const next = skipNonCode(src, i);
    if (next !== i) { i = next; continue; }
    if ('([{'.includes(c)) depth++;
    else if (c === '}' && depth === 0) return i;
    else if (')]}'.includes(c)) depth--;
    i++;
  }
  return i;
}

/** Where the expression starting at `i` ends: a top-level `;` or `,`, or the
 *  bracket closing one it sits in. */
function expressionEnd(src, i) {
  let depth = 0;
  while (i < src.length) {
    const c = src[i];
    const next = skipNonCode(src, i);
    if (next !== i) { i = next; continue; }
    if ('([{'.includes(c)) depth++;
    else if (')]}'.includes(c)) {
      if (depth === 0) return i;
      depth--;
    } else if ((c === ';' || c === ',') && depth === 0) return i;
    i++;
  }
  return i;
}

/** Index of the bracket closing the one at `open`. */
function closeOf(src, open) {
  let depth = 0;
  for (let i = open; i < src.length;) {
    const c = src[i];
    const next = skipNonCode(src, i);
    if (next !== i) { i = next; continue; }
    if ('([{'.includes(c)) depth++;
    else if (')]}'.includes(c) && --depth === 0) return i;
    i++;
  }
  return src.length;
}

/** `e` split at each top-level match of `re` (outside brackets, strings and templates). */
function splitTop(e, re) {
  const parts = [];
  let depth = 0;
  let last = 0;
  for (let i = 0; i < e.length;) {
    const c = e[i];
    if (c === "'" || c === '"') { i = skipString(e, i); continue; }
    if (c === '`') { i = readTemplate(e, i).end; continue; }
    if ('([{'.includes(c)) depth++;
    else if (')]}'.includes(c)) depth--;
    else if (depth === 0) {
      const m = e.slice(i).match(re);
      if (m && m.index === 0) {
        parts.push(e.slice(last, i));
        i += m[0].length;
        last = i;
        continue;
      }
    }
    i++;
  }
  parts.push(e.slice(last));
  return parts;
}

/** True when the bracket at `open` is closed by the last character of `e`. */
function closesAtEnd(e, open) {
  return closeOf(e, open) === e.length - 1;
}

const CONSTANT = /^[A-Za-z_$][\w$]*(\.[A-Z][A-Z0-9_]*)+$|^[A-Z][A-Z0-9_]+$/;
const LITERAL = /^-?\d+(\.\d+)?$|^'([^'\\]|\\.)*'$|^"([^"\\]|\\.)*"$/;
const CATALOG_CALL = /^(STRINGS|[A-Z])(\.[\w$]+)*\.[a-z][\w$]*$/;
// Literal text that makes a template HTML: an opening, closing or comment tag.
const TAG = /<[A-Za-z/!]/;

/** The parts of interpolation `e` that may carry markup, as written. `ctx`
 *  holds the file's escapers, its HTML helpers (whose bodies are checked
 *  where they are defined) and the helpers whose arguments are checked at
 *  each call. */
function unsafeParts(e, ctx) {
  e = e.replace(/^(\s*(\/\/[^\n]*|\/\*[\s\S]*?\*\/))+/, '').trim();
  if (e.startsWith('...')) e = e.slice(3).trim();
  while (e.startsWith('(') && closesAtEnd(e, 0)) e = e.slice(1, -1).trim();
  if (e === '' || LITERAL.test(e) || CONSTANT.test(e) || /^[\w$.]+\.length$/.test(e)) return [];
  if (/^[A-Za-z_$][\w$]*$/.test(e) && !ctx.shadowed.has(e) && safeVariable(e, ctx)) return [];

  // `a ? b : c`: only the branches reach the page.
  const [, ...branches] = splitTop(e, /\?(?![?.])/);
  if (branches.length) {
    const sides = splitTop(branches.join('?'), /:/);
    if (sides.length >= 2) {
      return [sides[0], sides.slice(1).join(':')].flatMap((s) => unsafeParts(s, ctx));
    }
  }
  const alternatives = splitTop(e, /\|\||\?\?/);
  if (alternatives.length > 1) return alternatives.flatMap((s) => unsafeParts(s, ctx));
  // `a + b`: both reach the page.
  const terms = splitTop(e, /\+(?![+=])/);
  if (terms.length > 1 && terms[0].trim()) return terms.flatMap((s) => unsafeParts(s, ctx));

  // `[a, b]`: values handed to a helper whose arguments are checked (section()'s rows).
  if (e.startsWith('[') && closesAtEnd(e, 0)) {
    return splitTop(e.slice(1, -1), /,/).filter((a) => a.trim()).flatMap((a) => unsafeParts(a, ctx));
  }

  // `xs.map(f).join('')`: only what `f` returns reaches the page.
  const callback = mapCallback(e);
  if (callback !== null) {
    const arrow = callback.match(/^(?:\(([^()]*)\)|([A-Za-z_$][\w$]*))\s*=>\s*([\s\S]*)$/);
    if (arrow && !arrow[3].startsWith('{')) {
      const inner = { ...ctx, shadowed: new Set([...ctx.shadowed, ...identifiers(arrow[1] ?? arrow[2])]) };
      return unsafeParts(arrow[3], inner);
    }
    if (ctx.helpers.has(callback) || ctx.escapers.has(callback)) return [];
  }

  const call = e.match(/^([A-Za-z_$][\w$.]*)\(/);
  if (call && closesAtEnd(e, call[1].length)) {
    const callee = call[1];
    const args = splitTop(e.slice(callee.length + 1, -1), /,/).filter((a) => a.trim());
    if (ctx.escapers.has(callee)) return [];
    if (ctx.argHelpers.has(callee)) {
      ctx.argHelpersCalled.add(callee);
      return args.flatMap((a) => unsafeParts(a, ctx));
    }
    if (ctx.helpers.has(callee)) return [];
    if (/^(Number|Math\.\w+)$/.test(callee) || /\.toFixed$/.test(callee) || CATALOG_CALL.test(callee)) {
      if (args.every((a) => unsafeParts(a, ctx).length === 0)) return [];
    }
  }
  if (/\.toFixed\(\d*\)$/.test(e)) return [];
  if (e.includes('`')) {
    // A callback's parameters inside `e` are not the variables of the same name outside it.
    const inner = { ...ctx, shadowed: new Set([...ctx.shadowed, ...arrowParams(e)]) };
    // Each interpolation is read where it sits, so a variable declared inside a callback is found.
    const base = ctx.src.indexOf(e, ctx.at);
    return templatesIn(e, 0, e.length).flatMap((t) => t.exprs).flatMap(({ at, expr }) =>
      unsafeParts(expr, { ...inner, at: base < 0 ? ctx.at : base + at }));
  }
  const part = e.replace(/\s+/g, ' ');
  if (ctx.allowed.has(part)) {
    ctx.allowedUsed.add(part);
    return [];
  }
  return [part];
}

/** The callback of `xs.map(f)` or `xs.map(f).join(...)`, or null when `e` is neither. */
function mapCallback(e) {
  let end = e.length - 1;
  if (e[end] !== ')') return null;
  let open = openOf(e, end);
  if (/\.join$/.test(e.slice(0, open))) {
    end = open - '.join'.length - 1;
    while (/\s/.test(e[end])) end--;
    if (e[end] !== ')') return null;
    open = openOf(e, end);
  }
  if (!/\.map$/.test(e.slice(0, open))) return null;
  return e.slice(open + 1, end).trim();
}

/** Index of the bracket opening the one that closes at `close`. */
function openOf(src, close) {
  let depth = 0;
  for (let i = close; i >= 0; i--) {
    if (')]}'.includes(src[i])) depth++;
    else if ('([{'.includes(src[i]) && --depth === 0) return i;
  }
  return 0;
}

/** The names in a parameter list. */
function identifiers(text) {
  return text.match(/[A-Za-z_$][\w$]*/g) ?? [];
}

/** The parameters of every arrow function in `e`. */
function arrowParams(e) {
  return [...e.matchAll(/\(([^()]*)\)\s*=>|([A-Za-z_$][\w$]*)\s*=>/g)].flatMap((m) => identifiers(m[1] ?? m[2]));
}

/** Every function in `src`: the [from, to) its parameters and body cover, and its parameter names. */
function functionScopes(src) {
  const scopes = [];
  for (const m of src.matchAll(/\bfunction\b\s*\*?\s*[\w$]*\s*\(/g)) {
    const open = m.index + m[0].length - 1;
    const close = closeOf(src, open);
    let i = close + 1;
    while (/\s/.test(src[i] ?? '')) i++;
    if (src[i] === '{') scopes.push({ from: open, to: closeOf(src, i) + 1, params: identifiers(src.slice(open + 1, close)) });
  }
  for (const m of src.matchAll(/=>/g)) {
    let j = m.index - 1;
    while (j >= 0 && /\s/.test(src[j])) j--;
    let from;
    let params;
    if (src[j] === ')') {
      from = openOf(src, j);
      params = identifiers(src.slice(from + 1, j));
    } else {
      const id = src.slice(0, j + 1).match(/[A-Za-z_$][\w$]*$/);
      if (!id) continue;
      from = j + 1 - id[0].length;
      params = [id[0]];
    }
    let i = m.index + 2;
    while (/\s/.test(src[i] ?? '')) i++;
    scopes.push({ from, to: src[i] === '{' ? closeOf(src, i) + 1 : expressionEnd(src, i), params });
  }
  return [...scopes, { from: 0, to: src.length, params: [] }].sort((a, b) => (a.to - a.from) - (b.to - b.from));
}

/** True when local variable `name`, read at `ctx.at`, only ever gets values
 *  that pass: every `name =` and `name +=` in the scope that declares it. A
 *  parameter, a variable filled by `push` or an index, and one declared
 *  nowhere in the file fail. */
function safeVariable(name, ctx) {
  if (ctx.following.has(name)) return true; // `html = html + ...`: its other values are checked
  const { src, scopes } = ctx;
  const innermost = (pos) => scopes.find((s) => s.from <= pos && pos < s.to);
  for (const scope of scopes.filter((s) => s.from <= ctx.at && ctx.at < s.to)) {
    if (scope.params.includes(name)) return false;
    const body = src.slice(scope.from, scope.to);
    const declared = [...body.matchAll(new RegExp(`\\b(?:const|let|var)\\s+${name.replace(/\$/g, '\\$')}\\s*[=;]`, 'g'))]
      .some((d) => innermost(scope.from + d.index) === scope);
    if (!declared) continue;
    const id = name.replace(/\$/g, '\\$');
    if (new RegExp(`(?<![\\w$.])${id}\\s*(\\[|\\.(push|unshift|splice)\\()`).test(body)) return false;
    const following = new Set([...ctx.following, name]);
    return [...body.matchAll(new RegExp(`(?<![\\w$.])${id}\\s*\\+?=(?![=>])`, 'g'))].every((a) => {
      const at = scope.from + a.index + a[0].length;
      return unsafeParts(src.slice(at, expressionEnd(src, at)), { ...ctx, at, following, shadowed: new Set() }).length === 0;
    });
  }
  return false;
}

/** The template literals in `src[from, to)` that no other template holds. */
function templatesIn(src, from, to) {
  const found = [];
  for (let i = from; i < to;) {
    if (src[i] === '`') {
      const t = readTemplate(src, i);
      found.push({ start: i, ...t });
      i = t.end;
      continue;
    }
    const next = skipNonCode(src, i);
    i = next === i ? i + 1 : next;
  }
  return found;
}

/** Named functions in `src` that return HTML (a `return` or arrow body holding
 *  a template with a tag, or a call to another such function or an escaper):
 *  name → the
 *  [from, to) of its body. */
function htmlHelpers(src, escapers) {
  const helpers = new Map();
  const candidates = [];
  const heads = /\bfunction\s+([A-Za-z_$][\w$]*)\s*\(|\b(?:const|let|var)\s+([A-Za-z_$][\w$]*)\s*=\s*(?:async\s+)?(function\b[^(]*\(|\(|[A-Za-z_$][\w$]*\s*=>)/g;
  for (const m of src.matchAll(heads)) {
    const name = m[1] ?? m[2];
    let i = m.index + m[0].length;
    if (m[0].endsWith('(')) {
      i = closeOf(src, i - 1) + 1;
      while (/\s/.test(src[i] ?? '')) i++;
      if (m[1] === undefined && !m[3].startsWith('function')) {
        if (!src.startsWith('=>', i)) continue; // `const x = (a + b)`, not a function
        i += 2;
      }
    }
    while (/\s/.test(src[i] ?? '')) i++;
    const body = src[i] === '{' ? [i, closeOf(src, i) + 1] : [i, expressionEnd(src, i)];
    const returned = src[i] === '{'
      ? [...src.slice(...body).matchAll(/\breturn\b/g)].map((r) => {
          const at = body[0] + r.index + 6;
          return [at, expressionEnd(src, at)];
        })
      : [body];
    candidates.push({ name, body, returned });
  }
  // A function returning another helper's HTML (`return status('ok', text)`) is one too.
  const returnsHtml = ([from, to], body) => {
    const e = src.slice(from, to).trim();
    // `return out;` after `out += `<span>...``
    if (/^[A-Za-z_$][\w$]*;?$/.test(e) && templatesIn(src, ...body).some(holdsTag)) return true;
    const call = e.match(/^([A-Za-z_$][\w$]*)\(/);
    return templatesIn(src, from, to).some(holdsTag)
      || (call !== null && (helpers.has(call[1]) || escapers.has(call[1])) && closesAtEnd(e, call[1].length));
  };
  for (let grew = true; grew;) {
    grew = false;
    for (const { name, body, returned } of candidates) {
      if (!helpers.has(name) && returned.some((r) => returnsHtml(r, body))) {
        helpers.set(name, body);
        grew = true;
      }
    }
  }
  return helpers;
}

/** True when template `t`, or one inside its interpolations, has a tag in its literal text. */
function holdsTag(t) {
  return TAG.test(t.text) || t.exprs.some(({ expr }) => templatesIn(expr, 0, expr.length).some(holdsTag));
}

/** Each unescaped interpolation in `src`'s HTML sinks and HTML helpers, with
 *  its line, and the arg-checked helpers the file calls. `options.argHelpers`
 *  names helpers whose arguments are checked at each call (ALLOWED's `name(`
 *  entries); `options.escapers` adds escapers under other names. */
function scanHtml(src, { argHelpers = [], escapers = [], allowed = [], imported = [] } = {}) {
  const ctx = {
    escapers: new Set(['escapeHtml', ...escapers]),
    argHelpers: new Set(argHelpers),
    argHelpersCalled: new Set(),
    allowed: new Set(allowed),
    allowedUsed: new Set(),
    helpers: new Set(imported),
    src,
    scopes: functionScopes(src),
    at: 0,
    following: new Set(),
    shadowed: new Set(),
  };
  for (const m of src.matchAll(/import\s*\{([^}]*)\}\s*from\s*['"]\.{1,2}\/(?:[\w/]+\/)?html\.js['"]/g)) {
    for (const item of m[1].split(',')) {
      const [name, alias] = item.trim().split(/\s+as\s+/);
      if (name === 'escapeHtml') ctx.escapers.add(alias || name);
    }
  }
  const templates = new Map();
  // A sink's whole right-hand side, to the end of its statement: every
  // template in it reaches the page (`rows.map((r) => `<tr>...`).join('')`).
  for (const m of src.matchAll(/(\.innerHTML\s*\+?=|\.outerHTML\s*=|\.insertAdjacentHTML\s*\([^,()]*,)\s*/g)) {
    const at = m.index + m[0].length;
    for (const t of templatesIn(src, at, expressionEnd(src, at))) templates.set(t.start, t);
  }
  // A helper's HTML reaches a sink through its caller, so its body is checked
  // here and a call to it passes.
  for (const [name, [from, to]] of htmlHelpers(src, ctx.escapers)) {
    ctx.helpers.add(name);
    for (const t of templatesIn(src, from, to)) if (holdsTag(t)) templates.set(t.start, t);
  }
  const found = [];
  for (const t of [...templates.values()].sort((a, b) => a.start - b.start)) {
    for (const { at, expr } of t.exprs) {
      const line = src.slice(0, at).split('\n').length;
      for (const part of unsafeParts(expr, { ...ctx, at })) found.push({ line, expr: part });
    }
  }
  return { found, argHelpersCalled: ctx.argHelpersCalled, allowedUsed: ctx.allowedUsed };
}

/** Each unescaped interpolation in `src`'s HTML sinks and helpers, with its line. */
function unescapedInterpolations(src, options) {
  return scanHtml(src, options).found;
}

/** The names `src` imports from html.js or from another file's HTML helpers. */
function importedNames(src) {
  return [...src.matchAll(/import\s*\{([^}]*)\}\s*from\s*['"](\.{1,2}\/[\w/.]+)['"]/g)].flatMap((m) =>
    m[1].split(',').filter((item) => item.trim()).map((item) => {
      const [name, alias] = item.trim().split(/\s+as\s+/);
      return { name, local: alias || name, from: m[2] };
    }));
}

/** The HTML helpers `file` (relative to SRC) imports from other files, by
 *  the names it calls them: their bodies are checked in their own files. */
function importedHelpers(file) {
  const src = readFileSync(path.join(SRC, file), 'utf8');
  return importedNames(src).filter(({ name, from }) => {
    const other = path.join(path.dirname(path.join(SRC, file)), from);
    if (!existsSync(other)) return false;
    const otherSrc = readFileSync(other, 'utf8');
    const escapers = new Set(['escapeHtml', ...importedNames(otherSrc).filter((i) => i.name === 'escapeHtml').map((i) => i.local)]);
    return htmlHelpers(otherSrc, escapers).has(name);
  }).map(({ local }) => local);
}

/** The scan options ALLOWED gives `file` (relative to SRC). */
function optionsFor(file) {
  const entry = ALLOWED[file] ?? { exprs: [] };
  return {
    imported: importedHelpers(file),
    argHelpers: entry.exprs.filter((a) => a.endsWith('(')).map((a) => a.slice(0, -1)),
    escapers: entry.safeCalls ?? [],
    allowed: entry.exprs.filter((a) => !a.endsWith('(')),
  };
}

function sourceFiles(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    if (e.name === 'test_fixtures') return [];
    const p = path.join(dir, e.name);
    if (e.isDirectory()) return sourceFiles(p);
    return e.name.endsWith('.js') && !e.name.endsWith('.test.js') ? [p] : [];
  });
}

describe('innerHTML escaping (#2157)', () => {
  it('every interpolation in an HTML sink or helper is escaped, a constant or allowed with a reason', () => {
    const bad = [];
    for (const file of sourceFiles(SRC)) {
      const rel = path.relative(SRC, file).split(path.sep).join('/');
      for (const { line, expr } of unescapedInterpolations(readFileSync(file, 'utf8'), optionsFor(rel))) {
        bad.push(`${rel}:${line}: \${${expr}}`);
      }
    }
    expect(bad, 'escape these with escapeHtml() (html.js), or add them to ALLOWED with the reason').toEqual([]);
  });

  it('every ALLOWED entry still matches something', () => {
    const stale = [];
    for (const [file, { exprs, safeCalls = [] }] of Object.entries(ALLOWED)) {
      const src = readFileSync(path.join(SRC, file), 'utf8');
      const { argHelpersCalled, allowedUsed } = scanHtml(src, optionsFor(file));
      for (const a of exprs) {
        const used = a.endsWith('(') ? argHelpersCalled.has(a.slice(0, -1)) : allowedUsed.has(a);
        if (!used) stale.push(`${file}: ${a}`);
      }
      for (const name of safeCalls) if (!src.includes(`${name}(`)) stale.push(`${file}: ${name}()`);
    }
    expect(stale).toEqual([]);
  });

  it('flags a bare name and passes the escaped and constant forms', () => {
    const src = [
      "import { escapeHtml as esc } from './html.js';",
      'a.innerHTML = `<b>${name}</b>`;',
      'b.innerHTML = `<b>${esc(name)}</b><i>${STRINGS.X.TITLE}</i>${n ? "x" : \'\'}`;',
      'c.innerHTML += `${rows.map((r) => `<td>${r.player}</td>`).join(\'\')}`;',
      "d.insertAdjacentHTML('beforeend', `${STRINGS.X.failed(esc(e))}${STRINGS.X.failed(e)}`);",
    ].join('\n');
    expect(unescapedInterpolations(src)).toEqual([
      { line: 2, expr: 'name' },
      { line: 4, expr: 'r.player' },
      { line: 5, expr: 'STRINGS.X.failed(e)' },
    ]);
  });

  // The three removals #2195's review made by hand, each of which the first
  // version of this check let through.
  it('reads a whole right-hand side, not only a template right after the sink', () => {
    const src = [
      "import { escapeHtml as esc } from './html.js';",
      'list.innerHTML = filtered.map((m) => {',
      '  const body = `<b>${esc(m.sender)}:</b> ${m.text}`;',
      '  return `<div>${body}</div>`;',
      "}).join('');",
      "ok.innerHTML = filtered.map((m) => `<div>${esc(m.text)}</div>`).join('');",
    ].join('\n');
    expect(unescapedInterpolations(src)).toEqual([
      { line: 3, expr: 'm.text' },
      { line: 4, expr: 'body' },
    ]);
  });

  it("reads a helper's body, and a variable the helper builds its HTML in", () => {
    const src = [
      "import { escapeHtml as esc } from './html.js';",
      'function renderRow(p) {',
      '  const badge = p.pov ? `<span>${STRINGS.X.POV}</span>` : \'\';',
      '  return `<tr><td>${p.name}</td><td>${esc(p.cls)}${badge}</td></tr>`;',
      '}',
      'const block = (players) => {',
      "  const rows = players.map((p) => renderRow(p)).join('');",
      '  return `<tbody>${rows}</tbody>`;',
      '};',
      'el.innerHTML = `<table>${block(players)}</table>`;',
    ].join('\n');
    expect(unescapedInterpolations(src)).toEqual([{ line: 4, expr: 'p.name' }]);
  });

  it("checks the arguments of a helper that puts them in as they are", () => {
    const src = [
      "import { escapeHtml as esc } from './html.js';",
      "const section = (title, rows) => `<h4>${esc(title)}</h4>${rows.map(([l, v]) => `<td>${esc(l)}</td><td>${v}</td>`).join('')}`;",
      'el.innerHTML = `${section(STRINGS.X.TITLE, [[STRINGS.X.MAP, di.map_name], [STRINGS.X.MAP, esc(di.map_name)]])}`;',
    ].join('\n');
    expect(unescapedInterpolations(src, { argHelpers: ['section'], allowed: ['v'] })).toEqual([{ line: 3, expr: 'di.map_name' }]);
    expect(unescapedInterpolations(src)).toEqual([{ line: 2, expr: 'v' }]);
  });
});
