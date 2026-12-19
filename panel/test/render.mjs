/* global document, window */
// Build first. Uses installed Chrome or set PANEL_BROWSER=msedge. No agent or paired device needed.
import { contrast } from '../src/color.js';
import assert from 'node:assert/strict';
import { chromium } from 'playwright-core';

const browser = await chromium.launch({ channel: process.env.PANEL_BROWSER || 'chrome' });
const failures = [];
try {
  for (const [width, height, density] of [[480, 320, 1], [640, 320, 2], [800, 360, 3], [1280, 720, 1], [360, 640, 2]]) {
    for (const layout of ['abs', 'grid']) {
      const label = width + 'x' + height + '@' + density + ' ' + layout;
      const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: density, isMobile: true, hasTouch: true });
      page.on('pageerror', e => failures.push(label + ' ' + e.message));
      await page.goto(new URL('../dist/index.html?demo=1&layout=' + layout, import.meta.url).href);
      const issues = await page.evaluate(() => {
        const panel = window.Ven4Panel;
        const issues = [];
        const el = selector => document.querySelector(selector);
        const check = (v, msg) => { if (!v) issues.push(msg); };
        const portrait = window.innerHeight > window.innerWidth;
        const blocks = ['notify', 'alerts'].map((type, i) => ({
          type, id: 'b' + i, x: portrait ? 0 : i * 4, y: portrait ? i * 2 : 0, w: portrait ? 8 : 4, h: 2, opts: {},
        }));
        if (!portrait) blocks.push({ type: 'ram', id: 'ram', x: 0, y: 2, w: 1, h: 1, opts: {} });
        panel.setLayout({ version: 1, grid: { cols: 8, rows: 4 }, screens: [{ id: 's1', blocks }], alerts: { flash: false } });
        const note = { id: '42', appName: '📨 Почта', time: 100, title: 'Встреча № 5', text: 'Привет, Ёжик!' };
        const state = {
          time: 101, errors: {}, uptime: 263380, ram: { pct: 77, used: 12 * 1073741824, total: 16 * 1073741824 },
          notify: { access: 'allowed', items: [note] },
          alerts: { items: [{ id: 'a', level: 'bad', kind: 'server', name: 'Каскад выход', since: 20 }] },
        };
        panel.setState(state);
        check(el('.nt .ph').textContent === '📨', 'surrogate pair');
        check(el('.nt .txt').textContent === note.text, 'UTF-8');
        note.text = 'Завтра в 15:00, подробности в письме.';
        panel.setState(state);
        check(el('.nt .txt').textContent === note.text, 'stale text');
        for (const selector of ['.al .nm', '#alertbar .tx', '.nt .txt', '.blk-ram .lbl']) {
          if (portrait && selector === '.blk-ram .lbl') continue;
          const n = el(selector);
          const box = n.getBoundingClientRect();
          check(box.width > 0 && box.height > 0 && n.scrollWidth <= n.clientWidth + 1 && n.scrollHeight <= n.clientHeight + 1, selector + ' clipped');
          if (selector !== '.nt .txt' && selector !== '.blk-ram .lbl') check(n.textContent === 'Сервер «Каскад выход» не отвечает', selector + ' encoding');
        }
        check(el('.nt').getBoundingClientRect().bottom <= el('.nt-list').getBoundingClientRect().bottom + 1, 'notification height');
        const sample = note.text;
        note.text = 'Кириллица'.repeat(150);
        panel.setState(state);
        const list = el('.nt-list');
        list.scrollTop = list.scrollHeight;
        check(list.scrollTop > 0 && list.scrollWidth <= list.clientWidth + 1, 'long text not scrollable');
        delete note.text;
        panel.setState(state);
        check(!el('.nt .txt'), 'hidden text still displayed');
        state.notify.access = 'off';
        panel.setState(state);
        check(!el('.nt'), 'private notification still displayed');
        state.notify.access = 'allowed';
        note.text = sample;
        state.alerts.quiet = true;
        panel.setState(state);
        if (!portrait) {
          blocks.push({ type: 'servers', id: 'sv', x: 1, y: 2, w: 4, h: 2, opts: {} },
            { type: 'ai', id: 'ai', x: 5, y: 2, w: 3, h: 2, opts: {} });
          panel.setLayout({ version: 2, grid: { cols: 8, rows: 4 }, screens: [{ id: 's1', blocks }] });
          state.servers = [{ id: 'site', name: 'Сайт', status: 'down' }];
          state.ai = [{ id: 'codex', name: 'Codex' }];
          panel.setState(state);
          for (const selector of ['.sv-hd .nm', '.ai-hd .age']) {
            const n = el(selector);
            const cell = n.closest('.cell');
            for (const stale of [false, true]) {
              cell.classList.toggle('stale', stale);
              check(n.offsetWidth > 0 && n.offsetHeight > 0, 'hidden ' + selector);
              check((cell.querySelector('.stale-badge').offsetWidth > 0) === stale, 'stale badge');
            }
            cell.classList.remove('stale');
          }
        }
        return issues;
      });
      if (process.env.PANEL_SHOTS) await page.screenshot({path: process.env.PANEL_SHOTS + '/' + label + '.png'});
      if (width === 640 && layout === 'abs') {
        const samples = await page.evaluate(() => {
          const block = document.querySelector('.al');
          block.classList.add('acked');
          const rgb = color => color.match(/\d+/g).map(Number);
          return ['dark', 'teal', 'green', 'light', 'terminal', 'neon', 'paper'].map(theme => {
            document.body.className = 'theme-' + theme;
            const style = window.getComputedStyle(block);
            const fg = window.getComputedStyle(block.querySelector('.nm')).color;
            return { theme, fg: rgb(fg), bg: rgb(style.backgroundColor), opacity: style.opacity };
          });
        });
        samples.forEach(({ theme, fg, bg, opacity }) => {
          const ratio = contrast(fg, bg);
          console.log('acked', theme, ratio.toFixed(2));
          if (ratio < 4.5 || opacity !== '1') issues.push('acknowledged alert contrast ' + theme);
        });
      }
      console.log(label, issues.length ? issues.join(', ') : 'OK');
      failures.push(...issues.map(msg => label + ' ' + msg));
      await page.close();
    }
  }
} finally { await browser.close(); }
assert.equal(failures.length, 0, failures.join('\n'));
