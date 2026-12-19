// Ven4Docking panel: builds screens from the phone's layout (/api/v1/layout), polls only the data
// its blocks need (/api/v1/state?blocks=…), rebuilds without a reload when layout.version changes.
// Screens with forApp (program screens) stay out of the swipe: a plate at the bottom opens one while
// its program is in state.running, «Назад» or a swipe down returns to the screen it was opened from.
// ?demo=1 — fake data, no network (editor preview without an agent).
import { $, h, clamp, forEach } from './util.js';
import { getJson, postJson } from './api.js';
import { demoLayout, demoState } from './demo.js';
import { BLOCKS, reqOf } from './blocks/index.js';
import { press } from './blocks/common.js';
import { setupScreen, placeCell, fitBlock, useGrid } from './layout.js';
import { createPager } from './pager.js';
import { createNight } from './night.js';
import { createWeather } from './weather.js';
import { T, TF, setLang } from './i18n.js';
import { createAges } from './age.js';
import { createAuto, firstRule, heldRules } from './auto.js';
import { createGuest } from './guest.js';
import { createSaver } from './saver.js';
import { createCovers } from './cover.js';
import { createVenchik } from './venchik.js';
import { accentOn } from './color.js';
import { moodOf } from './mood.js';
import { ago } from './util.js';
import { beep } from './sound.js';
import { report, safe, enableReports } from './report.js';
import { alertBar } from './alert-bar.js';
import { createCamera } from './camera.js';
import { createMonitor } from './monitor.js';

const POLL_MS = 1500;          // agent treats a panel as active while it polls within 10 s
const OFFLINE_RETRY_MS = 5000; // spec §11: retry every 5 s while the PC is away
const LAYOUT_CHECK_MS = 15000;
const FAILS_TO_OFFLINE = 3;
const MAX_APP_SCREENS = 5;
const SWIPE_DOWN_PX = 70;
const SAVER_POLL_MS = 5000;    // under the saver only alerts and automation are asked for
const TICK_MS = 5000;          // ages, time rules, the sleeping Venchik
const ALERT_WAKE_MS = 5000;    // an alert lifts the night dimming for this long
/** Themes and their background (for the accent of a cover). */
const THEMES = { dark: '#0b0d12', teal: '#0a0a14', green: '#0a1628', light: '#f0f0f0', terminal: '#020503', neon: '#0d0718', paper: '#efe6d3' };
/** Request name → key in the state when they differ. */
const STATE_KEY = { gpu: 'gpus', mixer: 'audio', keys: 'audio' };

const params = new URLSearchParams(location.search);
const demo = params.get('demo') === '1';

const track = $('track');
const appLayer = $('appscr');
const appBar = $('appbar');
const pager = createPager($('pager'), track, $('dots'));
const night = createNight($('shift'));
const weather = createWeather(demo);

let layout = null;
let blocks = [];      // {type, req, inst, cell, card}
let reqKeys = [];
let lastState = null;
let fails = 0;
let offline = false;
let authFailed = false;
let pollTimer = null;
let appScreens = [];  // {sc, page} — screens with forApp, outside the pager
let screenMap = [];   // index in layout.screens → {page: i} | {app: i} | null
let appOpen = -1;     // open program screen, -1: none
let running = {};     // lower-case exe names from state.running
let sig = {};         // fingerprints of the keys the panel has (answers carry only changed keys)
let layoutText = '';
let alertSeen = {};   // raised alert ids that already flashed
let returnTo = null;  // screen to come back to when automation lets go

const ages = createAges();
const auto = createAuto();
const guest = createGuest();
const covers = createCovers();
const offVenchik = createVenchik($('offVk'));
offVenchik.set('sleep'); // loaded while the PC still answers

const ctx = {
  demo,
  layout: null,
  weather,
  night,
  post(path, body) { return demo ? Promise.resolve({ ok: true }) : postJson(path, body); },
  covers,
  guest,
  mood,
  flash,
  ack(id) {
    const a = lastState && lastState.alerts;
    if (a) { a.items.forEach((x) => { if (x.id === id) x.acked = true; }); updateAll(lastState, { alerts: true }); }
    ctx.post('/api/v1/alert', { op: 'ack', id }).catch(() => {});
  },
  setGuest(v) {
    guest.set(v);
    if (v) covers.clear();
    const l = layout, page = pager.page();
    if (l) { build(l); pager.go(page, false); }
  },
};

