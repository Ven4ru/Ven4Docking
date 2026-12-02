// system: when the PC was started, why it was restarted, whether Windows waits for a restart.
// state.system: {boot, reason: {kind, process?, code?, time?}, pending}
import { h, upFmt, pad2 } from '../util.js';
import { frame, reason } from './common.js';
import { T, TF } from '../i18n.js';
import { dayName, shortDate } from '../dates.js';

const KNOWN = {
  'trustedinstaller.exe': 'обновление Windows', 'mousocoreworker.exe': 'обновление Windows', 'usoclient.exe': 'обновление Windows',
  'shutdown.exe': 'команда или программа', 'startmenuexperiencehost.exe': 'меню «Пуск»', 'explorer.exe': 'меню «Пуск»', 'winlogon.exe': 'экран входа',
};

function why(r) {
  switch (r && r.kind) {
    case 'planned': {
      const p = String(r.process || '');
      const k = KNOWN[p.toLowerCase()];
      return k ? T(k) : p ? p : T('обычное выключение');
    }
    case 'crash': return T('синий экран') + (r.code ? ' ' + r.code : '');
    case 'power': return T('отключилось питание или зависание');
    case 'unexpected': return T('выключился неожиданно');
    default: return T('причина неизвестна');
  }
}

export function render(el) {
  const f = frame(el, 'system', T('Перезагрузка'));
  const a = h('div', 'sys-main'), b = h('div', 'sub'), c = h('div', 'sys-pend');
  f.body.appendChild(a); f.body.appendChild(b); f.body.appendChild(c);
  return {
    update(s, errors) {
      const w = reason(s, errors, ['system']);
      f.error(w);
      if (w) return;
      const x = s.system, d = new Date(x.boot * 1000);
      const day = s.time - x.boot < 86400 ? dayName(d, new Date(s.time * 1000)) : shortDate(d);
      a.textContent = day + ', ' + pad2(d.getHours()) + ':' + pad2(d.getMinutes());
      f.aux.textContent = T('вкл. ') + upFmt(Math.max(0, s.time - x.boot));
      b.textContent = TF('Почему: {0}', [why(x.reason)]);
      const bad = x.reason && (x.reason.kind === 'crash' || x.reason.kind === 'power' || x.reason.kind === 'unexpected');
      b.className = bad ? 'sub warn' : 'sub';
      c.textContent = x.pending ? T('Windows ждёт перезагрузки') : '';
    },
    resize(w, hh) { a.style.fontSize = Math.round(Math.max(13, Math.min(hh * 0.2, w * 0.08))) + 'px'; },
  };
}
