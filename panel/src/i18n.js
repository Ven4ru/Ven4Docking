// Panel language. Russian is the source: T('Память') returns the Russian text itself or its English
// counterpart from en.js. test/i18n.test.mjs checks that every T('…') has one.
import { EN } from './en.js';

let lang = 'ru';

export function setLang(l) {
  lang = l === 'en' ? 'en' : 'ru';
  if (typeof document !== 'undefined') document.documentElement.lang = lang;
}
export function isEn() { return lang === 'en'; }

export function T(s) { return lang === 'en' && Object.prototype.hasOwnProperty.call(EN, s) ? EN[s] : s; }

/** T with {0}, {1}… */
export function TF(s, args) {
  return T(s).replace(/\{(\d)\}/g, (m, i) => (args[+i] == null ? '' : String(args[+i])));
}