const saver = createSaver(weather, {
  changed() { if (!demo) poll(); },
  mood(v) { if (v) v.set(mood()); },
  blocked: () => offline || authFailed || !layout,
});

// 1.3: the camera module — the frame and the band over everything, the question of the PC
const camera = createCamera({
  demo,
  post: (path, body) => ctx.post(path, body),
  wake: () => saver.wake(),
  hold: (v) => night.hold(v),
  changed() { blocks.forEach((b) => { if (b.type === 'camera') safe('block camera', () => b.inst.update(lastState || {})); }); },
});
ctx.camera = camera;

// 1.4: «Стать монитором» — the phone as the PC's second screen over USB
const monitor = createMonitor({ demo, post: (path, body) => ctx.post(path, body) });

// ---------- building ----------

function destroyAll() {
  blocks.forEach((b) => { try { if (b.inst && b.inst.destroy) b.inst.destroy(); } catch (e) { /* ignore */ } });
  blocks = [];
}

function errorCard(cell, text) {
  const c = h('div', 'card blk has-err');
  const e = h('div', 'err', text);
  c.appendChild(e);
  cell.appendChild(c);
}

function hiddenCard() {
  const c = h('div', 'card blk blk-hidden');
  c.appendChild(h('div', 'lock', T('Скрыто')));
  return c;
}

/** One screen: a page with its blocks inside parent; the state keys its blocks need go into req. */
function buildScreen(sc, parent, cls, cols, rows, req) {
  const page = h('div', cls);
  const box = h('div', 'box');
  page.appendChild(box);
  parent.appendChild(page);
  setupScreen(box, cols, rows);
  if (!sc.blocks || !sc.blocks.length) {
    box.appendChild(h('div', 'empty-screen', T('Пустой экран — добавьте блоки в Ven4Docking на ПК')));
  }
  (sc.blocks || []).forEach((b) => {
    const pos = fitBlock(b, cols, rows);
    if (!pos) return;
    const cell = h('div', 'cell');
    placeCell(cell, pos, cols, rows);
    box.appendChild(cell);
    const def = BLOCKS[b.type];
    if (!def) { errorCard(cell, T('Неизвестный блок «') + b.type + T('» — обновите лаунчер')); return; }
    if (guest.hides(b.type)) { cell.appendChild(hiddenCard()); return; }
    try {
      const keys = reqOf(def, b.opts, layout);
      const inst = def.mod.render(cell, b.opts || {}, ctx, b.id);
      const old = h('div', 'stale-badge num');
      if (cell.firstChild) cell.firstChild.appendChild(old);
      blocks.push({ type: b.type, keys: keys.map((k) => STATE_KEY[k] || k), live: !!def.live, weather: !!def.weather, inst, cell, box, cols, rows, old, err: '' });
      keys.forEach((k) => { req[k] = true; });
    } catch (e) {
      cell.innerHTML = '';
      errorCard(cell, T('Ошибка блока: ') + (e && e.message));
    }
  });
  return page;
}

