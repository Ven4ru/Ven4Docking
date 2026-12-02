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
  const keys = ['cpu', 'gpu', 'ram', 'disks', 'net', 'media', 'servers', 'ai', 'audio', 'obs', 'notify', 'running', 'status', 'ramTop', 'system', 'alerts', 'call', 'game', 'calendar', 'github', 'youtube', 'qr'];
  const s = demoState(keys, 1796160000, l);
  keys.forEach((k) => assert.ok(s[k === 'gpu' ? 'gpus' : k] != null, k));
  const used = {};
  l.screens.forEach((sc) => sc.blocks.forEach((b) => { used[b.type] = true; }));
  ['status', 'system', 'alerts', 'call', 'venchik', 'timer', 'guest', 'calendar', 'github', 'youtube', 'game', 'qr'].forEach((t) => assert.ok(used[t], t));
});

test('foreign text never goes through innerHTML', () => {
  // the new blocks build their texts with textContent; innerHTML only clears or draws own icons
  ['status', 'system', 'alerts', 'call', 'calendar', 'github', 'youtube', 'game', 'qr', 'timer', 'venchik'].forEach((n) => {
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
