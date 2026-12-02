// Screen saver: a big clock, the date, the weather and Venchik after N minutes without touches. The whole
// group moves to another place every minute, so nothing burns in.
import { $, h, pad2 } from './util.js';
import { createVenchik } from './venchik.js';
import { dateText } from './dates.js';

const MOVE_MS = 60000;

export function createSaver(weather, hooks) {
  const root = $('saver');
  let cfg = null, on = false, last = Date.now(), vk = null, timer = null, unsub = null, forced = false;
  let time, date, wx, group;

  function tick() {
    const n = new Date();
    time.textContent = pad2(n.getHours()) + ':' + pad2(n.getMinutes());
    date.textContent = dateText(n);
  }
  function move() {
    const x = Math.max(0, root.clientWidth - group.offsetWidth - 24), y = Math.max(0, root.clientHeight - group.offsetHeight - 24);
    const t = 'translate(' + Math.round(12 + Math.random() * x) + 'px,' + Math.round(12 + Math.random() * y) + 'px)';
    group.style.webkitTransform = t;
    group.style.transform = t;
  }

  function show() {
    if (on) return;
    on = true;
    root.innerHTML = '';
    group = h('div', 'sv-group');
    const left = h('div', 'sv-left');
    time = h('div', 'sv-time num');
    date = h('div', 'sv-date');
    wx = h('div', 'sv-wx');
    left.appendChild(time); left.appendChild(date);
    if (cfg.weather !== false) {
      left.appendChild(wx);
      unsub = weather.subscribe((w) => { wx.textContent = w ? w.temp + '°  ' + w.text : ''; });
    }
    if (cfg.venchik !== false) { vk = createVenchik(group); vk.size(Math.min(root.clientHeight || 360, window.innerHeight) * 0.42); }
    group.appendChild(left);
    root.appendChild(group);
    time.style.fontSize = Math.round(Math.min(window.innerWidth * 0.17, window.innerHeight * 0.34)) + 'px';
    root.className = 'on';
    tick(); move();
    let n = 0;
    timer = setInterval(() => { tick(); if (++n % (MOVE_MS / 5000) === 0) move(); }, 5000);
    hooks.changed(true);
    hooks.mood(vk);
  }

  function hide() {
    last = Date.now();
    forced = false;
    if (!on) return;
    on = false;
    clearInterval(timer);
    if (unsub) { unsub(); unsub = null; }
    vk = null;
    root.className = '';
    root.innerHTML = '';
    hooks.changed(false);
  }

  const touch = (e) => {
    // the camera band and question answer at once, even over the saver
    const t = e && e.target;
    if (t && t.closest && t.closest('#camband, #camask')) { hide(); return; }
    const was = on;
    hide();
    // the touch that wakes the panel must not press anything under it
    if (was && e) { e.preventDefault(); e.stopPropagation(); }
  };
  ['touchstart', 'mousedown'].forEach((n) => window.addEventListener(n, touch, { capture: true, passive: false }));
  window.addEventListener('keydown', () => hide());
  setInterval(() => {
    if (!cfg || on || hooks.blocked()) return;
    if (Date.now() - last >= cfg.afterMin * 60000) show();
  }, 5000);

  return {
    configure(c) {
      cfg = c && c.enabled !== false ? { afterMin: Math.max(1, +c.afterMin || 10), venchik: c.venchik, weather: c.weather } : null;
      if (!cfg && !forced) hide();
    },
    /** For previews and tests. */
    force() { cfg = cfg || { afterMin: 10 }; forced = true; show(); },
    wake: hide,
    on: () => on,
    venchik: () => vk,
  };
}
