// Fails on syntax newer than ES2015 (async/await, ?., ??, spread in objects, optional catch, **, …).
import { parse } from 'acorn';

export function checkEs2015(code, name) {
  try {
    parse(code, { ecmaVersion: 2015, sourceType: 'script' });
  } catch (e) {
    throw new Error(`${name}: not ES2015 (Chrome 51): ${e.message}`, { cause: e });
  }
}
