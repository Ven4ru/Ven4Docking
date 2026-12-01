// status: files of status.d on the PC. opts: {ids: []} (empty — all). state.status: [{id, title, state, value?, text?, ts}]
import { h, ago } from '../util.js';
import { frame, reason } from './common.js';
import { T } from '../i18n.js';

const RANK = { bad: 0, warn: 1, ok: 2, stale: 3 };

export function render(el, opts) {
  const f = frame(el, 'status', T('Состояние'));
  const list = h('div', 'st-list');
  f.body.appendChild(list);
  const ids = opts.ids || [];

  function fit() {
    const rows = list.children, room = f.body.clientHeight;
    let hidden = 0;
    for (let i = 0; i < rows.length; i++) rows[i].style.display = '';
    for (let i = rows.length - 1; i > 0 && list.scrollHeight > room + 1; i--) { rows[i].style.display = 'none'; hidden++; }
    f.aux.textContent = hidden ? T('ещё ') + hidden : '';
  }

  return {
    update(s, errors) {
      const why = reason(s, errors, ['status']);
      f.error(why);
      if (why) return;
      const items = (s.status || []).filter((x) => !ids.length || ids.indexOf(x.id) >= 0)
        .slice().sort((a, b) => (RANK[a.state] - RANK[b.state]) || (a.title < b.title ? -1 : 1));
      list.innerHTML = '';
      if (!items.length) list.appendChild(h('div', 'empty', T('Файлов состояния нет')));
      items.forEach((x) => {
        const r = h('div', 'st st-' + (RANK[x.state] != null ? x.state : 'stale'));
        r.appendChild(h('i', 'dot'));
        const tx = h('div', 'st-tx');
        tx.appendChild(h('div', 'nm', x.title));
        const sub = x.state === 'stale' ? T('нет данных') + ' · ' + ago(Math.max(0, s.time - x.ts)) : x.text;
        if (sub) tx.appendChild(h('div', 'sub', sub));
        r.appendChild(tx);
        if (x.value) r.appendChild(h('div', 'val num', x.value));
        list.appendChild(r);
      });
      fit();
    },
    resize() { fit(); },
  };
}
