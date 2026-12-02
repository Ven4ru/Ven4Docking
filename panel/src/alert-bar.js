// What the alert bar shows for a state: the first alert nobody has acknowledged yet (bad first, as the agent sorts).
// `fresh` — it appeared since the last state (the screen flashes, a sound may play).
import { T } from './i18n.js';
import { alertText } from './alert-text.js';

export function alertBar(state, cfg, seen, guest) {
  const a = state && state.alerts;
  const items = (a && Array.isArray(a.items) ? a.items : []).filter((x) => x && !x.acked);
  const open = a && a.quiet || (cfg && cfg.enabled === false) ? [] : items;
  const next = {};
  open.forEach((x) => { next[x.id] = true; });
  if (!open.length) return { show: false, seen: next };
  const first = open[0];
  return {
    show: true, seen: next, id: first.id, level: first.level === 'bad' ? 'bad' : 'warn', more: open.length - 1,
    // a guest learns only that something needs attention
    text: guest ? T('Есть тревога') : alertText(first),
    fresh: open.some((x) => !(seen || {})[x.id]),
  };
}
