// Monitor (1.4) without a page: what the «Стать монитором» button shows for the agent's `monitor` key
// ({available, active, reason}; no key — no module on the PC) and the answers of POST /api/v1/monitor/start.
// Tested by node --test.
import { T } from './i18n.js';

/** After 202 the launcher switches to the monitor screen; no switch within this time — the button comes back. */
export const STARTING_MS = 15000;

const REASONS = {
  no_usb: 'Подключите телефон к ПК кабелем USB',
  no_driver: 'На ПК не установлен драйвер монитора',
  no_module: 'На ПК не установлен модуль «Монитор»',
  busy: 'Монитор уже включён на другом телефоне',
  stopping: 'Монитор ещё выключается — нажмите через пару секунд',
  blocked: 'Монитор запрещён для этого телефона в Ven4Docking на ПК',
  disabled: 'Монитор запрещён для этого телефона в Ven4Docking на ПК',
};

/** Russian (or English) text of a reason from the agent; an unknown reason — a general one. */
export function reasonText(reason) {
  return T(REASONS[reason] || 'Монитор сейчас недоступен');
}

/**
 * The button: {show, busy, text}. mon — state.monitor (or undefined), startingSince — when the button was pressed
 * (0 — not pressed), now — Date.now().
 */
export function buttonView(mon, startingSince, now) {
  if (!mon || typeof mon !== 'object' || mon.active) return { show: false, busy: false, text: '' };
  const starting = startingSince > 0 && now - startingSince < STARTING_MS;
  if (starting) return { show: true, busy: true, text: T('Включаю…') };
  if (!mon.available) return { show: false, busy: false, text: '' };
  return { show: true, busy: false, text: T('Стать монитором') };
}

/**
 * Show the agent's `monitor.error` now? The agent keeps the last failure until the next start, so:
 * first — the first state this page got (an old failure, not news: not shown); armed — this panel's start was
 * accepted (202) and no answer came yet (the same text as before is a new failure then); prev — the error of the
 * previous state.
 */
export function errorNews(err, prev, armed, first) {
  if (!err) return false;
  if (armed) return true;
  return !first && err !== prev;
}

/** The plate for the agent's error: a running mode that ended on its own (wasActive) did not fail to start. */
export function errorText(err, wasActive) {
  return T(wasActive ? 'Монитор выключен: ' : 'Не удалось включить монитор: ') + String(err);
}

/** Reason of a failed POST /api/v1/monitor/start (409 busy, 412 no USB / driver / module). */
export function startError(e) {
  const s = e && e.status;
  const why = e && e.body && (e.body.reason || e.body.error);
  if (s === 409) return reasonText(why === 'stopping' ? 'stopping' : 'busy');
  if (s === 412) return REASONS[why] ? reasonText(why) : T('Нет кабеля USB, драйвера или модуля «Монитор» на ПК');
  if (s === 403) return reasonText('blocked');
  if (s === 404) return reasonText('no_module');
  if (why && REASONS[why]) return reasonText(why);
  return T('Не удалось включить монитор');
}
