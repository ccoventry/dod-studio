import { describe, it, expect } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

// Every `${...}` in a template literal handed straight to innerHTML,
// outerHTML or insertAdjacentHTML is escaped (#2157): demo text (chat, player
// and map names, file names) and backend errors reach these sinks, and with
// the window able to call every backend command, injected markup is more than
// a broken row. An interpolation passes when it is
// - wrapped whole in `escapeHtml(...)` (or the name html.js's escapeHtml is
//   imported under, such as `esc`);
// - a text catalog constant (`STRINGS.AREA.KEY`, `S.KEY`, a SCREAMING_CASE
//   name), a quoted string or number literal, or `x.length`;
// - a catalog function, `Number(...)`, `Math.*(...)` or `.toFixed(...)` whose
//   arguments all pass;
// - a `?:`, `||` or `??` whose every branch passes;
// - an expression holding template literals (`rows.map((r) => `<tr>...`)`),
//   whose own interpolations are checked the same way.
// Anything else needs an ALLOWED entry below with the reason it can't carry
// markup (a number, a colour, HTML built from escaped parts). A template
// first built into a variable and assigned later is not followed: escape
// where the text goes in.
const SRC = path.dirname(fileURLToPath(import.meta.url));

// file → reason and the interpolations (whitespace collapsed) it may leave
// unescaped. An entry ending in `(` allows every call of that local helper,
// which builds its HTML from escaped parts.
const ALLOWED = {
  'analyzer_browser.js': {
    reason: 'a fixed arrow character, and tree rows treeRowHtml builds with esc()',
    exprs: ['thisPcArrow', "driveRoots.map(treeRowHtml).join('')"],
  },
  'analyzer_flags.js': {
    reason: 'teamCard() and the row strings are built above with esc()',
    exprs: ['teamCard(', 'flagRows', 'captureRows', 'playerRows'],
  },
  'analyzer_report.js': {
    reason: 'numbers, team colours from teamColor(), durations from durationText()/formatDuration(), and HTML its helpers build with esc()',
    exprs: [
      'section(', 'groupBlock(', 'overviewRow(', 'teamColor(', 'engagementTable(', 'renderTeamWeaponSections(',
      'banner', 'options', 'rows', 'circles', 'w', 'h', 'k', 'tk', 'color', 'alliesColor', 'axisColor',
      'value', 'label', 'p.stats[0]', 'p.stats[1]', 'p.stats[2]', 'durationText(avgLife)',
      'formatDuration(matchDurationSecs)', 'averageDistanceCell(distances.byWeapon.get(w))',
      'steamIdRowsHtml(steamForms)', 'STRINGS.ANALYZER.connectedSlot(clientId)',
      'STRINGS.ANALYZER.minMaxBadge(durationText(minLife), durationText(maxLife))',
    ],
  },
  'auditor_pane.js': {
    reason: 'a count, a boolean and a hex hash the auditor computes',
    exprs: ['STRINGS.AUDITOR.groupToggleLabel(isExpanded, group.files.length)', 'STRINGS.AUDITOR.identicalHash(hashStr)'],
  },
  'detail_pane.js': {
    reason: 'row numbers, kill indexes and counts, times from durationText(), a status colour, and chips its helpers build with escapeHtml()',
    exprs: [
      'rowNum', 'streakIdx', 'STRINGS.HIGHLIGHTS.rowCheckLabel(rowNum)', 'maxKillIdx + 1', 'streak.start_index + 1',
      'streak.end_index + 1', 'streak.kill_count', 'flagTagChips(streak)', 'repeatBadge', 'partChip',
      'headshotsCell(streak)', 'timeStr', 'durationText(durSecs)',
      'STRINGS.HIGHLIGHTS.stackedWhen(timeStr, durationText(durSecs))', 'statusColor',
    ],
  },
  'map_warnings.js': {
    reason: 'two counts, and rows built above with escapeHtml()',
    exprs: ['STRINGS.MAPS.missingSummary(entries.length, demoCount)', 'rows'],
  },
  'p47_convert_pane.js': {
    reason: 'a class name convertedNote() picks from a fixed set',
    exprs: ['note.cls'],
  },
  'repair_pane.js': {
    reason: 'chips built just above with escapeHtml()',
    exprs: ['maps', 'before'],
  },
  'roll_floors.js': {
    reason: "STRINGS.ROLLS.tooShort's own <code> markup, with the backend's binding escaped where the line is built",
    exprs: ['p'],
  },
  'setup_card.js': {
    reason: 'a whole-number percent, and rows built above with escapeHtml()',
    exprs: ['pct', 'rows'],
  },
  'split_pane.js': {
    reason: 'row indexes, a size from mb() and a class name picked from a fixed set',
    exprs: ['mb(d.size_bytes)', 'k', 'cls', 'k + 1'],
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

/** The `${...}` bodies of the template literal opening at `src[i]`, and where it ends. */
function readTemplate(src, i) {
  const exprs = [];
  i++;
  while (i < src.length) {
    if (src[i] === '\\') { i += 2; continue; }
    if (src[i] === '`') return { end: i + 1, exprs };
    if (src[i] === '$' && src[i + 1] === '{') {
      const end = exprEnd(src, i + 2);
      exprs.push(src.slice(i + 2, end));
      i = end + 1;
      continue;
    }
    i++;
  }
  return { end: i, exprs };
}

/** Index of the `}` closing an interpolation whose body starts at `i`. */
function exprEnd(src, i) {
  let depth = 0;
  while (i < src.length) {
    const c = src[i];
    if (c === "'" || c === '"') { i = skipString(src, i); continue; }
    if (c === '`') { i = readTemplate(src, i).end; continue; }
    if ('([{'.includes(c)) depth++;
    else if (c === '}' && depth === 0) return i;
    else if (')]}'.includes(c)) depth--;
    i++;
  }
  return i;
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

/** True when the `(` at `open` is closed by the last character of `e`. */
function closesAtEnd(e, open) {
  let depth = 0;
  for (let i = open; i < e.length;) {
    const c = e[i];
    if (c === "'" || c === '"') { i = skipString(e, i); continue; }
    if (c === '`') { i = readTemplate(e, i).end; continue; }
    if ('([{'.includes(c)) depth++;
    else if (')]}'.includes(c) && --depth === 0) return i === e.length - 1;
    i++;
  }
  return false;
}

const CONSTANT = /^[A-Za-z_$][\w$]*(\.[A-Z][A-Z0-9_]*)+$|^[A-Z][A-Z0-9_]+$/;
const LITERAL = /^-?\d+(\.\d+)?$|^'([^'\\]|\\.)*'$|^"([^"\\]|\\.)*"$/;
const CATALOG_CALL = /^(STRINGS|[A-Z])(\.[\w$]+)*\.[a-z][\w$]*$/;

/** The parts of interpolation `e` that may carry markup, as written. */
function unsafeParts(e, escapers) {
  e = e.trim();
  while (e.startsWith('(') && closesAtEnd(e, 0)) e = e.slice(1, -1).trim();
  if (e === '' || LITERAL.test(e) || CONSTANT.test(e) || /^[\w$.]+\.length$/.test(e)) return [];

  // `a ? b : c`: only the branches reach the page.
  const [, ...branches] = splitTop(e, /\?(?![?.])/);
  if (branches.length) {
    const sides = splitTop(branches.join('?'), /:/);
    if (sides.length >= 2) {
      return [sides[0], sides.slice(1).join(':')].flatMap((s) => unsafeParts(s, escapers));
    }
  }
  const alternatives = splitTop(e, /\|\||\?\?/);
  if (alternatives.length > 1) return alternatives.flatMap((s) => unsafeParts(s, escapers));

  const call = e.match(/^([A-Za-z_$][\w$.]*)\(/);
  if (call && closesAtEnd(e, call[1].length)) {
    const callee = call[1];
    if (escapers.has(callee)) return [];
    if (/^(Number|Math\.\w+)$/.test(callee) || /\.toFixed$/.test(callee) || CATALOG_CALL.test(callee)) {
      const args = splitTop(e.slice(callee.length + 1, -1), /,/).filter((a) => a.trim());
      if (args.every((a) => unsafeParts(a, escapers).length === 0)) return [];
    }
  }
  if (/\.toFixed\(\d*\)$/.test(e)) return [];
  if (e.includes('`')) return nestedTemplates(e).flatMap((x) => unsafeParts(x, escapers));
  return [e.replace(/\s+/g, ' ')];
}

/** The interpolations of every template literal inside expression `e`. */
function nestedTemplates(e) {
  const exprs = [];
  for (let i = 0; i < e.length;) {
    if (e[i] === "'" || e[i] === '"') { i = skipString(e, i); continue; }
    if (e[i] === '`') {
      const t = readTemplate(e, i);
      exprs.push(...t.exprs);
      i = t.end;
      continue;
    }
    i++;
  }
  return exprs;
}

/** Each unescaped interpolation in `src`'s HTML sinks, with its line. */
function unescapedInterpolations(src) {
  const escapers = new Set(['escapeHtml']);
  for (const m of src.matchAll(/import\s*\{([^}]*)\}\s*from\s*['"]\.{1,2}\/(?:[\w/]+\/)?html\.js['"]/g)) {
    for (const item of m[1].split(',')) {
      const [name, alias] = item.trim().split(/\s+as\s+/);
      if (name === 'escapeHtml') escapers.add(alias || name);
    }
  }
  const found = [];
  for (const m of src.matchAll(/(\.innerHTML\s*\+?=|\.outerHTML\s*=|\.insertAdjacentHTML\s*\([^,()]*,)\s*/g)) {
    const at = m.index + m[0].length;
    if (src[at] !== '`') continue;
    const line = src.slice(0, m.index).split('\n').length;
    for (const expr of readTemplate(src, at).exprs) {
      for (const part of unsafeParts(expr, escapers)) found.push({ line, expr: part });
    }
  }
  return found;
}

function isAllowed(file, expr) {
  return (ALLOWED[file]?.exprs ?? []).some((a) => (a.endsWith('(') ? expr.startsWith(a) : expr === a));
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
  it('every interpolation in an HTML sink is escaped, a constant or allowed with a reason', () => {
    const bad = [];
    for (const file of sourceFiles(SRC)) {
      const rel = path.relative(SRC, file).split(path.sep).join('/');
      for (const { line, expr } of unescapedInterpolations(readFileSync(file, 'utf8'))) {
        if (!isAllowed(rel, expr)) bad.push(`${rel}:${line}: \${${expr}}`);
      }
    }
    expect(bad, 'escape these with escapeHtml() (html.js), or add them to ALLOWED with the reason').toEqual([]);
  });

  it('every ALLOWED entry still matches something', () => {
    const stale = [];
    for (const [file, { exprs }] of Object.entries(ALLOWED)) {
      const found = unescapedInterpolations(readFileSync(path.join(SRC, file), 'utf8')).map((f) => f.expr);
      for (const a of exprs) {
        if (!found.some((e) => (a.endsWith('(') ? e.startsWith(a) : e === a))) stale.push(`${file}: ${a}`);
      }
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
});
