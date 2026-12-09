// Panel logic without a page: node --test test/
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { EN } from '../src/en.js';
import { T, TF, setLang } from '../src/i18n.js';
import { createAges, limitOf } from '../src/age.js';
import { holds, firstRule, heldRules, createAuto } from '../src/auto.js';
import * as tc from '../src/timer-core.js';
import { qr } from '../src/qr-code.js';
import { accentOn, contrast, parseHex } from '../src/color.js';
import { moodOf } from '../src/mood.js';
import { alertText } from '../src/alert-text.js';
import { demoLayout, demoState } from '../src/demo.js';
import { dateText } from '../src/dates.js';
import { alertBar } from '../src/alert-bar.js';
import { parseJson, filming, askOf, blockView, startError, NOT_INSTALLED } from '../src/camera-core.js';
import { buttonView, errorNews, errorText, startError as monitorStartError, reasonText, STARTING_MS } from '../src/monitor-core.js';

const src = join(dirname(fileURLToPath(import.meta.url)), '..', 'src');
function sources() {
  const out = [];
  (function walk(d) {
    readdirSync(d, { withFileTypes: true }).forEach((e) => {
      if (e.isDirectory()) walk(join(d, e.name));
      else if (/\.js$/.test(e.name) && !/^(demo|en)\.js$/.test(e.name)) out.push(join(d, e.name));
    });
  }(src));
  return out;
}

test('every Russian text has English', () => {
  const missing = [];
  sources().forEach((f) => {
    const code = readFileSync(f, 'utf8').replace(/^\s*(\/\/|\*|\/\*).*$/gm, '');
    for (const m of code.matchAll(/'((?:[^'\\\n]|\\.)*[А-Яа-яЁё](?:[^'\\\n]|\\.)*)'/g)) {
      const key = m[1].replace(/^[^\w\sА-Яа-яЁё]+️? (?=[а-яё])/u, ''); // weather emoji
      if (!(m[1] in EN) && !(key in EN)) missing.push(f.slice(src.length + 1) + ': ' + m[1]);
    }
  });
  assert.deepEqual(missing, []);
  Object.keys(EN).forEach((k) => assert.ok(!/[А-Яа-яЁё]/.test(EN[k].replace('Привязать заново', '')), k));
});

test('translation and placeholders', () => {
  assert.equal(TF('Диск {0} занят на {1} %', ['C:', 97]), 'Диск C: занят на 97 %');
  setLang('en');
  assert.equal(T('Память'), 'Memory');
  assert.equal(T('toString'), 'toString');
  assert.equal(alertText({ kind: 'server', name: 'Site' }), 'Server “Site” does not answer');
  assert.equal(dateText(new Date(2026, 11, 2)), 'Wednesday, December 2');
  setLang('ru');
  assert.equal(dateText(new Date(2026, 11, 2)), 'Среда, 2 декабря');
  assert.equal(alertText({ kind: 'temp', target: 'gpu', value: 90.6 }), 'Видеокарта: 91 °C');
});

test('old data is marked by its own limit', () => {
  const a = createAges();
  a.put({ cpu: 2, calendar: 600 }, 1000);
  assert.equal(a.stale('cpu', 1000), null);
  assert.equal(a.stale('cpu', 20000), 21);
  assert.equal(a.stale('calendar', 20000), null);
  assert.equal(a.stale('calendar', 2400000) > 2400, true);
  assert.equal(a.stale('unknown', 5000), null);
  assert.equal(limitOf('servers'), 0);
});

const env = (o) => Object.assign({ now: new Date(2026, 11, 2, 12, 0), running: {}, call: false, game: false, alert: '' }, o);

