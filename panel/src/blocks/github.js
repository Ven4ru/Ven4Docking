// github: last build and release of public repositories. opts: {repos: ["owner/name"]}
// state.github: [{repo, ci?: {status, conclusion, name, branch, time}, release?: {tag, time}, err?}]
import { h, ago } from '../util.js';
import { frame, reason } from './common.js';
import { T } from '../i18n.js';

function ciState(ci) {
  if (!ci) return { cls: 'stale', text: T('сборок нет') };
  if (ci.status !== 'completed') return { cls: 'warn', text: T('собирается') };
  if (ci.conclusion === 'success') return { cls: 'ok', text: T('сборка прошла') };
  if (ci.conclusion === 'failure' || ci.conclusion === 'timed_out') return { cls: 'bad', text: T('сборка упала') };
  return { cls: 'stale', text: T('сборка отменена') };
}

export function render(el, opts) {
  const f = frame(el, 'github', 'GitHub');
  const list = h('div', 'st-list');
  f.body.appendChild(list);
  const repos = opts.repos || [];
  return {
    update(s, errors) {
      if (!repos.length) { f.error(T('Хранилища не выбраны')); return; }
      const why = reason(s, errors, ['github']);
      f.error(why);
      if (why) return;
      list.innerHTML = '';
      (s.github || []).filter((x) => repos.indexOf(x.repo) >= 0).forEach((x) => {
        const c = ciState(x.ci);
        const r = h('div', 'st st-' + c.cls);
        r.appendChild(h('i', 'dot'));
        const tx = h('div', 'st-tx');
        tx.appendChild(h('div', 'nm', x.repo.split('/')[1] || x.repo));
        const when = x.ci && x.ci.time ? ' · ' + ago(Math.max(0, s.time - x.ci.time)) : '';
        tx.appendChild(h('div', 'sub', x.err ? T(x.err) : c.text + (x.ci && x.ci.branch ? ' · ' + x.ci.branch : '') + when));
        r.appendChild(tx);
        if (x.release) r.appendChild(h('div', 'val plain', x.release.tag));
        list.appendChild(r);
      });
    },
  };
}
