// Errors of the page go to the agent's journal: the launcher has no console, and a phone on the wall cannot be
// debugged. Only the message and the place, at most one per minute and 20 per page life.
import { postJson } from './api.js';

const EVERY_MS = 60000;
const MAX = 20;
let sent = 0, last = 0, seen = {}, enabled = false;

export function enableReports(on) { enabled = !!on; }

/** where: part of the panel; e: an error or a text. */
export function report(where, e) {
  const msg = String(where) + ': ' + String((e && (e.stack || e.message)) || e).replace(/\s+/g, ' ').slice(0, 280);
  if (!enabled || seen[msg] || sent >= MAX || Date.now() - last < EVERY_MS) return;
  seen[msg] = true;
  sent++;
  last = Date.now();
  postJson('/api/v1/phone', { panelError: msg }).catch(() => {});
}

/** Runs one step of the panel; an error in it does not stop the others. */
export function safe(where, fn) {
  try { return fn(); } catch (e) { report(where, e); return undefined; }
}

if (typeof window !== 'undefined') {
  window.addEventListener('error', (ev) => report('page', (ev.error && ev.error.stack) || (ev.message + ' @' + ev.lineno + ':' + ev.colno)));
}
