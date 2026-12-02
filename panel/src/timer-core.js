// Timer, pomodoro and stopwatch without a page: the state is plain data kept in localStorage.

export function fresh(mode, minutes, brk) {
  return { mode, work: Math.max(1, minutes) * 60000, brk: Math.max(1, brk) * 60000, phase: 'work', running: false, left: Math.max(1, minutes) * 60000, at: 0, done: 0 };
}

function span(s) { return s.mode === 'pomodoro' && s.phase === 'break' ? s.brk : s.work; }

/** Milliseconds to show: what is left, or what has passed on a stopwatch. */
export function shown(s, now) {
  if (s.mode === 'stopwatch') return (s.running ? now - s.at : 0) + (s.left || 0);
  return s.running ? Math.max(0, s.at + s.left - now) : s.left;
}

export function start(s, now) {
  if (s.running) return s;
  const r = Object.assign({}, s, { running: true, at: now });
  if (r.mode !== 'stopwatch' && r.left <= 0) r.left = span(r);
  return r;
}

export function pause(s, now) {
  return s.running ? Object.assign({}, s, { running: false, left: shown(s, now), at: 0 }) : s;
}

export function reset(s) {
  return Object.assign({}, s, { running: false, phase: 'work', at: 0, left: s.mode === 'stopwatch' ? 0 : s.work, done: 0 });
}

/** Changes the length of a stopped timer by `ms` (1 minute … 12 hours). */
export function adjust(s, ms) {
  if (s.running || s.mode !== 'timer') return s;
  const w = Math.max(60000, Math.min(12 * 3600000, s.work + ms));
  return Object.assign({}, s, { work: w, left: w });
}

/** {state, ended: null | 'work' | 'break'}: a pomodoro goes on with the next phase by itself. */
export function tick(s, now) {
  if (!s.running || s.mode === 'stopwatch' || shown(s, now) > 0) return { state: s, ended: null };
  const ended = s.phase;
  if (s.mode === 'pomodoro') {
    const phase = ended === 'work' ? 'break' : 'work';
    const n = Object.assign({}, s, { phase, at: now, done: s.done + (ended === 'work' ? 1 : 0) });
    n.left = span(n);
    return { state: n, ended };
  }
  return { state: Object.assign({}, s, { running: false, at: 0, left: s.work }), ended };
}

export function fmt(ms) {
  const t = Math.ceil(ms / 1000), hh = Math.floor(t / 3600), m = Math.floor((t % 3600) / 60), s = t % 60;
  const p = (n) => (n < 10 ? '0' : '') + n;
  return hh ? hh + ':' + p(m) + ':' + p(s) : p(m) + ':' + p(s);
}

/** A saved state is used only when it belongs to the same settings. */
export function restore(saved, mode, minutes, brk) {
  const f = fresh(mode, minutes, brk);
  if (!saved || saved.mode !== mode || typeof saved.left !== 'number' || typeof saved.at !== 'number') return f;
  if (mode === 'pomodoro' && (saved.work !== f.work || saved.brk !== f.brk)) return f;
  if (mode === 'timer' && saved.base !== f.work) return f;
  return Object.assign(f, { phase: saved.phase === 'break' ? 'break' : 'work', running: !!saved.running, left: saved.left, at: saved.at, done: saved.done | 0, work: saved.work || f.work });
}
