// cpu: load, per-core bars, frequency, temperature. opts: {cores: bool, warn: °C, hot: °C, style: "big" | "ring"}
import { h, loadColor, tempColor } from '../util.js';
import { frame, reason, bigSize } from './common.js';
import { T } from '../i18n.js';
import { ring } from '../ring.js';

export function render(el, opts) {
  const f = frame(el, 'cpu', T('Процессор'));
  const row = h('div', 'row');
  const big = h('span', 'big num', '–');
  const freq = h('span', 'sub num');
  const gauge = opts.style === 'ring' ? ring(row) : null;
  if (!gauge) row.appendChild(big);
  row.appendChild(freq);
  if (gauge) f.card.className += ' ringed';
  const cores = h('div', 'cores');
  f.body.appendChild(row);
  if (opts.cores !== false) f.body.appendChild(cores);
  const warm = opts.warn || 70, hot = opts.hot || 85;
  let coreEls = [];

  return {
    update(s, errors) {
      const why = reason(s, errors, ['cpu']);
      f.error(why);
      if (why) return;
      const c = s.cpu;
      if (gauge) gauge.set(c.load, loadColor(c.load));
      big.innerHTML = Math.round(c.load) + '<small>%</small>';
      big.style.color = loadColor(c.load);
      freq.textContent = c.freqMhz ? (c.freqMhz / 1000).toFixed(1) + T(' ГГц') : '';
      const t = c.temp != null ? c.temp : null;
      if (t != null) f.aux.innerHTML = Math.round(t) + '<small>°C</small>';
      else if (c.boardTemp != null) f.aux.innerHTML = '<small>' + T('плата') + '</small> ' + Math.round(c.boardTemp) + '<small>°C</small>';
      else f.aux.textContent = '';
      f.aux.style.color = tempColor(t != null ? t : c.boardTemp, warm, hot);
      const list = c.cores || [];
      if (coreEls.length !== list.length) {
        cores.innerHTML = '';
        coreEls = list.map(() => { const i = h('i'); const b = h('b'); i.appendChild(b); cores.appendChild(i); return b; });
      }
      list.forEach((v, i) => { coreEls[i].style.height = Math.max(6, Math.min(100, v)) + '%'; coreEls[i].style.background = loadColor(v); });
    },
    resize(w, hh) {
      big.style.fontSize = Math.round(bigSize(w, hh, 0.22)) + 'px';
      if (gauge) gauge.size(Math.max(34, Math.min(w * 0.5, hh * (hh > 110 ? 0.5 : 0.6))));
    },
  };
}
