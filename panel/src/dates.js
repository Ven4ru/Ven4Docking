// Dates in the panel's language.
import { T, isEn } from './i18n.js';

const DAYS = ['воскресенье', 'понедельник', 'вторник', 'среда', 'четверг', 'пятница', 'суббота'];
const MONTHS = ['января', 'февраля', 'марта', 'апреля', 'мая', 'июня', 'июля', 'августа', 'сентября', 'октября', 'ноября', 'декабря'];
const SHORT = ['янв', 'фев', 'мар', 'апр', 'мая', 'июн', 'июл', 'авг', 'сен', 'окт', 'ноя', 'дек'];

/** "Среда, 2 декабря" / "Wednesday, December 2" */
export function dateText(d) {
  const day = T(DAYS[d.getDay()]);
  const tail = isEn() ? T(MONTHS[d.getMonth()]) + ' ' + d.getDate() : d.getDate() + ' ' + MONTHS[d.getMonth()];
  return day.charAt(0).toUpperCase() + day.slice(1) + ', ' + tail;
}

/** "2 дек" / "Dec 2" */
export function shortDate(d) {
  return isEn() ? T(SHORT[d.getMonth()]) + ' ' + d.getDate() : d.getDate() + ' ' + SHORT[d.getMonth()];
}

/** "Сегодня", "Завтра" or "Пт, 4 дек" */
export function dayName(d, now) {
  const day = (x) => Math.round(new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime() / 86400000);
  const diff = day(d) - day(now);
  if (diff === 0) return T('Сегодня');
  if (diff === 1) return T('Завтра');
  if (diff === -1) return T('Вчера');
  const n = T(DAYS[d.getDay()]);
  return n.charAt(0).toUpperCase() + n.slice(1) + ', ' + shortDate(d);
}