test('conditions of automation', () => {
  assert.ok(holds({ kind: 'process', exe: 'OBS64.exe ' }, env({ running: { 'obs64.exe': true } })));
  assert.ok(!holds({ kind: 'process', exe: 'x.exe' }, env()));
  assert.ok(holds({ kind: 'alert', level: 'warn' }, env({ alert: 'bad' })) && !holds({ kind: 'alert', level: 'bad' }, env({ alert: 'warn' })));
  // 02.12.2026 is a Wednesday
  const at = (hh, mm, d) => env({ now: new Date(2026, 11, d || 2, hh, mm) });
  const work = { kind: 'time', from: '09:00', to: '18:00', days: [1, 2, 3, 4, 5] };
  assert.ok(holds(work, at(9, 0)) && !holds(work, at(18, 0)) && !holds(work, at(12, 0, 6)), 'Sunday');
  const night = { kind: 'time', from: '22:00', to: '06:00', days: [3] };
  assert.ok(holds(night, at(23, 0)) && holds(night, at(5, 0, 3)) && !holds(night, at(5, 0)) && !holds(night, at(23, 0, 3)));
  assert.ok(!holds({ kind: 'time', from: '1', to: '2' }, at(1, 30)) && !holds({ kind: 'shell' }, env()) && !holds(null, env()));
});

test('automation shows, returns and gives way to the person', () => {
  const rules = [
    { id: 'a', screen: 's1', when: { kind: 'call' } },
    { id: 'b', screen: 's2', when: { kind: 'game' } },
    { id: 'c', screen: 's3', enabled: false, when: { kind: 'time', from: '00:00', to: '23:59' } },
  ];
  const auto = createAuto();
  const go = (o) => {
    const e = env(o), held = heldRules(rules, e);
    return auto.step(firstRule(rules.filter((r) => !auto.isMuted(r.id) || !held[r.id]), e), held);
  };
  assert.equal(go({}), null);
  assert.deepEqual(go({ game: true }), { show: 's2' });
  assert.equal(go({ game: true }), null, 'only once');
  assert.deepEqual(go({ game: true, call: true }), { show: 's1' }, 'the first rule is stronger');
  assert.deepEqual(go({ game: true }), { show: 's2' });
  auto.manual();
  assert.equal(go({ game: true }), null, 'the person left: it stays off');
  assert.deepEqual(go({ game: true, call: true }), { show: 's1' });
  assert.deepEqual(go({ game: true }), { back: true });
  assert.equal(go({}), null);
  assert.deepEqual(go({ game: true }), { show: 's2' }, 'a new beginning fires again');
  assert.deepEqual(go({}), { back: true });
});

test('timer, pomodoro, stopwatch', () => {
  let s = tc.start(tc.fresh('timer', 1, 5), 1000);
  assert.equal(tc.shown(s, 31000), 30000);
  s = tc.pause(s, 31000);
  assert.equal(tc.shown(s, 99000), 30000);
  s = tc.start(s, 100000);
  assert.equal(tc.tick(s, 129000).ended, null);
  const end = tc.tick(s, 131000);
  assert.equal(end.ended, 'work');
  assert.equal(tc.shown(end.state, 0), 60000);
  assert.equal(tc.adjust(end.state, 60000).left, 120000);
  assert.equal(tc.adjust(tc.fresh('timer', 1, 5), -600000).left, 60000);

  let p = tc.start(tc.fresh('pomodoro', 25, 5), 0);
  p = tc.tick(p, 25 * 60000).state;
  assert.deepEqual([p.phase, p.running, p.done, p.left], ['break', true, 1, 300000]);
  p = tc.tick(p, 30 * 60000).state;
  assert.equal(p.phase, 'work');

  let w = tc.start(tc.fresh('stopwatch', 1, 1), 0);
  w = tc.reset(w);
  w = tc.start(w, 1000);
  w = tc.pause(w, 6000);
  assert.equal(tc.shown(w, 99999), 5000);

  assert.equal(tc.fmt(59000), '00:59');
  assert.equal(tc.fmt(3661000), '1:01:01');
  // a saved state of other settings is dropped, garbage too
  assert.equal(tc.restore({ mode: 'timer', base: 60000, left: 5, at: 0, running: false, work: 60000 }, 'timer', 1, 5).left, 5);
  assert.equal(tc.restore({ mode: 'timer', base: 120000, left: 5, at: 0 }, 'timer', 1, 5).left, 60000);
  assert.equal(tc.restore('oops', 'timer', 1, 5).left, 60000);
});

