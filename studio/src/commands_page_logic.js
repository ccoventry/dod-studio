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

/** What the search looks in: the command's name, words, notes, default and example lines,
 *  its sliders' names, lines and captions, its group and where it works. */
function searchText(command, groupKey) {
  const { title, what, note = '', defaultText: own = '', values = [], lines = [], dials = {}, caption = {} } = textOf(command);
  const sliders = (command.dials ?? []).flatMap((d) => [dials[d.key].name, caption[d.key](d.start), d.line(d.start)]);
  return [
    command.name, title, what, note, own, S.GROUPS[groupKey], S.WORKS[command.works] ?? '',
    ...values, ...lines, ...(command.lines ?? []), ...sliders,
  ].join(' ').toLowerCase();
}

/** The words to look for. In a pasted console line (one with a command's name)
 *  the numbers don't count, so any number finds its command. */
function searchWords(query) {
  const words = String(query ?? '').toLowerCase().split(/\s+/).filter(Boolean);
  const isName = (word) => word.startsWith('ds_') || PAGE_COMMANDS.some((c) => c.name === word);
  return words.some(isName) ? words.filter((word) => !/^"?-?[\d.]+[";]*$/.test(word)) : words;
}

/** The groups holding a command with every word of `query`; all of them for an
 *  empty one. */
export function findCommands(query) {
  const words = searchWords(query);
  return COMMAND_GROUPS
    .map((group) => {
      const commands = group.commands.filter((command) => {
        const text = searchText(command, group.key);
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

/** The settings Initial Commands don't decide: Studio sets the first itself
 *  after them, and the others are read before they run. */
const NOT_BY_INITIAL_COMMANDS = ['ds_spec_lock', 'ds_view_fix_dark_sprites', 'ds_map_run_cfgs', 'ds_map_fix_dark_first_load'];

/** Where the line can go (Studio refuses a few in its own command lists) and,
 *  for a setting, which line wins. */
export function whereToPaste({ name, kind, def }) {
  const refused = (scheduled) => tierNote(name, { scheduled })?.level === 'refused';
  if (refused(false)) return S.PASTE_CONSOLE_ONLY;
  const where = refused(true) ? S.PASTE_NOT_SCHEDULED : S.PASTE_ANYWHERE;
  const action = kind === 'lines' && def === null;
  return action || NOT_BY_INITIAL_COMMANDS.includes(name) ? where : `${where} ${S.PASTE_ORDER}`;
}

/** The default as the page words it, or null for a command that has none. A
 *  command with no one default has its slider's: where the game has it. */
export function defaultText(command, state = startState(command)) {
  const own = textOf(command).defaultText;
  if (own) return own;
  const dial = currentDial(command, state);
  if (command.def === null && dial) {
    const words = textOf(command).dials[dial.key];
    return words.stock ?? words.value(dial.stock);
  }
  if (command.def === null) return null;
  if (command.kind === 'onoff') return S.defaultOnOff(command.def);
  if (command.kind === 'pick') return S.defaultPick(command.def, textOf(command).values[command.values.indexOf(command.def)]);
  return command.def;
}

/** The values the slider's setting takes, as the page words them. */
export function rangeText(command, dial) {
  const [min, max] = dial.limits ?? [dial.min, dial.max];
  return textOf(command).dials[dial.key].range ?? S.range(min, max);
}
