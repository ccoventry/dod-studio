// The commands the real backend answers, read from `src-tauri/src/lib.rs`, so
// the e2e IPC mock can refuse a handler for a command the app doesn't have
// (#2170): such a handler is never called in the built app, and a spec that
// stubs a renamed command would otherwise pass against a stale name.
// `src/ipc_bridge_calls.test.js` reads lib.rs through the same functions.

/** The commands lib.rs hands to `tauri::generate_handler!`, by the name the
 *  frontend uses (the function's name, without its module path). */
export function registeredCommands(libRs) {
  const list = libRs.match(/generate_handler!\s*\[([\s\S]*?)\]/);
  if (!list) throw new Error('generate_handler! not found in lib.rs');
  return new Set(
    list[1]
      .replace(/\/\/.*$/gm, '')
      .split(',')
      .map((path) => path.trim().split('::').pop())
      .filter(Boolean),
  );
}

/** The plugins lib.rs registers (`tauri_plugin_dialog` gives `dialog`), whose
 *  commands the frontend sends as `plugin:<name>|<command>`. */
export function registeredPlugins(libRs) {
  return new Set([...libRs.matchAll(/\.plugin\(\s*tauri_plugin_(\w+)::/g)].map((m) => m[1]));
}

/** The names among `handlerNames` that neither a registered command nor a
 *  registered plugin's command answers. */
export function unknownCommands(handlerNames, commands, plugins) {
  return handlerNames.filter((name) => {
    const plugin = /^plugin:(\w+)\|/.exec(name);
    return plugin ? !plugins.has(plugin[1]) : !commands.has(name);
  });
}