function build(l) {
  const keepPage = layout ? pager.page() : 0;
  const keepApp = appOpen >= 0 && appScreens[appOpen] ? appScreens[appOpen].sc.id : null;
  destroyAll();
  layout = l;
  ctx.layout = l;
  setLang(params.get('lang') || l.language);
  guest.configure(l.guestHide);
  track.innerHTML = '';
  appLayer.innerHTML = '';
  $('offWake').textContent = T('Включить ПК');
  document.body.className = (THEMES[l.theme] ? 'theme-' + l.theme : '') + (useGrid() ? ' grid' : ' nogrid') + (document.hidden ? ' paused' : '');
  setAccent(null);
  const cols = clamp((l.grid && l.grid.cols) | 0 || 8, 1, 24);
  const rows = clamp((l.grid && l.grid.rows) | 0 || 4, 1, 24);
  const screens = [];
  appScreens = [];
  screenMap = [];
  (l.screens || []).slice(0, 10).forEach((sc) => {
    if (sc && sc.forApp && appScreens.length < MAX_APP_SCREENS) {
      screenMap.push({ app: appScreens.length });
      appScreens.push({ sc, page: null });
    } else if (sc && !sc.forApp) {
      screenMap.push({ page: screens.length });
      screens.push(sc);
    } else {
      screenMap.push(null);
    }
  });
  if (!screens.length) screens.push({ id: 'empty', name: '', blocks: [] });
  const req = {};

  screens.forEach((sc) => buildScreen(sc, track, 'page', cols, rows, req));
  appScreens.forEach((a) => { a.page = buildScreen(a.sc, appLayer, 'page app-page', cols, rows, req); });
  // the alert bar is for every panel; automation needs the data of its conditions
  if (!l.alerts || l.alerts.enabled !== false) req.alerts = true;
  // the camera is allowed for this phone (layout.camera): the PC may ask to switch it on from any screen
  if (l.camera) req.camera = true;
  (l.auto || []).forEach((r) => {
    const k = { process: 'running', call: 'call', game: 'game', alert: 'alerts' }[r.enabled !== false && r.when && r.when.kind];
    if (k) req[k] = true;
  });
  if (appScreens.length) {
    const back = h('div', 'app-back', T('‹ Назад'));
    back.setAttribute('role', 'button');
    back.addEventListener('click', () => { manualMove(); closeApp(); });
    appLayer.appendChild(back);
    req.running = true;
  }

  reqKeys = Object.keys(req);
  sig = {};
  pager.setCount(screens.length, Math.min(keepPage, screens.length - 1));
  let reopen = -1;
  appScreens.forEach((a, i) => { if (a.sc.id === keepApp) reopen = i; });
  if (reopen >= 0) openApp(reopen); else closeApp();
  passWake(l);
  // demo (editor preview): never dim or shift — the preview must stay readable at night
  night.configure(demo ? Object.assign({}, l, { night: null, dimWhenPcOffline: false, burnInShift: false }) : l);
  weather.configure(l.weather);
  saver.configure(demo ? null : l.saver);
  resizeAll();
}

/** Pins the panel to the real viewport (documentElement client size), re-run on every resize. */
function fitViewport() {
  const de = document.documentElement;
  const st = $('shift').style;
  st.width = de.clientWidth + 'px';
  st.height = de.clientHeight + 'px';
}

function resizeAll() {
  fitViewport();
  blocks.forEach((b) => {
    // base font from the grid cell size, so text scales with the phone screen
    const unit = Math.min(b.box.clientWidth / b.cols, b.box.clientHeight / b.rows);
    b.cell.style.fontSize = clamp(Math.round(unit * 0.13), 10, 18) + 'px';
    if (!b.inst.resize) return;
    const card = b.cell.firstChild;
    try { b.inst.resize(card.clientWidth, card.clientHeight); } catch (e) { /* keep going */ }
  });
  if (lastState) updateAll(lastState, null);
}

let resizeTimer = null;
function onViewportChange() {
  clearTimeout(resizeTimer);
  resizeTimer = setTimeout(() => { resizeAll(); pager.go(pager.page(), false); }, 150);
}
window.addEventListener('resize', onViewportChange);
window.addEventListener('orientationchange', onViewportChange);

/** Redraws the blocks whose keys changed ({key: true}); null — all of them. */
function updateAll(state, changed) {
  lastState = state;
  setRunning(state.running);
  const errors = state.errors || {};
  // the mood depends on alerts, calls and music: its block follows every answer (a cheap update)
  blocks.forEach((b) => {
    const err = b.keys.map((k) => errors[k] || '').join('|');
    if (changed && !b.live && err === b.err && !b.keys.some((k) => changed[k])) return;
    b.err = err;
    try { b.inst.update(state, errors); } catch (e) {
      report('block ' + b.type, e);
      const card = b.cell.firstChild;
      if (card && card.className.indexOf('has-err') < 0) card.className += ' has-err';
      const err = card && card.querySelector('.err');
      if (err) err.textContent = T('Ошибка блока: ') + (e && e.message);
    }
  });
}