test('QR sizes and limits', () => {
  assert.equal(qr('A').length, 21);
  assert.equal(qr('x'.repeat(14)).length, 21);
  assert.equal(qr('x'.repeat(15)).length, 25);
  assert.equal(qr('x'.repeat(213)).length, 57);
  assert.equal(qr('x'.repeat(214)), null);
  assert.equal(qr('я'.repeat(107)), null, 'two bytes per letter');
  const m = qr('https://ven4tools.ru');
  assert.deepEqual(m[0].slice(0, 8), [true, true, true, true, true, true, true, false], 'finder');
  assert.ok(m[m.length - 8][8], 'dark module');
});

test('accent of a cover is readable', () => {
  ['#0b0d12', '#efe6d3'].forEach((bg) => {
    ['#e0487a', '#101014', '#ffffff', '#ffff00', '#5b2a86'].forEach((c) => {
      const a = accentOn(c, bg);
      if (a) assert.ok(contrast(parseHex(a.acc), parseHex(bg)) >= 3, c + ' on ' + bg);
    });
  });
  assert.equal(accentOn('red', '#000000'), null);
});

test('mood follows the alerts', () => {
  const bad = { id: 'x', level: 'bad', kind: 'server' }, hot = { id: 'y', level: 'warn', kind: 'temp' };
  assert.equal(moodOf({ items: [bad], playing: true }), 'alarm');
  assert.equal(moodOf({ items: [Object.assign({ acked: true }, bad)] }), 'calm');
  assert.equal(moodOf({ items: [hot], night: true }), 'hot');
  assert.equal(moodOf({ items: [bad], quiet: true }), 'sleep');
  assert.equal(moodOf({ items: [], call: true, playing: true }), 'call');
  assert.equal(moodOf({ items: [], playing: true }), 'happy');
  assert.equal(moodOf({ offline: true, items: [bad] }), 'sleep');
  assert.equal(moodOf({}), 'calm');
});

test('demo data covers every block of the demo layout', () => {
  const l = demoLayout();
  const keys = ['cpu', 'gpu', 'ram', 'disks', 'net', 'media', 'servers', 'ai', 'audio', 'obs', 'notify', 'running', 'status', 'ramTop', 'system', 'alerts', 'call', 'game', 'calendar', 'github', 'youtube', 'qr', 'camera'];
  const s = demoState(keys, 1796160000, l);
  keys.forEach((k) => assert.ok(s[k === 'gpu' ? 'gpus' : k] != null, k));
  const used = {};
  l.screens.forEach((sc) => sc.blocks.forEach((b) => { used[b.type] = true; }));
  ['status', 'system', 'alerts', 'call', 'venchik', 'timer', 'guest', 'calendar', 'github', 'youtube', 'game', 'qr', 'camera'].forEach((t) => assert.ok(used[t], t));
});

test('foreign text never goes through innerHTML', () => {
  // the new blocks build their texts with textContent; innerHTML only clears or draws own icons
  ['status', 'system', 'alerts', 'call', 'calendar', 'github', 'youtube', 'game', 'qr', 'timer', 'venchik', 'camera'].forEach((n) => {
    const code = readFileSync(join(src, 'blocks', n + '.js'), 'utf8');
    for (const m of code.matchAll(/innerHTML\s*=\s*([^;]+);/g)) assert.equal(m[1], "''", n + ': ' + m[0]);
  });
});

// the answer of a real agent 1.2 for a bad file in status.d (agent/tests/v12_http_tests.rs writes and checks this file)
const live = JSON.parse(readFileSync(join(src, '..', 'test', 'fixtures', 'state-alert.json'), 'utf8'));

