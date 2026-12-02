// Camera (1.3): the phone camera as the PC's webcam through the optional module of the launcher.
// One controller for the panel: start / stop through the agent and the bridge, the red frame and the
// «Идёт съёмка · Выключить» band over everything (the saver, the guest mode and the night do not hide
// them), the question «Включить камеру для ПК?» when the PC asks (state.camera.request, 15 s, no answer — no).
// The frame follows this phone's camera (DockAndroid.cameraState); in the demo — the demo state.
import { h } from './util.js';
import { T, TF } from './i18n.js';
import { parseJson, filming, askOf, startError, ASK_MS } from './camera-core.js';

const LOCAL_MS = 1000;   // the bridge is asked this often (a cheap call, no network)
const MODULE_MS = 5000;  // the module may be installed while the panel runs

function bridge(name) {
  return window.DockAndroid && typeof window.DockAndroid[name] === 'function' ? window.DockAndroid : null;
}

/** deps: {demo, post(path, body) → Promise, wake() (lifts the saver), hold(on) (no night dimming), changed()} */
export function createCamera(deps) {
  let local = null;       // last cameraState() of the bridge
  let agent = null;       // last state.camera of the agent
  let module = null, moduleAt = 0;
  let answered = {};
  let asking = null, askTimer = null, askTick = null;
  let lastOn = null;

  const frameEl = h('div', null);
  frameEl.id = 'camframe';
  const band = h('div', null);
  band.id = 'camband';
  const bandText = h('span', 'tx', T('Идёт съёмка'));
  const bandStop = h('span', 'stop', T('Выключить'));
  bandStop.setAttribute('role', 'button');
  band.appendChild(h('span', 'dot'));
  band.appendChild(bandText);
  band.appendChild(h('span', 'sep', '·'));
  band.appendChild(bandStop);
  const ask = h('div', null);
  ask.id = 'camask';
  document.body.appendChild(frameEl);
  document.body.appendChild(band);
  document.body.appendChild(ask);
  bandStop.addEventListener('click', () => api.stop());

  function hasBridge() { return !!bridge('cameraState') && !!bridge('cameraStart'); }

  function readLocal() {
    if (!hasBridge()) return null;
    try { return parseJson(window.DockAndroid.cameraState()); } catch (e) { return null; }
  }

  function readModule() {
    const now = Date.now();
    if (now - moduleAt < MODULE_MS && module) return module;
    moduleAt = now;
    const b = bridge('cameraModule');
    try { module = b ? parseJson(b.cameraModule()) : null; } catch (e) { module = null; }
    return module;
  }

  /** The frame and the band: this phone films (demo: the demo state says so). */
  function showFrame() {
    const on = filming(local) || (deps.demo && !!agent && agent.state === 'on');
    const text = local && local.state === 'starting' ? T('Включается…') : T('Идёт съёмка');
    if (bandText.textContent !== text) bandText.textContent = text;
    if (on === lastOn) return;
    lastOn = on;
    frameEl.className = on ? 'on' : '';
    band.className = on ? 'on' : '';
    deps.hold(on || !!asking);
  }

  function closeAsk() {
    clearTimeout(askTimer);
    clearInterval(askTick);
    asking = null;
    ask.className = '';
    ask.innerHTML = '';
    deps.hold(!!lastOn);
  }

  function openAsk(r) {
    asking = r;
    const shownAt = Date.now();
    ask.innerHTML = '';
    const box = h('div', 'box');
    box.appendChild(h('div', 'q', T('Включить камеру для ПК?')));
    const left = h('div', 'left num');
    box.appendChild(left);
    const row = h('div', 'row');
    const yes = h('span', 'yes', T('Да'));
    const no = h('span', 'no', T('Нет'));
    yes.setAttribute('role', 'button');
    no.setAttribute('role', 'button');
    row.appendChild(no);
    row.appendChild(yes);
    box.appendChild(row);
    ask.appendChild(box);
    ask.className = 'on';
    deps.wake();
    deps.hold(true);
    const tick = () => {
      const s = Math.max(0, Math.ceil((ASK_MS - (Date.now() - shownAt)) / 1000));
      left.textContent = TF('Без ответа камера не включится · {0} с', [s]);
    };
    tick();
    askTick = setInterval(tick, 1000);
    askTimer = setTimeout(() => { answered[r.id] = true; closeAsk(); }, ASK_MS);
    yes.addEventListener('click', () => {
      answered[r.id] = true;
      closeAsk();
      api.start(r.id);
    });
    no.addEventListener('click', () => {
      answered[r.id] = true;
      closeAsk();
      deps.post('/api/v1/camera/stop', {}).catch(() => {});
    });
  }

  function refreshLocal() {
    if (document.hidden) return;
    const next = readLocal();
    const changed = JSON.stringify(next) !== JSON.stringify(local);
    local = next;
    showFrame();
    if (changed) deps.changed();
  }
  if (!deps.demo) setInterval(refreshLocal, LOCAL_MS);

  const api = {
    hasBridge,
    module: readModule,
    local: () => local,
    agent: () => agent,
    /** A new state from the agent (or the demo): the question and, in the demo, the frame. */
    update(state) {
      agent = state ? state.camera || null : null;
      if (!deps.demo) local = readLocal();
      showFrame();
      const r = askOf(agent, answered, local);
      if (r && (!asking || asking.id !== r.id)) openAsk(r);
      else if (!r && asking) closeAsk();
    },
    /**
     * The person agreed (the held button or «Да»): POST /api/v1/camera/start, then the launcher.
     * Resolves to null (started) or the reason it did not.
     */
    start(requestId) {
      if (deps.demo) return Promise.resolve(null);
      if (!hasBridge()) return Promise.resolve(T('Только в лаунчере Ven4Docking'));
      return deps.post('/api/v1/camera/start', { request: requestId || null }).then((r) => {
        let ok;
        try { ok = !!(r && r.start) && window.DockAndroid.cameraStart(JSON.stringify(r)) === true; } catch (e) { ok = false; }
        refreshLocal();
        if (!ok) {
          deps.post('/api/v1/camera/stop', {}).catch(() => {});
          return T('Лаунчер не включил камеру');
        }
        return null;
      }, (e) => startError(e));
    },
    stop() {
      try { const b = bridge('cameraStop'); if (b) b.cameraStop(); } catch (e) { /* old launcher */ }
      if (!deps.demo) deps.post('/api/v1/camera/stop', {}).catch(() => {});
      setTimeout(refreshLocal, 300);
    },
  };
  return api;
}