// ---------- age of the data ----------

function showAges() {
  if (saver.on()) return;
  const now = Date.now();
  blocks.forEach((b) => {
    let worst = null;
    b.keys.forEach((k) => {
      const a = demo ? null : ages.stale(k, now);
      if (a != null && (worst == null || a > worst)) worst = a;
    });
    if (b.weather && weather.loadedAt()) {
      const a = (now - weather.loadedAt()) / 1000;
      if (a > 2700 && (worst == null || a > worst)) worst = a;
    }
    const text = worst == null ? '' : TF('данные {0} назад', [ago(worst)]);
    if (b.old.textContent !== text) b.old.textContent = text;
    const cls = worst == null ? 'cell' : 'cell stale';
    if (b.cell.className !== cls) b.cell.className = cls;
  });
}

// ---------- alerts ----------

function alertItems() { return (lastState && lastState.alerts && lastState.alerts.items) || []; }
function isQuiet() { return !!(lastState && lastState.alerts && lastState.alerts.quiet); }

let flashTimer = null;
/** The frame of the screen blinks three times. kind: hot | ok | acc */
function flash(kind) {
  const f = $('flash');
  f.className = '';
  f.getBoundingClientRect();
  f.className = 'on ' + (kind || 'hot');
  clearTimeout(flashTimer);
  flashTimer = setTimeout(() => { f.className = ''; }, 2600);
}

function showAlerts() {
  const cfg = (layout && layout.alerts) || {};
  const v = alertBar(lastState, cfg, alertSeen, guest.on());
  alertSeen = v.seen;
  const bar = $('alertbar');
  if (!v.show) { bar.className = ''; return; }
  bar.innerHTML = '';
  bar.className = 'on ' + v.level;
  bar.appendChild(h('span', 'tx', v.text));
  if (v.more) bar.appendChild(h('span', 'more num', '+' + v.more));
  const ok = h('span', 'ok', T('Понял'));
  ok.setAttribute('role', 'button');
  ok.addEventListener('click', () => ctx.ack(v.id));
  bar.appendChild(ok);
  if (v.fresh) {
    saver.wake();
    night.flash(ALERT_WAKE_MS);
    if (cfg.flash !== false) flash('hot');
    if (cfg.sound) beep(2, 740);
  }
}

// ---------- Venchik's mood ----------

function mood() {
  const s = lastState || {};
  return moodOf({
    items: alertItems(), quiet: isQuiet(), offline, night: night.isNight(),
    call: !!(s.call && s.call.active), playing: !!(s.media && s.media.playing),
  });
}

function showMood() {
  const v = saver.venchik();
  if (v) v.set(mood());
}

// ---------- accent of the cover ----------

function setAccent(state) {
  const st = document.body.style;
  const c = state && layout && layout.accentFromCover && !guest.on() && state.media && state.media.playing && state.media.cover;
  const a = c && c.accent ? accentOn(c.accent, THEMES[layout.theme] || THEMES.dark) : null;
  if (a) { st.setProperty('--acc', a.acc); st.setProperty('--on-acc', a.on); } else { st.removeProperty('--acc'); st.removeProperty('--on-acc'); }
}

// ---------- automation ----------

let autoMove = false;

function currentScreen() {
  if (appOpen >= 0) return { app: appOpen };
  return { page: pager.page() };
}

function goScreen(m) {
  autoMove = true;
  if (m && m.app != null) openApp(m.app);
  else if (m) { closeApp(); pager.go(m.page); }
  autoMove = false;
}

function runAuto() {
  if (!layout || !layout.auto || !layout.auto.length || !lastState) return;
  const s = lastState;
  const env = {
    now: new Date(), running, call: s.call && s.call.active, game: s.game && s.game.active,
    alert: alertItems().some((a) => !a.acked && a.level === 'bad') ? 'bad' : alertItems().some((a) => !a.acked) ? 'warn' : '',
  };
  const held = heldRules(layout.auto, env);
  const rules = layout.auto.filter((r) => !auto.isMuted(r.id) || !held[r.id]);
  const act = auto.step(firstRule(rules, env), held);
  if (!act) return;
  if (act.show) {
    let m = null;
    (layout.screens || []).slice(0, 10).forEach((sc, i) => { if (sc && sc.id === act.show) m = screenMap[i]; });
    if (!m) return;
    if (!returnTo) returnTo = currentScreen();
    saver.wake();
    goScreen(m);
  } else if (returnTo) {
    goScreen(returnTo);
    returnTo = null;
  }
}

