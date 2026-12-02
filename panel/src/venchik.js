// Venchik: a strip of 4 frames moved by transform with steps() (spec 1.2 §9). Pictures: src/venchik/*.webp.
import { h } from './util.js';

const STATES = { sleep: 1, calm: 1, happy: 1, hot: 1, alarm: 1, call: 1 };

export function createVenchik(parent) {
  const box = h('div', 'vk');
  const img = document.createElement('img');
  img.className = 'vk-strip';
  img.alt = '';
  box.appendChild(img);
  parent.appendChild(box);
  let state = '';
  // no picture (an older agent, the PC is off): no empty frame either
  img.addEventListener('error', () => { box.style.visibility = 'hidden'; });
  img.addEventListener('load', () => { box.style.visibility = ''; });
  return {
    el: box,
    set(s) {
      const n = STATES[s] ? s : 'calm';
      if (n === state) return;
      state = n;
      box.className = 'vk vk-' + n;
      img.src = 'venchik/' + n + '.webp';
    },
    /** Side of the square, px. */
    size(px) { box.style.width = box.style.height = Math.round(px) + 'px'; },
  };
}
