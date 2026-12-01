// qr: a link as a QR code — the one sent from the PC, or a permanent text. opts: {text: ""}; state.qr: {text, ts} | null
import { h, SVGNS } from '../util.js';
import { frame } from './common.js';
import { T } from '../i18n.js';
import { qr } from '../qr-code.js';

export function render(el, opts) {
  const f = frame(el, 'qr', T('Ссылка'));
  const pic = h('div', 'qr-pic'), cap = h('div', 'sub qr-cap');
  f.body.appendChild(pic); f.body.appendChild(cap);
  let shown = null;
  function draw(text) {
    if (text === shown) return;
    shown = text;
    pic.innerHTML = '';
    cap.textContent = text ? text.replace(/^https?:\/\//i, '') : T('Пришлите ссылку из Ven4Docking на ПК');
    pic.style.display = text ? '' : 'none';
    if (!text) return;
    const m = qr(text);
    if (!m) { pic.style.display = 'none'; cap.textContent = T('Слишком длинно для QR'); return; }
    const n = m.length + 8, svg = document.createElementNS(SVGNS, 'svg'), p = document.createElementNS(SVGNS, 'path');
    svg.setAttribute('viewBox', '0 0 ' + n + ' ' + n);
    let d = '';
    m.forEach((row, y) => {
      for (let x = 0; x < row.length; x++) {
        if (!row[x]) continue;
        let w = 1;
        while (row[x + w]) w++;
        d += 'M' + (x + 4) + ' ' + (y + 4) + 'h' + w + 'v1h-' + w + 'z';
        x += w;
      }
    });
    p.setAttribute('d', d);
    svg.appendChild(p);
    pic.appendChild(svg);
  }
  function size() {
    const side = Math.max(40, Math.min(f.body.clientWidth, f.body.clientHeight - cap.offsetHeight - 4));
    pic.style.width = pic.style.height = side + 'px';
  }
  return {
    update(s) {
      draw(s.qr && s.qr.text ? s.qr.text : String(opts.text || ''));
      size();
    },
    resize() { size(); },
  };
}
