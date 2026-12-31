import globals from 'globals';

// Three rules only, to start: dead code and names nothing defines (errors), and
// long parameter lists (a warning), the JS half of docs/coding_standards.md's
// checks (#1179). Add a rule with the PR that fixes what it finds, not before.
export default [
  {
    files: ['src/**/*.js'],
    languageOptions: {
      ecmaVersion: 'latest',
      sourceType: 'module',
      globals: globals.browser,
    },
    rules: {
      // A leading underscore marks a name taken only to be left out (a rest
      // destructure, a callback's first argument).
      'no-unused-vars': ['error', { argsIgnorePattern: '^_', varsIgnorePattern: '^_', caughtErrorsIgnorePattern: '^_', ignoreRestSiblings: true }],
      // A name left behind when its variable goes (a merge that keeps an
      // assignment to a removed one) throws only once that line runs.
      'no-undef': 'error',
      'max-params': ['warn', 5],
    },
  },
  {
    // The unit tests run in Node; the app's own code has only the window's names.
    files: ['src/**/*.test.js'],
    languageOptions: { globals: globals.node },
  },
];
