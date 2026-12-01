// calendar: events from the user's ICS links (read by the PC). opts: {days: 2, max: 5}
// state.calendar: {items: [{title, start, end, allDay, source, location?}], err?}; an empty title — «Занято».
import { h, pad2 } from '../util.js';
import { frame, reason } from './common.js';
import { T } from '../i18n.js';
import { dayName } from '../dates.js';

const hm = (t) => { const d = new Date(t * 1000); return pad2(d.getHours()) + ':' + pad2(d.getMinutes()); };

export function render(el, opts) {
  const f = frame(el, 'calendar', T('Календарь'));
  const list = h('div', 'cal');
  f.body.appendChild(list);
  const days = Math.max(1, Math.min(14, opts.days | 0 || 2)), max = Math.max(1, Math.min(20, opts.max | 0 || 5));

  function fit() {
    const rows = list.children;
    for (let i = 0; i < rows.length; i++) rows[i].style.display = '';
    for (let i = rows.length - 1; i > 0 && list.scrollHeight > f.body.clientHeight + 1; i--) rows[i].style.display = 'none';
    // a day without visible events is not shown
    for (let i = 0; i < rows.length; i++) {
      if (rows[i].className === 'cal-day' && (!rows[i + 1] || rows[i + 1].style.display === 'none')) rows[i].style.display = 'none';
    }
  }

  return {
    update(s, errors) {
      const why = reason(s, errors, ['calendar']);
      f.error(why);
      if (why) return;
      const now = new Date(s.time * 1000);
      const edge = new Date(now.getFullYear(), now.getMonth(), now.getDate() + days).getTime() / 1000;
      const items = (s.calendar.items || []).filter((e) => e.end > s.time || e.start >= s.time).filter((e) => e.start < edge).slice(0, max);
      f.aux.textContent = s.calendar.err ? '!' : '';
      list.innerHTML = '';
      if (!items.length) list.appendChild(h('div', 'empty', s.calendar.err ? T(s.calendar.err) : T('Событий нет')));
      let last = '';
      items.forEach((e) => {
        const day = dayName(new Date(Math.max(e.start, s.time) * 1000), now);
        if (day !== last) { last = day; list.appendChild(h('div', 'cal-day', day)); }
        const r = h('div', 'cal-ev' + (e.start <= s.time && !e.allDay ? ' now' : ''));
        r.appendChild(h('span', 'tm num', e.allDay ? T('весь день') : hm(e.start)));
        const tx = h('div', 'tx');
        tx.appendChild(h('div', 'nm', e.title || T('Занято')));
        const sub = [e.allDay ? '' : T('до ') + hm(e.end), e.location].filter(Boolean).join(' · ');
        if (sub) tx.appendChild(h('div', 'sub', sub));
        r.appendChild(tx);
        list.appendChild(r);
      });
      fit();
    },
    resize() { fit(); },
  };
}
