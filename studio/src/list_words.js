// list_words.js
// Today's texts that name the queue, as the new look says them.
// Its Demos page is a list called Demos, with no "queue" on it (#1111), so a menu, a
// question or a toast there doesn't name one either. Pure functions of the texts.

/** What the queue is called on the page that has it, and in a window with a list of its own. */
export const LIST = 'list';
export const DEMOS_LIST = 'Demos list';

const swaps = (name) => [
  [/\bMaster Demo Queue\b/g, DEMOS_LIST],
  [/\bthe (whole |open )?queue\b/g, `the $1${name}`],
  [/\bThe queue\b/g, `The ${name}`],
  [/\b(from|in) Queue\b/g, '$1 List'],
  [/^Queue is\b/, `The ${name} is`],
];

// Put inside "queue" in what a text is given, a demo's name or path, so that no swap finds it.
const MARK = '\uE000';
const protect = (value) => {
  if (typeof value === 'string') return value.replace(/queue/gi, (word) => word[0] + MARK + word.slice(1));
  if (Array.isArray(value)) return value.map(protect);
  if (value && Object.getPrototypeOf(value) === Object.prototype) {
    return Object.fromEntries(Object.entries(value).map(([key, inner]) => [key, protect(inner)]));
  }
  return value;
};

/** `text` with the demo queue called `name`; the render queue ("Clear Queue") keeps its own. */
const asList = (text, name) => swaps(name).reduce((said, [from, to]) => said.replace(from, to), text).replaceAll(MARK, '');

/** Whether `key` names a line for the activity log, which stays as today's. */
const isLog = (key) => /log$/i.test(key);

/**
 * The new look's `instead` texts with, on top of them, every text of `areas` that names
 * the queue said again (instead_words.js puts them in the catalog). A text that a log line
 * takes in, such as a search's note, is said the look's way there too.
 * @param {object} instead  `{ AREA: { KEY: text } }`, a text being a string or a function
 * @param {object} areas  `{ AREA: { texts, name } }`: today's, and LIST or DEMOS_LIST
 */
export function withListWords(instead, areas) {
  const said = { ...instead };
  Object.entries(areas).forEach(([area, { texts, name }]) => {
    said[area] = { ...instead[area] };
    Object.entries({ ...texts, ...instead[area] }).forEach(([key, text]) => {
      if (isLog(key)) return;
      if (typeof text === 'function') {
        said[area][key] = (...args) => {
          const answer = text(...args.map(protect));
          return typeof answer === 'string' ? asList(answer, name) : answer;
        };
      } else if (typeof text === 'string' && asList(text, name) !== text) {
        said[area][key] = asList(text, name);
      }
    });
  });
  return said;
}
