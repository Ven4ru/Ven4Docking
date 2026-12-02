// Accent from the album cover: kept only when it is readable on the theme's background (≥ 3:1).

export function parseHex(c) {
  const m = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(String(c || ''));
  return m ? [parseInt(m[1], 16), parseInt(m[2], 16), parseInt(m[3], 16)] : null;
}
function hex(c) { return '#' + c.map((x) => (x < 16 ? '0' : '') + Math.round(x).toString(16)).join(''); }

export function luminance(c) {
  const f = (x) => { const v = x / 255; return v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4); };
  return 0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2]);
}
export function contrast(a, b) {
  const x = luminance(a), y = luminance(b);
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}

/** {acc, on} for a cover accent on a background, lightened or darkened until it is readable; null when it cannot be. */
export function accentOn(accent, bg) {
  const a = parseHex(accent), b = parseHex(bg);
  if (!a || !b) return null;
  const to = luminance(b) < 0.4 ? 255 : 0;
  for (let k = 0; k <= 0.7; k += 0.1) {
    const c = a.map((x) => Math.round(x + (to - x) * k));
    if (contrast(c, b) >= 3) return { acc: hex(c), on: contrast(c, [11, 13, 18]) >= contrast(c, [255, 255, 255]) ? '#0b0d12' : '#ffffff' };
  }
  return null;
}
