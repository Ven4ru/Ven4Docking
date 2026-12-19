// ram: memory use and PC uptime.
// opts: {warn: %, hot: %, top: false (three programs with the most memory), minFree: 0 (GB), style: "big" | "ring"}
import { h, fmtB, levelColor, upFmt } from '../util.js';
import { frame, reason, bigSize } from './common.js';
import { T } from '../i18n.js';
import { ring } from '../ring.js';

const GB = 1073741824;

export function render(el, opts) {
  const f = frame(el, 'ram', T('Память'));
  const row = h('div', 'row');
  const big = h('span', 'big num', '–');
  const sub = h('span', 'sub num');
  const gauge = opts.style === 'ring' ? ring(row) : null;
  if (!gauge) row.appendChild(big);
  row.appendChild(sub);
  if (gauge) f.card.className += ' ringed';
  const top = h('div', 'ram-top num');
  f.body.appendChild(row);
  if (opts.top) f.body.appendChild(top);
  const warn = opts.warn || 70, hot = opts.hot || 90, minFree = (+opts.minFree || 0) * GB;

  function showTop(list) {
    top.innerHTML = '';
    (list || []).forEach((p) => {
      const r = h('div', 'ram-p');
      r.appendChild(h('span', 'nm', p.name));
      r.appendChild(h('b', null, fmtB(p.bytes)));
      top.appendChild(r);
    });
    // whole rows only
    const rows = top.children;
    for (let i = rows.length - 1; i >= 0 && f.body.scrollHeight > f.body.clientHeight + 1; i--) rows[i].style.display = 'none';
  }

  return {
    update(s, errors) {
      const why = reason(s, errors, ['ram']);
      f.error(why);
      if (why) return;
      const free = Math.max(0, s.ram.total - s.ram.used), low = minFree > 0 && free < minFree;
      const color = low ? 'var(--hot)' : levelColor(s.ram.pct, warn, hot);
      if (gauge) gauge.set(s.ram.pct, color);
      big.innerHTML = Math.round(s.ram.pct) + '<small>%</small>';
      big.style.color = color;
      sub.textContent = low ? T('мало: свободно ') + fmtB(free) : fmtB(s.ram.used) + T(' из ') + fmtB(s.ram.total);
      sub.className = low ? 'sub num low' : 'sub num';
      f.aux.textContent = s.uptime != null ? T('вкл. ') + upFmt(s.uptime) : '';
      if (opts.top) showTop(s.ramTop);
    },
    resize(w, hh) {
      // A one-cell card has room for the label and percentage, not two columns.
      const em = parseFloat(window.getComputedStyle(f.card).fontSize) || 10;
      const compact = w < 13 * em;
      f.aux.style.display = compact ? 'none' : '';
      f.lbl.textContent = w < 6.5 * em ? T('ОЗУ') : T('Память');
      row.style.flexDirection = compact ? 'column' : '';
      sub.style.marginLeft = compact ? '0' : '';
      sub.style.display = compact && (w < 9 * em || hh < 6.5 * em) ? 'none' : '';
      big.style.fontSize = Math.round(bigSize(w, opts.top ? hh * 0.8 : hh, 0.22)) + 'px';
      if (gauge) gauge.size(Math.max(34, Math.min(w * 0.5, hh * (opts.top ? 0.4 : 0.6))));
    },
  };
}
