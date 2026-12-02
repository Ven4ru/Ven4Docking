// Ring gauge on SVG (stroke-dasharray), for cpu / gpu / ram with opts.style = "ring".
import { h, SVGNS, clamp } from './util.js';

const LEN = 2 * Math.PI * 42;

export function ring(parent) {
  const box = h('div', 'ring-box');
  const svg = document.createElementNS(SVGNS, 'svg');
  svg.setAttribute('viewBox', '0 0 100 100');
  svg.setAttribute('class', 'gauge');
  const circle = (cls) => {
    const c = document.createElementNS(SVGNS, 'circle');
    c.setAttribute('cx', '50'); c.setAttribute('cy', '50'); c.setAttribute('r', '42');
    c.setAttribute('class', cls);
    svg.appendChild(c);
    return c;
  };
  circle('back');
  const fill = circle('fill');
  fill.setAttribute('stroke-dasharray', '0 ' + LEN.toFixed(1));
  const label = h('div', 'ring-lbl num', '–');
  box.appendChild(svg); box.appendChild(label);
  parent.appendChild(box);
  return {
    box,
    set(pct, color, text) {
      const p = clamp(pct == null ? 0 : pct, 0, 100);
      fill.setAttribute('stroke-dasharray', ((LEN * p) / 100).toFixed(1) + ' ' + LEN.toFixed(1));
      fill.style.stroke = color || 'var(--acc)';
      label.textContent = text != null ? text : Math.round(p) + '%';
    },
    size(px) {
      box.style.width = box.style.height = Math.round(px) + 'px';
      label.style.fontSize = Math.round(px * 0.26) + 'px';
      label.style.lineHeight = Math.round(px) + 'px';
    },
  };
}
