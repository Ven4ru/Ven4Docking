// game: the current game and the time of the session, with CPU and GPU next to it.
// state.game: {active, name?, exe?, since?}
import { h, tempColor, loadColor } from '../util.js';
import { frame, reason } from './common.js';
import { T } from '../i18n.js';
import { fmt } from '../timer-core.js';

export function render(el) {
  const f = frame(el, 'game', T('Игра'));
  const name = h('div', 'gm-name'), time = h('div', 'gm-time num'), row = h('div', 'gm-row num');
  f.body.appendChild(name); f.body.appendChild(time); f.body.appendChild(row);
  let g = null, skew = 0;
  function tick() { time.textContent = g && g.active ? fmt(Math.max(0, Date.now() + skew - g.since * 1000)) : ''; }
  const timer = setInterval(tick, 1000);
  function part(label, load, temp) {
    const p = h('span', 'gm-part');
    p.appendChild(h('i', null, label));
    const b = h('b', null, load == null ? '–' : Math.round(load) + '%');
    b.style.color = loadColor(load);
    p.appendChild(b);
    if (temp != null) { const t = h('b', null, Math.round(temp) + '°'); t.style.color = tempColor(temp, 75, 88); p.appendChild(t); }
    row.appendChild(p);
  }
  return {
    update(s, errors) {
      const why = reason(s, errors, ['game']);
      f.error(why);
      if (why) return;
      g = s.game;
      skew = s.time * 1000 - Date.now();
      name.textContent = g.active ? g.name : T('Игра не запущена');
      f.card.className = 'card blk blk-game' + (g.active ? ' live' : '');
      row.innerHTML = '';
      if (s.cpu) part(T('ЦП'), s.cpu.load, s.cpu.temp);
      const c = (s.gpus || []).slice().sort((a, b) => (b.vramUsed || 0) - (a.vramUsed || 0))[0];
      if (c) part('GPU', c.load, c.temp);
      tick();
    },
    resize(w, hh) {
      name.style.fontSize = Math.round(Math.max(13, Math.min(hh * 0.16, w * 0.07))) + 'px';
      time.style.fontSize = Math.round(Math.max(16, Math.min(hh * 0.28, w * 0.16))) + 'px';
    },
    destroy() { clearInterval(timer); },
  };
}
