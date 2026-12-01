// alerts: current alerts with «Понял». opts: {max: 5}. state.alerts: {items, quiet}
import { h, ago } from '../util.js';
import { frame, reason } from './common.js';
import { T } from '../i18n.js';
import { alertText } from '../alert-text.js';

export function render(el, opts, ctx) {
  const f = frame(el, 'alerts', T('Тревоги'));
  const list = h('div', 'al-list');
  f.body.appendChild(list);
  const max = Math.max(1, Math.min(20, opts.max | 0 || 5));
  return {
    update(s, errors) {
      const why = reason(s, errors, ['alerts']);
      f.error(why);
      if (why) return;
      const items = s.alerts.items || [];
      f.aux.textContent = s.alerts.quiet ? T('тихие часы') : items.length ? String(items.length) : '';
      list.innerHTML = '';
      if (!items.length) { list.appendChild(h('div', 'al-ok', T('Всё спокойно'))); return; }
      items.slice(0, max).forEach((a) => {
        const r = h('div', 'al al-' + a.level + (a.acked ? ' acked' : ''));
        const tx = h('div', 'al-tx');
        // a guest learns only that something needs attention
        tx.appendChild(h('div', 'nm', ctx.guest.on() ? T('Есть тревога') : alertText(a)));
        tx.appendChild(h('div', 'sub', ago(Math.max(0, s.time - a.since))));
        r.appendChild(tx);
        if (!a.acked) {
          const b = h('div', 'al-ack', T('Понял'));
          b.setAttribute('role', 'button');
          b.addEventListener('click', () => ctx.ack(a.id));
          r.appendChild(b);
        }
        list.appendChild(r);
      });
    },
  };
}
