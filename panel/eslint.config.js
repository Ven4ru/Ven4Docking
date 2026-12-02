// Panel JS must run on the stock Android 7 WebView (Chrome 51): eslint-plugin-compat checks
// browser APIs against package.json "browserslist"; syntax is lowered by esbuild --target=chrome51.
import js from '@eslint/js';
import compat from 'eslint-plugin-compat';
import globals from 'globals';

// Methods that appeared after Chrome 51: eslint-plugin-compat sees globals, not methods of values.
const LATE_METHODS = ['flat', 'flatMap', 'padStart', 'padEnd', 'finally', 'append', 'prepend', 'replaceWith', 'replaceChildren', 'before', 'after',
  'at', 'matchAll', 'replaceAll', 'trimStart', 'trimEnd', 'findLast', 'toSorted', 'toReversed', 'getAnimations', 'scrollTo', 'toggleAttribute'];
const LATE_STATICS = { Object: ['values', 'entries', 'fromEntries', 'hasOwn', 'getOwnPropertyDescriptors'], Promise: ['allSettled', 'any'], Array: ['fromAsync'] };

export default [
  js.configs.recommended,
  {
    files: ['src/**/*.js'],
    plugins: { compat },
    languageOptions: {
      ecmaVersion: 2022,
      sourceType: 'module',
      globals: { ...globals.browser },
    },
    settings: {
      // Promise, fetch and JSON exist in Chrome 51; nothing is polyfilled.
      polyfills: [],
    },
    rules: {
      'compat/compat': 'error',
      'no-unused-vars': ['error', { args: 'none', caughtErrors: 'none' }],
      'no-restricted-globals': ['error', 'globalThis', 'queueMicrotask', 'structuredClone', 'ResizeObserver', 'IntersectionObserver', 'AbortController', 'BigInt'],
      'no-restricted-properties': ['error'].concat(...Object.keys(LATE_STATICS).map((o) => LATE_STATICS[o].map((p) => ({ object: o, property: p, message: 'not in Chrome 51' })))),
      'no-restricted-syntax': ['error', { selector: 'CallExpression > MemberExpression.callee[property.name=/^(' + LATE_METHODS.join('|') + ')$/]', message: 'this method is not in Chrome 51' },
        'NewExpression[callee.name=/^(ResizeObserver|IntersectionObserver|AbortController)$/]'],
    },
  },
  {
    files: ['src/demo.js'],
    // shared with dev-server.mjs (Node) — keep it free of browser-only APIs
    languageOptions: { globals: { ...globals.browser, ...globals.node } },
  },
  {
    files: ['*.mjs', 'test/**/*.mjs'],
    languageOptions: {
      ecmaVersion: 2022,
      sourceType: 'module',
      globals: { ...globals.node },
    },
  },
];
