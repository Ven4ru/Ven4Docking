// timer: timer, pomodoro or stopwatch on the phone. opts: {mode: "timer|pomodoro|stopwatch", minutes: 25, break: 5}
import { h } from '../util.js';
import { frame, press } from './common.js';
import { T } from '../i18n.js';
import { fresh, restore, start, pause, reset, adjust, tick, shown, fmt } from '../timer-core.js';
import { beep } from '../sound.js';

const TITLE = { timer: 'Таймер', pomodoro: 'Помодоро', stopwatch: 'Секундомер' };
const HOLD_MS = 700;

function stored(key) {
  try { return JSON.parse(window.localStorage.getItem(key)); } catch (e) { return null; }
}

export function render(el, opts, ctx, id) {
  const mode = TITLE[opts.mode] ? opts.mode : 'timer';
  const minutes = Math.max(1, Math.min(720, opts.minutes | 0 || 25)), brk = Math.max(1, Math.min(120, opts.break | 0 || 5));
  const f = frame(el, 'timer', T(TITLE[mode]));
  const time = h('div', 'tm-time num'), row = h('div', 'tm-btns');
  const minus = h('div', 'tm-btn', '−'), go = h('div', 'tm-btn main'), plus = h('div', 'tm-btn', '+');
  [minus, go, plus].forEach((b) => b.setAttribute('role', 'button'));
  if (mode === 'timer') row.appendChild(minus);
  row.appendChild(go);
  if (mode === 'timer') row.appendChild(plus);
  f.body.appendChild(time); f.body.appendChild(row);
  const KEY = 'v4d.timer.' + (id || mode);
  let s = restore(stored(KEY), mode, minutes, brk);

  function save() {
    try { window.localStorage.setItem(KEY, JSON.stringify(Object.assign({ base: fresh(mode, minutes, brk).work }, s))); } catch (e) { /* until a reload */ }
  }
  function draw() {
    time.textContent = fmt(shown(s, Date.now()));
    go.textContent = s.running ? T('Пауза') : T('Старт');
    f.aux.textContent = mode === 'pomodoro' ? (s.phase === 'break' ? T('отдых') : T('работа')) + (s.done ? ' · ' + s.done : '') : '';
    f.card.className = 'card blk blk-timer' + (s.running ? ' run' : '') + (s.phase === 'break' ? ' rest' : '');
  }
  function step() {
    const r = tick(s, Date.now());
    s = r.state;
    if (r.ended) {
      save();
      ctx.flash(r.ended === 'work' ? 'ok' : 'acc');
      beep(3, r.ended === 'work' ? 880 : 660);
    }
    draw();
  }
  // tap — start / pause, hold — reset
  let timer = null, held = false;
  press(go, {
    start() { held = false; timer = setTimeout(() => { held = true; s = reset(s); save(); draw(); }, HOLD_MS); },
    end(cancelled) {
      clearTimeout(timer);
      if (cancelled || held) return;
      s = s.running ? pause(s, Date.now()) : start(s, Date.now());
      save(); draw();
    },
  });
  minus.addEventListener('click', () => { s = adjust(s, s.work > 10 * 60000 ? -300000 : -60000); save(); draw(); });
  plus.addEventListener('click', () => { s = adjust(s, s.work >= 10 * 60000 ? 300000 : 60000); save(); draw(); });
  step();
  const t = setInterval(step, 500);

  return {
    update() {},
    resize(w, hh) { time.style.fontSize = Math.round(Math.max(18, Math.min(hh * 0.34, w * 0.24))) + 'px'; },
    destroy() { clearInterval(t); clearTimeout(timer); },
  };
}
