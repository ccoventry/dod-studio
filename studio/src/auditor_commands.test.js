import { describe, it, expect } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';

// An installed build refuses the commands that only the Demo Auditor's page calls
// (auditor_build.rs). This keeps that list equal to what the page really uses, so a
// new tool's commands are refused from its first PR, and a command another page
// starts to use is not.

const read = (path) => readFileSync(new URL(path, import.meta.url), 'utf8');
const FILES = readdirSync(new URL('.', import.meta.url)).filter((name) => name.endsWith('.js') && !name.endsWith('.test.js'));
const SOURCES = new Map(FILES.map((name) => [name, read(`./${name}`)]));

/** What a file imports from its neighbours: `[{ file, names }]`. */
const importsOf = (source) => [...source.matchAll(/^import\s+(?:\{([^}]*)\}\s+from\s+)?'\.\/([\w-]+\.js)'/gm)]
  .map(([, names = '', file]) => ({ file, names: names.split(',').map((n) => n.trim().split(/\s+as\s+/)[0]).filter(Boolean) }));

const usersOf = (file) => FILES.filter((name) => importsOf(SOURCES.get(name)).some((i) => i.file === file));

/** auditor_page.js's tools, and each file only those use. */
function auditorFiles() {
  const tools = importsOf(SOURCES.get('auditor_page.js')).map((i) => i.file)
    .filter((file) => importsOf(SOURCES.get(file)).some((i) => i.file === 'ipc_bridge.js') && file !== 'auditor_in_build.js');
  const files = new Set(tools);
  for (const file of files) {
    importsOf(SOURCES.get(file)).map((i) => i.file)
      .filter((used) => used !== 'ipc_bridge.js' && usersOf(used).every((user) => files.has(user)))
      .forEach((used) => files.add(used));
  }
  return files;
}

const bridgeNames = (file) => importsOf(SOURCES.get(file)).filter((i) => i.file === 'ipc_bridge.js').flatMap((i) => i.names);

/** The command a function of ipc_bridge.js calls. */
function commandOf(name) {
  const bridge = SOURCES.get('ipc_bridge.js');
  const start = bridge.indexOf(`export async function ${name}(`);
  const command = start < 0 ? null : bridge.slice(start).match(/\binvoke\(\s*["'](\w+)["']/)?.[1];
  expect(command, `the command of ${name}`).toBeTruthy();
  return command;
}

describe('the Demo Auditor’s commands', () => {
  it('that no other page calls are the ones an installed build refuses', () => {
    const inside = auditorFiles();
    // The files that hold a tool, and one that only a tool uses.
    expect([...inside]).toEqual(expect.arrayContaining(['auditor_pane.js', 'split_pane.js', 'repair_pane.js', 'p47_convert_pane.js', 'demo_rename_ui.js', 'audit_folders.js']));
    const elsewhere = new Set(FILES.filter((file) => !inside.has(file)).flatMap(bridgeNames));
    const only = new Set([...inside].flatMap(bridgeNames).filter((name) => !elsewhere.has(name)));

    const list = read('../src-tauri/src/auditor_build.rs').match(/PAGE_COMMANDS: &\[&str\] = &\[([\s\S]*?)\];/)[1];
    const refused = [...list.matchAll(/"(\w+)"/g)].map((m) => m[1]);
    expect([...only].map(commandOf).sort()).toEqual(refused.sort());
    // Repair and Split outside the Auditor stay in every build.
    expect(refused).not.toContain('repair_demo_cmd');
    expect(refused).not.toContain('split_demo_auto');
  });
});
