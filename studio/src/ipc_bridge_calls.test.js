import { describe, it, expect } from 'vitest';
import { readFileSync } from 'node:fs';

// Two guards on the bridge every backend call goes through (#2170;
// ipc_bridge_only.test.js keeps `invoke` inside it). Each `invoke(...)`
// carries its `.catch(` (CLAUDE.md, Tauri IPC), and each command it names is
// one the backend registers: a renamed command otherwise fails only in the
// built app, since the e2e mock answers an unknown command with `undefined`.

const read = (path) => readFileSync(new URL(path, import.meta.url), 'utf8');
const BRIDGE = read('./ipc_bridge.js');
const LIB_RS = read('../src-tauri/src/lib.rs');
const E2E_CORE_MOCK = read('../tests/e2e/mocks/tauri-core.js');

/** The source with comments and the text inside string literals turned to
 *  spaces (newlines kept), so every index still points at the same place and a
 *  `;`, brace or `invoke(` inside a string or a comment counts for nothing.
 *  A template literal's `${...}` stays code. Enough for this file, which has
 *  no regular-expression literals. */
function codeOnly(src) {
  const out = src.split('');
  const blank = (from, to) => {
    for (let k = from; k < to; k++) if (out[k] !== '\n') out[k] = ' ';
  };
  // Open template literals; each holds the brace depth its `${` started at.
  const templates = [];
  let braces = 0;
  let i = 0;
  // Skips a template literal's text from `i` to its end or its next `${`.
  const templateText = () => {
    const start = i;
    while (i < src.length) {
      if (src[i] === '\\') { i += 2; continue; }
      if (src[i] === '`') { blank(start, i); templates.pop(); i++; return; }
      if (src[i] === '$' && src[i + 1] === '{') {
        blank(start, i);
        templates[templates.length - 1] = braces;
        braces++;
        i += 2;
        return;
      }
      i++;
    }
  };
  while (i < src.length) {
    const c = src[i];
    if (c === '/' && src[i + 1] === '/') {
      const end = src.indexOf('\n', i);
      blank(i, end < 0 ? src.length : end);
      i = end < 0 ? src.length : end;
    } else if (c === '/' && src[i + 1] === '*') {
      const end = src.indexOf('*/', i + 2) + 2;
      blank(i, end);
      i = end;
    } else if (c === '"' || c === "'") {
      let j = i + 1;
      while (j < src.length && src[j] !== c) j += src[j] === '\\' ? 2 : 1;
      blank(i + 1, j);
      i = j + 1;
    } else if (c === '`') {
      templates.push(null);
      i++;
      templateText();
    } else if (c === '{') {
      braces++;
      i++;
    } else if (c === '}') {
      braces--;
      i++;
      if (templates.length && templates[templates.length - 1] === braces) templateText();
    } else {
      i++;
    }
  }
  return out.join('');
}

const CODE = codeOnly(BRIDGE);

/** Index just past the `)` that closes the `(` at `open`. */
function closeParen(code, open) {
  let depth = 0;
  for (let k = open; k < code.length; k++) {
    if (code[k] === '(') depth++;
    else if (code[k] === ')' && --depth === 0) return k + 1;
  }
  return code.length;
}

/** Where the statement that holds `from` ends: its `;`, or the `}` that
 *  closes the block it sits in. */
function statementEnd(code, from) {
  let braces = 0;
  let parens = 0;
  for (let k = from; k < code.length; k++) {
    const c = code[k];
    if (c === '{') braces++;
    else if (c === '}' && --braces < 0) return k;
    else if (c === '(' || c === '[') parens++;
    else if (c === ')' || c === ']') parens--;
    else if (c === ';' && braces === 0 && parens <= 0) return k;
  }
  return code.length;
}

/** Every `invoke(` call in the bridge: where it starts, the rest of its
 *  statement after its own argument list, and the line, for the message. */
