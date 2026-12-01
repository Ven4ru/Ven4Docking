// Does the lint really stop what Chrome 51 does not have? Each bad sample must be refused, each good one accepted.
import { ESLint } from 'eslint';
import stylelint from 'stylelint';
import { build } from 'esbuild';
import { checkEs2015 } from '../es2015.mjs';

const BAD_CSS = {
  'conic-gradient': 'a { background: conic-gradient(red, blue); }',
  'backdrop-filter': 'a { backdrop-filter: blur(2px); }',
  'min()': 'a { width: min(10px, 5%); }',
  'clamp()': 'a { width: clamp(1px, 2px, 3px); }',
  'flex gap': 'a { display: flex; gap: 8px; }',
  inset: 'a { inset: 0; }',
  'aspect-ratio': 'a { aspect-ratio: 1 / 1; }',
  ':is()': 'a:is(.b) { color: red; }',
  grid: 'a { display: grid; }',
};
const BAD_JS = {
  'Array.flat': 'export const a = [[1]].flat();',
  'Array.flatMap': 'export const a = [1].flatMap((x) => [x]);',
  'Object.entries': 'export const a = Object.entries({});',
  'Object.values': 'export const a = Object.values({});',
  padStart: "export const a = 'x'.padStart(2);",
  finally: 'export const a = Promise.resolve().finally(() => {});',
  globalThis: 'export const a = globalThis;',
  append: "export const a = document.body.append('x');",
  ResizeObserver: 'export const a = new ResizeObserver(() => {});',
  'Array.at': 'export const a = [1].at(-1);',
  structuredClone: 'export const a = structuredClone({});',
  replaceAll: "export const a = 'a'.replaceAll('a', 'b');",
};
// refused by the parser when esbuild leaves it as is
const BAD_SYNTAX = { 'optional chaining': 'var a = b?.c;', 'nullish': 'var a = b ?? c;', async: 'async function f() {}', spread: 'var a = { ...b };', 'object catch': 'try { f(); } catch { g(); }' };

let failed = 0;
function check(name, refused) {
  if (!refused) { failed++; console.error('NOT CAUGHT: ' + name); }
}

const es = new ESLint();
for (const [name, code] of Object.entries(BAD_JS)) {
  const r = await es.lintText(code + '\n', { filePath: 'src/selftest-sample.js' });
  check('js ' + name, r[0].errorCount > 0);
}
const ok = await es.lintText('export const a = [1, 2].map((x) => x + 1);\n', { filePath: 'src/selftest-sample.js' });
if (ok[0].errorCount) { failed++; console.error('good sample refused', ok[0].messages); }

for (const [name, code] of Object.entries(BAD_CSS)) {
  const r = await stylelint.lint({ code, codeFilename: 'src/selftest-sample.css' });
  check('css ' + name, r.errored);
}

for (const [name, code] of Object.entries(BAD_SYNTAX)) {
  let refused = false;
  try { checkEs2015(code, name); } catch { refused = true; }
  check('syntax ' + name, refused);
}
// and esbuild lowers the same syntax for chrome51 into something that parses
const low = await build({ stdin: { contents: 'async function f(b) { return { ...b, x: b?.c ?? 1 }; } window.f = f;' }, write: false, bundle: true, format: 'iife', target: 'chrome51', logLevel: 'silent' });
checkEs2015(low.outputFiles[0].text, 'esbuild output');

if (failed) process.exit(1);
console.log(`lint self-test: ${Object.keys(BAD_CSS).length + Object.keys(BAD_JS).length + Object.keys(BAD_SYNTAX).length} bad samples refused`);
