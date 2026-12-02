// camera (1.3): the phone camera as the PC's webcam. Holding the button for 1 s switches it on
// (POST /api/v1/camera/start → DockAndroid.cameraStart), a tap switches it off. Needs the camera
// module of the launcher; in the guest mode the button is hidden (the band «Идёт съёмка» stays).
// State: this phone's camera from the bridge, the PC's side from the `camera` key. opts: {}
import { h } from '../util.js';
import { frame, press } from './common.js';
import { T } from '../i18n.js';
import { blockView } from '../camera-core.js';

const HOLD_MS = 1000;
const MOVE_PX = 14;
const ICON = '<svg class="ic" viewBox="0 0 24 24"><path d="M4 6h11a2 2 0 0 1 2 2v2.5l4-3v9l-4-3V16a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2z"/></svg>'
  + '<svg class="ring" viewBox="0 0 40 40"><circle cx="20" cy="20" r="18"/></svg>';

export function render(el, opts, ctx) {
  const f = frame(el, 'camera', T('Камера'));
  const wrap = h('div', 'cm-wrap');
  const btn = h('div', 'cm-btn');
  btn.setAttribute('role', 'button');
  btn.insertAdjacentHTML('beforeend', ICON); // own constant icon, no foreign text
  const cap = h('div', 'cm-cap');
  wrap.appendChild(btn);
  wrap.appendChild(cap);
  f.body.appendChild(wrap);
  const cam = ctx.camera;
  let view = null, note = '', noteTimer = null, timer = null, sx = 0, sy = 0, busy = false, lastState = null;

  function say(text, ms) {
    note = text;
    clearTimeout(noteTimer);
    noteTimer = setTimeout(() => { note = ''; draw(); }, ms || 2500);
    draw();
  }

  function draw() {
    const s = lastState || {};
    view = blockView({
      demo: ctx.demo, bridge: cam.hasBridge(), module: cam.module(), local: cam.local(),
      agent: s.camera || null, err: s.errors && s.errors.camera, allowed: !ctx.layout || ctx.layout.camera !== null,
      guest: ctx.guest.on(),
    });
    f.card.className = 'card blk blk-camera ' + view.cls + (busy ? ' busy' : '');
    f.aux.textContent = view.aux;
    btn.style.display = view.button ? '' : 'none';
    btn.setAttribute('aria-label', view.button === 'stop' ? T('Выключить') : T('Включить камеру'));
    cap.textContent = note || (view.button === 'start' ? view.text + ' · ' + T('удерживайте 1 с') : view.button === 'stop' ? view.text + ' · ' + T('нажмите, чтобы выключить') : view.text);
  }

  function fire() {
    timer = null;
    busy = true;
    f.card.className += ' busy';
    cam.start(null).then((why) => {
      busy = false;
      if (why) say(why, 4000); else draw();
    });
  }

  function stopHold() {
    clearTimeout(timer);
    timer = null;
    f.card.className = f.card.className.replace(' holding', '');
  }

  press(btn, {
    start(x, y, e) {
      if (busy || !view || !view.button) return false;
      if (e && e.type === 'mousedown') e.preventDefault();
      sx = x; sy = y;
      if (view.button === 'stop') return true;
      f.card.className += ' holding';
      timer = setTimeout(() => { stopHold(); fire(); }, HOLD_MS);
      return true;
    },
    move(x, y) { if (timer && (Math.abs(x - sx) > MOVE_PX || Math.abs(y - sy) > MOVE_PX)) stopHold(); },
    end(cancelled) {
      if (view && view.button === 'stop' && !timer) { if (!cancelled) { cam.stop(); say(T('Выключаю…'), 1500); } return; }
      const early = !!timer;
      stopHold();
      if (early && !cancelled) say(T('Удерживайте 1 с'), 1500);
    },
  });
  btn.addEventListener('contextmenu', (e) => e.preventDefault());
  draw();

  return {
    update(state) { lastState = state; draw(); },
    resize(w, hh) {
      const d = Math.max(28, Math.round(Math.min(w * 0.5, hh * 0.5)));
      btn.style.width = btn.style.height = d + 'px';
      cap.style.display = hh < 70 ? 'none' : '';
    },
    destroy() { clearTimeout(timer); clearTimeout(noteTimer); },
  };
}
