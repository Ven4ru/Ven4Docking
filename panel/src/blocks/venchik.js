// venchik: the mascot whose mood is the mood of the alerts. opts: {caption: true}
import { h } from '../util.js';
import { createVenchik } from '../venchik.js';
import { T } from '../i18n.js';

const SAY = { sleep: 'Тихо, сплю', calm: 'Всё спокойно', happy: 'Хорошая музыка!', hot: 'Что-то жарко', alarm: 'Нужна помощь!', call: 'Тсс, идёт звонок' };

export function render(el, opts, ctx) {
  const card = h('div', 'card blk blk-venchik');
  const vk = createVenchik(card);
  const cap = h('div', 'vk-cap');
  if (opts.caption !== false) card.appendChild(cap);
  el.appendChild(card);
  return {
    update() {
      const m = ctx.mood();
      vk.set(m);
      cap.textContent = T(SAY[m]);
    },
    resize(w, hh) { vk.size(Math.max(24, Math.min(w - 12, hh - (opts.caption !== false ? 34 : 12)))); },
  };
}