test('alert bar for a real answer of the agent', () => {
  setLang('ru');
  const v = alertBar(live, {}, {}, false);
  assert.equal(v.show, true);
  assert.equal(v.level, 'bad');
  assert.equal(v.id, 'status:drill');
  assert.equal(v.text, 'Учебная тревога: проверка');
  assert.equal(v.fresh, true);
  assert.equal(alertBar(live, {}, v.seen, false).fresh, false, 'flashes once');
  assert.equal(alertBar(live, {}, {}, true).text, 'Есть тревога');
  assert.equal(alertBar(live, { enabled: false }, {}, false).show, false);
  assert.equal(alertBar(Object.assign({}, live, { alerts: Object.assign({}, live.alerts, { quiet: true }) }), {}, {}, false).show, false);
  const acked = JSON.parse(JSON.stringify(live));
  acked.alerts.items[0].acked = true;
  assert.equal(alertBar(acked, {}, {}, false).show, false);
  assert.equal(moodOf({ items: acked.alerts.items }), 'calm', 'acknowledged: Venchik calms down (as designed)');
  assert.equal(moodOf({ items: live.alerts.items }), 'alarm');
  // the first answers of a fresh agent have no alerts yet
  assert.equal(alertBar({ alerts: null }, {}, {}, false).show, false);
  assert.equal(alertBar(null, {}, {}, false).show, false);
});

test('camera: the bridge answers', () => {
  assert.deepEqual(parseJson('{"installed":true,"version":"1.3.0","permission":false,"cameras":[{"id":"1","facing":"front"}]}').cameras[0].facing, 'front');
  assert.equal(parseJson(''), null, 'a foreign page gets ""');
  assert.equal(parseJson('oops'), null);
  assert.equal(parseJson('true'), null);
  assert.ok(filming({ state: 'starting' }) && filming({ state: 'on', fps: 30 }));
  assert.ok(!filming({ state: 'off', error: 'экран погас' }) && !filming({ state: 'error' }) && !filming(null));
});

test('camera: the question of the PC', () => {
  const cam = { state: 'asking', request: { id: 'r1', quality: '720p30', camera: 'front' } };
  assert.equal(askOf(cam, {}, null).id, 'r1');
  assert.equal(askOf(cam, { r1: true }, null), null, 'answered (or 15 s passed): asked once');
  assert.equal(askOf(cam, {}, { state: 'on' }), null, 'already filming');
  assert.equal(askOf({ state: 'off', request: null }, {}, null), null);
  assert.equal(askOf(null, {}, null), null);
});

test('camera: what the block shows', () => {
  setLang('ru');
  const mod = { installed: true, permission: true, cameras: [] };
  const base = { demo: false, bridge: true, module: mod, local: { state: 'off' }, agent: { state: 'off', request: null }, allowed: true, guest: false };
  const v = (o) => blockView(Object.assign({}, base, o));
  assert.deepEqual([v({}).text, v({}).button], ['Выключена', 'start']);
  assert.equal(v({ bridge: false }).text, 'Только в лаунчере Ven4Docking');
  assert.equal(v({ module: { installed: false } }).text, NOT_INSTALLED);
  assert.equal(v({ module: null }).button, null);
  assert.deepEqual([v({ local: { state: 'on', fps: 29 } }).text, v({ local: { state: 'on', fps: 29 } }).aux, v({ local: { state: 'on' } }).button], ['Идёт съёмка', '29 к/с', 'stop']);
  assert.equal(v({ local: { state: 'starting' } }).text, 'Включается…');
  assert.equal(v({ guest: true }).button, null, 'the guest cannot switch it on');
  assert.equal(v({ guest: true, local: { state: 'on' } }).button, 'stop', 'but can switch it off');
  assert.equal(v({ local: { state: 'off', error: 'экран погас' } }).text, 'Выключена: экран погас');
  assert.equal(v({ local: { state: 'error', error: 'нет разрешения на камеру' } }).cls, 'fail');
  assert.equal(v({ agent: null, allowed: false }).text, 'Камера не разрешена для этого телефона');
  assert.equal(v({ agent: null, err: 'агент на паузе' }).text, 'агент на паузе');
  assert.equal(v({ agent: { state: 'on' } }).text, 'Камера ПК занята другим телефоном');
  assert.equal(v({ agent: { state: 'asking', request: { id: 'x' } } }).text, 'Ждёт ответа на телефоне');
  assert.equal(blockView({ demo: true, agent: { state: 'on', fps: 30 } }).text, 'Идёт съёмка', 'the demo needs no launcher');
  assert.equal(startError({ status: 409 }), 'На ПК уже работает камера');
  assert.equal(startError({ status: 403, body: { error: 'network not confirmed' } }), 'Сеть не подтверждена: ответьте на ПК в редакторе, ваша ли это сеть');
  assert.equal(startError({ status: 403, body: { error: 'network unknown' } }), 'ПК не определил сеть');
  assert.equal(startError({ status: 403, body: { error: 'camera not allowed' } }), 'Камера не разрешена для этого телефона');
  assert.equal(startError(new Error('timeout')), 'Не вышло');
  setLang('en');
  assert.equal(v({ module: { installed: false } }).text, 'The camera module is not installed (Ven4Docking on the PC → Modules)');
  assert.equal(v({ local: { state: 'off', error: 'экран погас' } }).text, 'Off: the screen went off');
  setLang('ru');
});

