import { describe, it, expect } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { registeredCommands } from '../tests/e2e/mocks/registered_commands.js';
import { ASKED_COMMANDS, BACKGROUND_CANCELS, ENDS, FEATURE_CANCELS, NOT_ASKED_COMMANDS, WORK_KINDS } from './work_commands.js';
import { STRINGS } from './strings.js';

// The guard against the next kind of work nobody asks about: installing an
// update skipped the unsaved project (#2206), then a running Split or Repair.
// Every backend command is work Studio asks about before it ends, or is on the
// other list with the reason it needn't be. A new command on neither fails
// here, whichever way of ending Studio would have forgotten it.
const LIB_RS = readFileSync(new URL('../src-tauri/src/lib.rs', import.meta.url), 'utf8');
const registered = registeredCommands(LIB_RS);
const asked = Object.keys(ASKED_COMMANDS);
const notAsked = Object.values(NOT_ASKED_COMMANDS).flat();

describe('the list of work ending Studio asks about', () => {
  it('has every command lib.rs registers: a new one goes in ASKED_COMMANDS, or in NOT_ASKED_COMMANDS under its reason', () => {
    const listed = new Set([...asked, ...notAsked]);
    expect([...registered].filter((name) => !listed.has(name)).sort()).toEqual([]);
  });

  it('has each command once, and none that is gone', () => {
    const all = [...asked, ...notAsked];
    expect(all.filter((name, i) => all.indexOf(name) !== i)).toEqual([]);
    expect(all.filter((name) => !registered.has(name))).toEqual([]);
  });

  // A job long enough to have a Cancel is long enough to ask about.
  it('asks about whatever a cancel command stops, unless Studio started it by itself', () => {
    const cancels = [...registered].filter((name) => /^(cancel|stop)_|_cancel$/.test(name));
    expect(cancels.length).toBeGreaterThan(20);
    const stops = new Set(Object.values(ASKED_COMMANDS).map((work) => work.stop?.command).filter(Boolean));
    const known = new Set([...stops, ...BACKGROUND_CANCELS, ...FEATURE_CANCELS, 'stop_batch_after_clip']);
    expect(cancels.filter((name) => !known.has(name)).sort()).toEqual([]);
    expect([...stops].filter((name) => !registered.has(name))).toEqual([]);
  });

  it('gives every kind of work its words, and has no words without a kind', () => {
    expect(Object.keys(STRINGS.QUIT.WORK).sort()).toEqual(Object.keys(WORK_KINDS).sort());
    expect(Object.values(WORK_KINDS).filter((end) => !Object.values(ENDS).includes(end))).toEqual([]);
    expect(Object.values(ASKED_COMMANDS).filter(({ kind }) => !(kind in WORK_KINDS))).toEqual([]);
  });

  it('has no kind that nothing puts on the list', () => {
    const dir = new URL('./', import.meta.url);
    const source = readdirSync(dir)
      .filter((name) => name.endsWith('.js') && !name.endsWith('.test.js'))
      .map((name) => readFileSync(new URL(name, dir), 'utf8')).join('\n');
    const byCommand = new Set(Object.values(ASKED_COMMANDS).map(({ kind }) => kind));
    const byFeature = (kind) => new RegExp(`(holdWork|watchWork)\\([^;]*'${kind}'`).test(source);
    // Renders are read from the backend's render list (quit_question.js).
    expect(Object.keys(WORK_KINDS).filter((kind) => kind !== 'render' && !byCommand.has(kind) && !byFeature(kind))).toEqual([]);
  });
});

// The other half: a new way to end Studio has to go through the question too.
describe('the ways Studio ends', () => {
  const read = (dir, ext) => readdirSync(dir, { recursive: true })
    .map((name) => String(name).replaceAll('\\', '/'))
    .filter((name) => name.endsWith(ext) && !name.endsWith('.test.js') && !name.endsWith('_tests.rs'))
    .map((name) => ({ name, text: readFileSync(new URL(name, dir), 'utf8').replace(/^\s*\/\/.*$/gm, '') }));
  const using = (files, pattern) => files.filter(({ text }) => pattern.test(text)).map(({ name }) => name).sort();
  const js = read(new URL('./', import.meta.url), '.js');
  const rust = read(new URL('../src-tauri/src/', import.meta.url), '.rs');

  it('are the window close and the two update buttons, each behind its question', () => {
    expect(using(js, /\.destroy\(\)/)).toEqual(['close_guard.js']);
    // ipc_bridge.js holds the calls; updater_pane.test.js checks each waits for its question.
    expect(using(js, /\b(installUpdate|restartApp)\(/)).toEqual(['ipc_bridge.js', 'updater_pane.js']);
    expect(using(js, /location\.(reload|assign|replace)\(|location\.href\s*=/)).toEqual([]);
    // Tauri's own way for a page to end the app, which no question would see.
    expect(using(js, /@tauri-apps\/plugin-process/)).toEqual([]);
  });

  it('are ended by the backend only in the updater, and when Studio could not start', () => {
    expect(using(rust, /process::exit|\.restart\(\)|request_restart|\.exit\(|\.install\(bytes\)/)).toEqual(['lib.rs', 'updater_manager.rs']);
  });
});
