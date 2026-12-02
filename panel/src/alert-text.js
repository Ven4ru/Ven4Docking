// Alert → phrase. The agent sends only kinds and numbers.
import { T, TF } from './i18n.js';

export function alertText(a) {
  const v = a.value == null ? '' : Math.round(a.value);
  switch (a.kind) {
    case 'server': return TF('Сервер «{0}» не отвечает', [a.name]);
    case 'temp': return TF(a.target === 'gpu' ? 'Видеокарта: {0} °C' : 'Процессор: {0} °C', [v]);
    case 'disk': return TF('Диск {0} занят на {1} %', [a.target, v]);
    case 'ram': return TF('Память занята на {0} %', [v]);
    case 'status': return a.text ? a.name + ': ' + a.text : TF('{0}: проблема', [a.name]);
    default: return a.name || T('Тревога');
  }
}