test('monitor: the button follows state.monitor', () => {
  const now = 100000;
  assert.deepEqual(buttonView(undefined, 0, now), { show: false, busy: false, text: '' });
  assert.equal(buttonView({ available: false, active: false, reason: 'no_usb' }, 0, now).show, false);
  assert.deepEqual(buttonView({ available: true, active: false, reason: 'ok' }, 0, now), { show: true, busy: false, text: 'Стать монитором' });
  assert.equal(buttonView({ available: true, active: true, reason: 'ok' }, 0, now).show, false);
  // pressed: «Включаю…» until the launcher switches, then the button comes back
  assert.deepEqual(buttonView({ available: true, active: false }, now - 1000, now), { show: true, busy: true, text: 'Включаю…' });
  assert.equal(buttonView({ available: true, active: false }, now - STARTING_MS, now).busy, false);
  setLang('en');
  assert.equal(buttonView({ available: true, active: false }, 0, now).text, 'Become a monitor');
  setLang('ru');
});

test('monitor: which agent errors are news', () => {
  // the first state of a page (a reload, a switch to another PC) brings an old failure: not shown
  assert.equal(errorNews('экран не открылся', undefined, false, true), false);
  // a failure that appears later (the editor started it): shown once
  assert.equal(errorNews('экран не открылся', undefined, false, false), true);
  assert.equal(errorNews('экран не открылся', 'экран не открылся', false, false), false);
  // after this panel's start was accepted, the same text is a new failure
  assert.equal(errorNews('экран не открылся', 'экран не открылся', true, false), true);
  assert.equal(errorNews('экран не открылся', 'экран не открылся', true, true), true);
  assert.equal(errorNews(undefined, 'экран не открылся', true, false), false);
});

test('monitor: a running mode that ended on its own is not a failed start', () => {
  assert.equal(errorText('экран не открылся', false), 'Не удалось включить монитор: экран не открылся');
  assert.equal(errorText('экран монитора изменили', true), 'Монитор выключен: экран монитора изменили');
});

test('monitor: why it did not start', () => {
  assert.equal(monitorStartError({ status: 409 }), 'Монитор уже включён на другом телефоне');
  assert.equal(monitorStartError({ status: 409, body: { reason: 'busy' } }), 'Монитор уже включён на другом телефоне');
  assert.equal(monitorStartError({ status: 409, body: { reason: 'stopping' } }), 'Монитор ещё выключается — нажмите через пару секунд');
  assert.equal(monitorStartError({ status: 412, body: { reason: 'no_usb' } }), 'Подключите телефон к ПК кабелем USB');
  assert.equal(monitorStartError({ status: 412, body: { reason: 'no_driver' } }), 'На ПК не установлен драйвер монитора');
  assert.equal(monitorStartError({ status: 412 }), 'Нет кабеля USB, драйвера или модуля «Монитор» на ПК');
  assert.equal(monitorStartError({ status: 500 }), 'Не удалось включить монитор');
  assert.equal(monitorStartError(null), 'Не удалось включить монитор');
  assert.equal(reasonText('blocked'), reasonText('disabled'));
  assert.equal(reasonText('что-то новое'), 'Монитор сейчас недоступен');
  setLang('en');
  assert.equal(monitorStartError({ status: 409 }), 'The monitor is already on for another phone');
  assert.equal(monitorStartError({ status: 409, body: { reason: 'stopping' } }), 'The monitor is still switching off — tap again in a couple of seconds');
  setLang('ru');
});
