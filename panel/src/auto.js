// Automation «when → show a screen» (spec 1.2 §5). Rules come from the layout; the first one that holds
// wins. A rule can only show a screen.
import { hhmm } from './util.js';

/** Does a rule hold? env: {now: Date, running: {exe: true}, call, game: bool, alert: '' | 'warn' | 'bad'} */
export function holds(when, env) {
  if (!when) return false;
  switch (when.kind) {
    case 'process': return !!env.running[String(when.exe || '').trim().toLowerCase()];
    case 'call': return !!env.call;
    case 'game': return !!env.game;
    case 'alert': return when.level === 'bad' ? env.alert === 'bad' : !!env.alert;
    case 'time': {
      const from = hhmm(when.from), to = hhmm(when.to);
      if (from == null || to == null || from === to) return false;
      const m = env.now.getHours() * 60 + env.now.getMinutes();
      let day = env.now.getDay() || 7; // 1 — Monday … 7 — Sunday
      let inside = from < to ? m >= from && m < to : m >= from;
      if (from > to && m < to) { inside = true; day = day === 1 ? 7 : day - 1; } // after midnight the day is yesterday's
      return inside && (!when.days || !when.days.length || when.days.indexOf(day) >= 0);
    }
    default: return false;
  }
}

/** First enabled rule that holds, or null. */
export function firstRule(rules, env) {
  for (let i = 0; i < (rules || []).length; i++) if (rules[i].enabled !== false && holds(rules[i].when, env)) return rules[i];
  return null;
}

/**
 * Decides what to show. step(rule) → {show: screenId} | {back: true} | null:
 * a rule that has just begun shows its screen; when none is left — back to where the person was. A manual
 * page change (`manual()`) switches the current rule off until it begins again.
 */
export function createAuto() {
  let current = null, muted = {};
  return {
    step(rule, held) {
      // rules that ended may fire again
      Object.keys(muted).forEach((id) => { if (!held[id]) delete muted[id]; });
      const r = rule && !muted[rule.id] ? rule : null;
      if (r) {
        if (current === r.id) return null;
        current = r.id;
        return { show: r.screen };
      }
      if (current == null) return null;
      const wasMuted = !!muted[current];
      current = null;
      return wasMuted ? null : { back: true };
    },
    /** Switched off by the person until it ends. */
    isMuted: (id) => !!muted[id],
    manual() { if (current != null) muted[current] = true; },
    current() { return current; },
    reset() { current = null; muted = {}; },
  };
}

/** All rules that hold now: {id: true}. */
export function heldRules(rules, env) {
  const out = {};
  (rules || []).forEach((r) => { if (r.enabled !== false && holds(r.when, env)) out[r.id] = true; });
  return out;
}