/** The person changed the screen: the rule that holds it lets go until it begins again. */
function manualMove() {
  if (autoMove) return;
  if (auto.current() != null) { auto.manual(); returnTo = null; }
}
pager.onManual(manualMove);

function everyTick() {
  safe('ages', showAges);
  if (document.hidden) return;
  safe('auto', runAuto);
  safe('mood', showMood);
  blocks.forEach((b) => { if (b.type === 'venchik') safe('block venchik', () => b.inst.update()); });
}
setInterval(everyTick, TICK_MS);

// ---------- program screens ----------

function openApp(i) {
  if (!appScreens[i]) return;
  appOpen = i;
  appScreens.forEach((a, k) => { a.page.className = 'page app-page' + (k === i ? ' on' : ''); });
  appLayer.className = 'on';
  $('dots').style.visibility = 'hidden';
  renderBar();
}

function closeApp() {
  appOpen = -1;
  appLayer.className = '';
  $('dots').style.visibility = '';
  renderBar();
}

function setRunning(list) {
  const next = {};
  (Array.isArray(list) ? list : []).forEach((n) => { next[String(n).toLowerCase()] = true; });
  if (Object.keys(next).sort().join('|') === Object.keys(running).sort().join('|')) return;
  running = next;
  renderBar();
}

/** Plates "<screen> · открыть" for the program screens whose program is running. */
function renderBar() {
  appBar.innerHTML = '';
  if (appOpen < 0) {
    appScreens.forEach((a, i) => {
      if (!running[String(a.sc.forApp).toLowerCase()]) return;
      const p = h('div', 'plate');
      p.setAttribute('role', 'button');
      p.appendChild(h('b', null, a.sc.name || a.sc.forApp));
      p.appendChild(document.createTextNode(T(' · открыть')));
      p.addEventListener('click', () => { manualMove(); openApp(i); });
      appBar.appendChild(p);
    });
  }
  appBar.className = appBar.children.length ? 'on' : '';
}

// a swipe down on a program screen goes back (not from a slider, a swipeable list or a scrolled list)
(function swipeDown() {
  let sx = 0, sy = 0, armed = false;
  press(appLayer, {
    start(x, y, e) {
      const t = e && e.target;
      if (t && t.closest && t.closest('.nodrag')) return false;
      for (let n = t; n && n !== appLayer; n = n.parentNode) if (n.scrollTop > 0) return false;
      sx = x; sy = y; armed = true;
      return true;
    },
    move(x, y) {
      if (armed && y - sy > SWIPE_DOWN_PX && y - sy > Math.abs(x - sx) * 1.5) { armed = false; manualMove(); closeApp(); }
    },
    end() { armed = false; },
  });
}());
window.addEventListener('keydown', (e) => { if (e.keyCode === 27 && appOpen >= 0) closeApp(); });

// ---------- wake on LAN (the launcher sends the magic packet) ----------

function bridge(name) {
  return window.DockAndroid && typeof window.DockAndroid[name] === 'function' ? window.DockAndroid : null;
}

/** Hands the PC's MAC and broadcast address from the layout to the launcher. */
function passWake(l) {
  if (demo || !l.wol || !l.wol.mac) return;
  try {
    const b = bridge('setWake');
    if (b) b.setWake(String(l.wol.mac), String(l.wol.broadcast || ''));
  } catch (e) { /* older launcher without setWake() */ }
}

function canWake() {
  try {
    const b = bridge('canWake');
    return !!(b && bridge('wake') && b.canWake());
  } catch (e) { return false; }
}

