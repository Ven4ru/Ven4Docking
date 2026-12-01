// call: which program uses the microphone, how long, the microphone switch and the output device.
// opts: {mic: true, output: true}. state.call: {active, apps: [{name, since}]}; state.audio as in the mixer.
import { h, forEach } from '../util.js';
import { frame, reason } from './common.js';
import { T } from '../i18n.js';
import { fmt } from '../timer-core.js';

export function render(el, opts, ctx) {
  const f = frame(el, 'call', T('Звонок'));
  const head = h('div', 'cl-head'), dot = h('i', 'dot'), name = h('div', 'cl-name'), time = h('div', 'cl-time num');
  head.appendChild(dot); head.appendChild(name); head.appendChild(time);
  const btns = h('div', 'cl-btns');
  const mic = h('div', 'cl-btn'), out = h('div', 'cl-btn');
  mic.setAttribute('role', 'button'); out.setAttribute('role', 'button');
  if (opts.mic !== false) btns.appendChild(mic);
  if (opts.output !== false) btns.appendChild(out);
  f.body.appendChild(head); f.body.appendChild(btns);
  let audio = null, call = null, skew = 0, hold = 0, muted = null;

  function showMic() {
    mic.textContent = muted == null ? T('Нет микрофона') : muted ? T('Микрофон выкл') : T('Микрофон вкл');
    mic.className = 'cl-btn' + (muted ? ' off' : '') + (muted == null ? ' none' : '');
  }
  mic.addEventListener('click', () => {
    if (muted == null) return;
    muted = !muted;
    hold = Date.now() + 2500;
    showMic();
    ctx.post('/api/v1/audio', { op: 'mic', muted }).catch(() => { hold = 0; });
  });
  out.addEventListener('click', () => {
    const list = (audio && audio.outputs) || [];
    if (list.length < 2) return;
    let i = 0;
    forEach(list, (o, k) => { if (audio.output && o.id === audio.output.id) i = k; });
    const next = list[(i + 1) % list.length];
    out.textContent = next.name;
    ctx.post('/api/v1/audio', { op: 'output', id: next.id }).catch(() => {});
  });
  function tick() {
    const a = call && call.active && call.apps && call.apps[0];
    time.textContent = a ? fmt(Math.max(0, Date.now() + skew - a.since * 1000)) : '';
  }
  const timer = setInterval(tick, 1000);

  return {
    update(s, errors) {
      const why = reason(s, errors, ['call']);
      f.error(why);
      if (why) return;
      call = s.call; audio = s.audio;
      skew = s.time * 1000 - Date.now();
      f.card.className = 'card blk blk-call' + (call.active ? ' live' : '');
      name.textContent = call.active ? call.apps.map((x) => x.name).join(', ') : T('Звонка нет');
      if (Date.now() > hold) muted = audio && audio.mic ? !!audio.mic.muted : null;
      showMic();
      out.textContent = audio && audio.output && audio.output.name ? audio.output.name : T('Нет устройства вывода');
      tick();
    },
    resize(w, hh) {
      name.style.fontSize = Math.round(Math.max(13, Math.min(hh * 0.16, w * 0.06))) + 'px';
      btns.className = 'cl-btns' + (w < 260 ? ' col' : '');
    },
    destroy() { clearInterval(timer); },
  };
}
