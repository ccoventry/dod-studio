// commands_page_logic.js
// The Commands page's rules without the page (#1325): which commands a search
// finds, the value a command opens on, the console line it copies, and where
// that line can go. commands_page.js draws it.

import { COMMAND_GROUPS } from './commands_page_data.js';
import { tierNote } from './command_suggest.js';
import { STRINGS } from './strings.js';

const S = STRINGS.COMMANDS_PAGE;

/** Every command on the page, in order. */
export const PAGE_COMMANDS = COMMAND_GROUPS.flatMap((group) => group.commands);

/** The words for one command: `{ title, what, ... }`. */
export function textOf(command) {
  return S.COMMANDS[command.name];
}

/** The groups holding a command that has every word of `query` in its name,
 *  its title, its sentence or its group's title; all of them for an empty one. */
export function findCommands(query) {
  const words = String(query ?? '').toLowerCase().split(/\s+/).filter(Boolean);
  return COMMAND_GROUPS
    .map((group) => {
      const commands = group.commands.filter((command) => {
        const { title, what } = textOf(command);
        const text = `${command.name} ${title} ${what} ${S.GROUPS[group.key]}`.toLowerCase();
        return words.every((word) => text.includes(word));
      });
      return { key: group.key, commands };
    })
    .filter((group) => group.commands.length > 0);
}

/** What the page opens a command on: the value that changes something (not the
 *  default) and each slider's start. */
export function startState(command) {
  return {
    value: command.values?.find((v) => v !== command.def) ?? null,
    dialKey: command.dials?.[0].key ?? null,
    dialValues: Object.fromEntries((command.dials ?? []).map((d) => [d.key, d.start])),
  };
}

/** The slider `state` is on, or null for a command with none. */
export function currentDial(command, state) {
  return command.dials?.find((d) => d.key === state.dialKey) ?? null;
}

/** The console line for `state`, or null for a command with example lines only. */
export function copyLine(command, state) {
  const dial = currentDial(command, state);
  if (dial) return dial.line(state.dialValues[dial.key]);
  return state.value === null ? null : `${command.name} ${state.value}`;
}

/** Where the line can go: Studio refuses a few in its own command lists. */
export function whereToPaste(name) {
  const refused = tierNote(name, { scheduled: true })?.level === 'refused';
  return refused ? S.PASTE_CONSOLE_ONLY : S.PASTE_ANYWHERE;
}

/** The default as the page words it, or null for a command that has none. */
export function defaultText(command) {
  const own = textOf(command).defaultText;
  if (own) return own;
  if (command.def === null) return null;
  if (command.kind === 'onoff') return S.defaultOnOff(command.def);
  if (command.kind === 'pick') return S.defaultPick(command.def, textOf(command).values[command.values.indexOf(command.def)]);
  return command.def;
}
