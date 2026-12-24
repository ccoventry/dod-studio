import { describe, it, expect } from 'vitest';
import { readFileSync } from 'node:fs';
import {
  registeredCommands as commandsIn,
  registeredPlugins,
  unknownCommands,
} from '../tests/e2e/mocks/registered_commands.js';

// Two guards on the bridge every backend call goes through (#2170;
// ipc_bridge_only.test.js keeps `invoke` inside it). Each `invoke(...)`
// carries its `.catch(` (CLAUDE.md, Tauri IPC), and each command it names is
// one the backend registers: a renamed command otherwise fails only in the
// built app, since the e2e mock answers an unknown command with `undefined`.

const read = (path) => readFileSync(new URL(path, import.meta.url), 'utf8');
const BRIDGE = read('./ipc_bridge.js');
const LIB_RS = read('../src-tauri/src/lib.rs');
const E2E_CORE_MOCK = read('../tests/e2e/mocks/tauri-core.js');
const registeredCommands = () => commandsIn(LIB_RS);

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

/** Where the expression that holds the call ending at `from` ends: a `;` or
 *  `,` at its own level, or the `]` or `}` that closes the bracket it sits in
 *  (a `.catch` past those belongs to another call, #2170). A `)` that closes
 *  an enclosing paren is climbed past, so `q.then(() => invoke(...)).catch(`
 *  still counts. */
function callEnd(code, from) {
  let depth = 0;
  for (let k = from; k < code.length; k++) {
    const c = code[k];
    if (c === '(' || c === '[' || c === '{') depth++;
    else if (c === ')') depth = Math.max(depth - 1, 0);
    else if (c === ']' || c === '}') {
      if (depth === 0) return k;
      depth--;
    } else if ((c === ';' || c === ',') && depth === 0) return k;
  }
  return code.length;
}

/** Every `invoke(` call in the bridge: where it starts, the rest of its
 *  expression after its own argument list, and the line, for the message. */
function invokeCalls() {
  return [...CODE.matchAll(/(?<![.\w$])invoke\s*\(/g)].map((m) => {
    const afterArgs = closeParen(CODE, m.index + m[0].length - 1);
    return {
      index: m.index + m[0].length,
      rest: CODE.slice(afterArgs, callEnd(CODE, afterArgs)),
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

/** The command names the e2e harness answers by default (DEFAULT_HANDLERS). */
function defaultMockCommands() {
  const block = E2E_CORE_MOCK.match(/const DEFAULT_HANDLERS = \{([\s\S]*?)\n\};/);
  expect(block, 'DEFAULT_HANDLERS not found in the e2e tauri-core mock').not.toBeNull();
  return [...block[1].replace(/\/\/.*$/gm, '').matchAll(/^\s*([\w]+)\s*:/gm)].map((m) => m[1]);
}

describe('ipc_bridge.js', () => {
  it('gives every invoke(...) call its own .catch(', () => {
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

  // The mock throws for these at run time, so a spec's own stale handler fails
  // its test (app-boot.spec.js shows it end to end).
  it('refuses a handler for a command or plugin lib.rs does not register', () => {
    const plugins = registeredPlugins(LIB_RS);
    expect([...plugins].sort()).toEqual(expect.arrayContaining(['dialog', 'opener']));
    const names = ['cache_demos', 'plugin:dialog|open', 'no_such_command', 'plugin:no_such_plugin|open'];
    expect(unknownCommands(names, registeredCommands(), plugins)).toEqual(['no_such_command', 'plugin:no_such_plugin|open']);
  });
});

// The scanners above, on small sources whose answer is known, so a change to
// them that stops them seeing a missing .catch or a call fails here.
describe('the scanners themselves', () => {
  const restOf = (src) => {
    const code = codeOnly(src);
    const at = code.search(/invoke\s*\(/);
    const after = closeParen(code, code.indexOf('(', at));
    return code.slice(after, callEnd(code, after));
  };

  it('see a .catch on a later line, and none past the statement', () => {
    expect(restOf("return invoke('a', { b })\n    .catch((e) => e);")).toMatch(/\.catch\(/);
    expect(restOf("q = q.then(() => invoke('a', { m })).catch(() => {});")).toMatch(/\.catch\(/);
    expect(restOf("{ return invoke('a') }\nfoo.catch(() => {});")).not.toMatch(/\.catch\(/);
    expect(restOf("return invoke('a');\nb.catch(() => {});")).not.toMatch(/\.catch\(/);
  });

  it('see no .catch that belongs to another call in the same statement', () => {
    expect(restOf("export const both = () => Promise.all([invoke('a', {}), invoke('a', {}).catch(() => null)]);")).not.toMatch(/\.catch\(/);
    expect(restOf("const p = invoke('a', {}), q = invoke('b').catch(() => null); return p;")).not.toMatch(/\.catch\(/);
    expect(restOf("export const api = {\n  a: () => invoke('a'),\n  b: () => invoke('b').catch(() => null),\n};")).not.toMatch(/\.catch\(/);
    expect(restOf("const p = wrap(invoke('a')), q = b.catch(() => null);")).not.toMatch(/\.catch\(/);
    expect(restOf("return [invoke('a')].concat(x).catch(() => null);")).not.toMatch(/\.catch\(/);
  });

  it('ignore a .catch or a semicolon inside strings and comments', () => {
    expect(restOf("return invoke('a', ';') // .catch(\n;")).not.toMatch(/\.catch\(/);
    expect(restOf("return invoke('a', `${x};`).catch(() => {});")).toMatch(/\.catch\(/);
  });
});