let wakeNoteTimer = null;
$('offWake').addEventListener('click', () => {
  const btn = $('offWake');
  if (btn.className === 'busy') return;
  let sent;
  try { const b = bridge('wake'); sent = !!(b && b.wake() !== false); } catch (e) { sent = false; }
  btn.className = 'busy';
  setTimeout(() => { btn.className = ''; }, 5000);
  $('offNote').textContent = sent
    ? T('Сигнал отправлен. Если ПК не включился за минуту — проверьте «Wake on LAN» в BIOS и в параметрах сетевой карты.')
    : T('Не удалось отправить сигнал включения.');
  clearTimeout(wakeNoteTimer);
  wakeNoteTimer = setTimeout(() => { $('offNote').textContent = ''; }, 60000);
});

// ---------- overlay ----------

function overlay(on, title, why, wake) {
  const off = $('off');
  if (on) { $('offH').textContent = title; $('offWhy').textContent = why; }
  $('offWake').style.display = on && wake ? '' : 'none';
  if (!on || !wake) $('offNote').textContent = '';
  off.className = on ? 'on' : '';
}

function setOffline(v) {
  // the launcher starts looking for the PC on the LAN when its address stops answering
  if (v !== offline) {
    try {
      if (window.DockAndroid && typeof window.DockAndroid.offline === 'function') window.DockAndroid.offline(v);
    } catch (e) { /* older launcher without offline() */ }
  }
  offline = v;
  if (v) saver.wake();
  night.setOffline(v);
  if (!authFailed) overlay(v, T('ПК не отвечает'), T('Жду, когда компьютер появится в сети… Повтор каждые 5 секунд.'), v && canWake());
}

function setAuthFailed() {
  authFailed = true;
  overlay(true, T('Нет доступа'), T('Телефон отвязан от ПК. Привяжите его заново: 5 касаний в левый верхний угол → «Привязать заново».'));
}

// ---------- live mode ----------

function loadLayout() {
  return getJson('/api/v1/layout').then((l) => {
    authFailed = false;
    // phone settings (theme, saver, guest list) change without a new layout version
    const text = JSON.stringify(l);
    if (!layout || text !== layoutText) { layoutText = text; build(l); }
    return l;
  });
}

function schedulePoll() {
  clearTimeout(pollTimer);
  if (document.hidden) return; // the screen is off: nothing is asked for until it is back
  pollTimer = setTimeout(poll, offline ? OFFLINE_RETRY_MS : saver.on() ? SAVER_POLL_MS : POLL_MS);
}

/** Keys to ask for now: under the saver only what can end it. */
function wantedKeys() {
  if (!saver.on()) return reqKeys;
  const keep = { alerts: 1, call: 1, game: 1, running: 1, camera: 1 };
  const list = reqKeys.filter((k) => keep[k]);
  return list.length ? list : ['alerts'];
}

function stateUrl() {
  const keys = wantedKeys();
  const have = keys.map((k) => STATE_KEY[k] || k).filter((k) => sig[k]).map((k) => k + ':' + sig[k]);
  return '/api/v1/state?blocks=' + keys.join(',') + (have.length ? '&have=' + have.join(',') : '');
}

/** An answer with only the changed keys → the whole state; returns the changed keys (null: all). */
function merge(s) {
  if (!s.sig) { lastState = s; return null; } // agent 1.1
  const changed = {};
  const next = Object.assign({}, lastState || {}, { time: s.time, host: s.host, uptime: s.uptime, errors: s.errors });
  Object.keys(s.sig).forEach((k) => {
    if (Object.prototype.hasOwnProperty.call(s, k)) { next[k] = s[k]; changed[k] = true; }
    sig[k] = s.sig[k];
  });
  // 1.4: `monitor` comes with every answer (like `camera`); an agent that keeps it in `sig` may leave it out when
  // unchanged. Not there and not in `sig` — no module on the PC: no button.
  if (Object.prototype.hasOwnProperty.call(s, 'monitor')) { next.monitor = s.monitor; changed.monitor = true; } else if (!(s.sig && 'monitor' in s.sig)) delete next.monitor;
  ages.put(s.ages, Date.now());
  lastState = next;
  return changed;
}

/** 1.4: the launcher names the PC in its list after the agent's host (unless the person renamed it). */
let hostSent = '';
function passHost(host) {
  if (demo || !host || host === hostSent) return;
  hostSent = host;
  try {
    const b = bridge('hostName');
    if (b) b.hostName(String(host));
  } catch (e) { /* older launcher without hostName() */ }
}