function invokeCalls() {
  return [...CODE.matchAll(/(?<![.\w$])invoke\s*\(/g)].map((m) => {
    const afterArgs = closeParen(CODE, m.index + m[0].length - 1);
    return {
      index: m.index + m[0].length,
      rest: CODE.slice(afterArgs, statementEnd(CODE, afterArgs)),
      line: BRIDGE.slice(0, m.index).split('\n').length,
    };
  });
}

/** The string literal that starts at `index` (spaces first), or null. */
function literalAt(index) {
  const m = BRIDGE.slice(index).match(/^\s*(['"`])([\w:|-]+)\1/);
  return m ? m[2] : null;
}

/** Every command name the frontend sends: `invoke('name', ...)`, and a
 *  literal passed to a helper whose first parameter it hands to `invoke`
 *  (obsTestCall). */
function invokedCommands() {
  const names = new Set();
  const forwarders = [];
  for (const call of invokeCalls()) {
    const name = literalAt(call.index);
    if (name) {
      names.add(name);
      continue;
    }
    const param = CODE.slice(call.index).match(/^\s*([\w$]+)/)?.[1];
    const fn = [...CODE.slice(0, call.index).matchAll(/function\s+([\w$]+)\s*\(\s*([\w$]+)/g)].at(-1);
    expect(fn && fn[2] === param, `invoke at line ${call.line} names its command with neither a literal nor its function's first parameter`).toBe(true);
    forwarders.push(fn[1]);
  }
  for (const fn of forwarders) {
    for (const m of CODE.matchAll(new RegExp(`(?<![.\\w$])${fn}\\s*\\(`, 'g'))) {
      const name = literalAt(m.index + m[0].length);
      if (name) names.add(name);
    }
  }
  return names;
}

/** The commands lib.rs hands to `tauri::generate_handler!`, by the name the
 *  frontend uses (the function's name, without its module path). */
function registeredCommands() {
  const list = LIB_RS.match(/generate_handler!\s*\[([\s\S]*?)\]/);
  expect(list, 'generate_handler! not found in lib.rs').not.toBeNull();
  return new Set(
    list[1]
      .replace(/\/\/.*$/gm, '')
      .split(',')
      .map((path) => path.trim().split('::').pop())
      .filter(Boolean),
  );
}

/** The command names the e2e harness answers by default (DEFAULT_HANDLERS). */
function defaultMockCommands() {
  const block = E2E_CORE_MOCK.match(/const DEFAULT_HANDLERS = \{([\s\S]*?)\n\};/);
  expect(block, 'DEFAULT_HANDLERS not found in the e2e tauri-core mock').not.toBeNull();
  return [...block[1].replace(/\/\/.*$/gm, '').matchAll(/^\s*([\w]+)\s*:/gm)].map((m) => m[1]);
}

describe('ipc_bridge.js', () => {
  it('gives every invoke(...) statement its .catch(', () => {
    const calls = invokeCalls();
    expect(calls.length).toBeGreaterThan(100);
    const bare = calls.filter((call) => !/\.\s*catch\s*\(/.test(call.rest)).map((call) => `line ${call.line}`);
    expect(bare).toEqual([]);
  });

  it('invokes only commands lib.rs registers', () => {
    const registered = registeredCommands();
    expect(registered.size).toBeGreaterThan(100);
    const invoked = invokedCommands();
    expect(invoked.size).toBeGreaterThan(100);
    expect([...invoked].filter((name) => !registered.has(name)).sort()).toEqual([]);
  });
});

describe('the e2e tauri-core mock', () => {
  it('answers by default only commands lib.rs registers', () => {
    const registered = registeredCommands();
    const mocked = defaultMockCommands();
    expect(mocked.length).toBeGreaterThan(0);
    expect(mocked.filter((name) => !registered.has(name)).sort()).toEqual([]);
  });
});

// The scanners above, on small sources whose answer is known, so a change to
// them that stops them seeing a missing .catch or a call fails here.
describe('the scanners themselves', () => {
  const restOf = (src) => {
    const code = codeOnly(src);
    const at = code.search(/invoke\s*\(/);
    const after = closeParen(code, code.indexOf('(', at));
    return code.slice(after, statementEnd(code, after));
  };

  it('see a .catch on a later line, and none past the statement', () => {
    expect(restOf("return invoke('a', { b })\n    .catch((e) => e);")).toMatch(/\.catch\(/);
    expect(restOf("q = q.then(() => invoke('a', { m })).catch(() => {});")).toMatch(/\.catch\(/);
    expect(restOf("{ return invoke('a') }\nfoo.catch(() => {});")).not.toMatch(/\.catch\(/);
    expect(restOf("return invoke('a');\nb.catch(() => {});")).not.toMatch(/\.catch\(/);
  });

  it('ignore a .catch or a semicolon inside strings and comments', () => {
    expect(restOf("return invoke('a', ';') // .catch(\n;")).not.toMatch(/\.catch\(/);
    expect(restOf("return invoke('a', `${x};`).catch(() => {});")).toMatch(/\.catch\(/);
  });
});
