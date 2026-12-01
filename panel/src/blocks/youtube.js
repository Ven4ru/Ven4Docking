// youtube: the newest video of a channel by its RSS. opts: {channel: "UC…"}
// state.youtube: [{channel, author, title, published, views, err?}]
import { h, ago } from '../util.js';
import { frame, reason } from './common.js';
import { T } from '../i18n.js';

export function render(el, opts) {
  const f = frame(el, 'youtube', 'YouTube');
  const title = h('div', 'yt-title'), sub = h('div', 'sub');
  f.body.appendChild(title); f.body.appendChild(sub);
  return {
    update(s, errors) {
      if (!opts.channel) { f.error(T('Канал не выбран')); return; }
      const why = reason(s, errors, ['youtube']);
      let x = null;
      (why ? [] : s.youtube || []).forEach((c) => { if (c.channel === opts.channel) x = c; });
      f.error(why || (!x ? T('данные собираются') : x.title ? null : T(x.err || 'нет данных')));
      if (!x || !x.title) return;
      f.lbl.textContent = x.author || 'YouTube';
      title.textContent = x.title;
      sub.textContent = [x.views != null ? x.views + ' ' + T('просм.') : '', x.published ? ago(Math.max(0, s.time - x.published)) : ''].filter(Boolean).join(' · ');
    },
    resize(w, hh) { title.className = 'yt-title' + (hh > 110 ? ' two' : ''); },
  };
}
