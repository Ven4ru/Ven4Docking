// guest: one tap hides the private blocks, holding for 2 s brings them back.
import { h } from '../util.js';
import { press } from './common.js';
import { T } from '../i18n.js';

const HOLD_MS = 2000;
const EYE = '<svg viewBox="0 0 24 24"><path d="M12 5C6 5 2 12 2 12s4 7 10 7 10-7 10-7-4-7-10-7zm0 11.5A4.5 4.5 0 1 1 12 7a4.5 4.5 0 0 1 0 9.500zm0-2.200A2.300 2.300 0 1 0 12 9.700a2.300 2.300 0 0 0 0 4.600z"/></svg>';
const LOCK = '<svg viewBox="0 0 24 24"><path d="M12 2a5 5 0 0 0-5 5v3H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-8a2 2 0 0 0-2-2h-1V7a5 5 0 0 0-5-5zM9 10V7a3 3 0 0 1 6 0v3z"/></svg>';

export function render(el, opts, ctx) {
  const on = ctx.guest.on();
  const card = h('div', 'card blk blk-guest' + (on ? ' on' : ''));
  card.setAttribute('role', 'button');
  const ic = h('div', 'ic');
  ic.innerHTML = on ? LOCK : EYE;
  const cap = h('div', 'cap', on ? T('Гость') : T('Спрятать'));
  card.appendChild(ic); card.appendChild(cap);
  el.appendChild(card);
  let timer = null, long = false;
  press(card, {
    start() {
      long = false;
      if (!on) return;
      card.className += ' holding';
      timer = setTimeout(() => { long = true; ctx.setGuest(false); }, HOLD_MS);
    },
    end(cancelled) {
      clearTimeout(timer);
      card.className = card.className.replace(' holding', '');
      if (cancelled || long) return;
      if (on) cap.textContent = T('Удерживайте 2 с'); else ctx.setGuest(true);
    },
  });
  return { update() {}, resize(w, hh) { cap.style.display = hh < 60 ? 'none' : ''; }, destroy() { clearTimeout(timer); } };
}