let polling = false;
function poll() {
  if (polling) return;
  polling = true;
  clearTimeout(pollTimer);
  const first = !Object.keys(sig).length;
  const p = layout ? getJson(stateUrl()) : loadLayout().then(() => null);
  p.then((s) => {
    fails = 0;
    if (authFailed) { authFailed = false; overlay(false); }
    setOffline(false);
    if (s) {
      // optional hint from the agent: saves waiting for the next layout check
      if (s.layoutVersion != null && layout && s.layoutVersion !== layout.version) loadLayout().catch(() => {});
      const changed = merge(s);
      applyState(first ? null : changed);
    }
  }, (e) => {
    if (e && e.status === 401) { setAuthFailed(); night.setOffline(false); } else if (++fails >= FAILS_TO_OFFLINE || !layout) setOffline(true);
  }).then(after, after);
  function after() { polling = false; schedulePoll(); }
}

/** Everything that follows a new state. */
function applyState(changed) {
  // each step on its own: an error in one of them must not hide an alert
  safe('blocks', () => updateAll(lastState, changed));
  safe('alerts', showAlerts);
  safe('camera', () => camera.update(lastState));
  safe('monitor', () => monitor.update(lastState));
  safe('host', () => passHost(lastState && lastState.host));
  safe('ages', showAges);
  if (!changed || changed.media) safe('accent', () => setAccent(lastState));
  safe('auto', runAuto);
  safe('mood', showMood);
}

document.addEventListener('visibilitychange', () => {
  const b = document.body;
  b.className = b.className.replace(/ ?\bpaused\b/, '') + (document.hidden ? ' paused' : '');
  if (document.hidden) clearTimeout(pollTimer);
  else if (!demo) poll();
});

function startLive() {
  enableReports(true);
  poll();
  setInterval(() => { if (layout && !offline && !document.hidden) loadLayout().catch(() => {}); }, LAYOUT_CHECK_MS);
}

// ---------- demo mode ----------

let demoTimer = null;
function startDemo() {
  const l = demoLayout();
  if (params.get('theme')) l.theme = params.get('theme');
  if (params.get('accent') === '1') l.accentFromCover = true;
  build(l);
  const tick = () => {
    if (document.hidden) return;
    // ?mood=alarm|hot|call… fixes the scene (screenshots)
    const s = demoState(reqKeys, Date.now() / 1000, layout, params.get('mood'));
    s.errors = {};
    lastState = s;
    applyState(null);
  };
  tick();
  demoTimer = setInterval(tick, POLL_MS);
  if (params.get('saver') === '1') saver.force();
  if (params.get('screen')) window.Ven4Panel.go(params.get('screen') | 0);
}

// ---------- host API (editor preview: WebView2 ExecuteScript / PostWebMessage) ----------

window.Ven4Panel = {
  /** Shows a layout (editor preview). Rebuilds even when version is unchanged. */
  setLayout(l) { layout = null; build(typeof l === 'string' ? JSON.parse(l) : l); },
  /** Pushes a state object (stops the demo generator). */
  setState(s) { if (demoTimer) { clearInterval(demoTimer); demoTimer = null; } lastState = typeof s === 'string' ? JSON.parse(s) : s; applyState(null); },
  /** Switches to a screen by its index in layout.screens (a program screen opens over the others). */
  go(i) {
    const m = screenMap[i];
    if (m && m.app != null) { openApp(m.app); return; }
    closeApp();
    pager.go(m ? m.page : i);
  },
};
if (window.chrome && window.chrome.webview && window.chrome.webview.addEventListener) {
  window.chrome.webview.addEventListener('message', (ev) => {
    const m = ev.data || {};
    if (m.type === 'layout') window.Ven4Panel.setLayout(m.layout);
    else if (m.type === 'state') window.Ven4Panel.setState(m.state);
    else if (m.type === 'go') window.Ven4Panel.go(m.index | 0);
  });
}

forEach(document.querySelectorAll('.boot'), (n) => n.parentNode.removeChild(n));
if (demo) startDemo(); else startLive();
