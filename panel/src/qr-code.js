// QR code, byte mode, error correction M, versions 1–10 (up to 213 bytes of UTF-8). No libraries, no DOM.

// [data codewords per block, blocks] groups and error-correction codewords per block, level M
const V = [
  null,
  { ec: 10, g: [[16, 1]] }, { ec: 16, g: [[28, 1]] }, { ec: 26, g: [[44, 1]] }, { ec: 18, g: [[32, 2]] }, { ec: 24, g: [[43, 2]] },
  { ec: 16, g: [[27, 4]] }, { ec: 18, g: [[31, 4]] }, { ec: 22, g: [[38, 2], [39, 2]] }, { ec: 22, g: [[36, 3], [37, 2]] }, { ec: 26, g: [[43, 4], [44, 1]] },
];
const ALIGN = [null, [], [6, 18], [6, 22], [6, 26], [6, 30], [6, 34], [6, 22, 38], [6, 24, 42], [6, 26, 46], [6, 28, 50]];

const EXP = [], LOG = [];
for (let i = 0, x = 1; i < 255; i++) { EXP[i] = x; LOG[x] = i; x <<= 1; if (x & 256) x ^= 0x11d; }
const mul = (a, b) => (a && b ? EXP[(LOG[a] + LOG[b]) % 255] : 0);

function utf8(text) {
  const s = unescape(encodeURIComponent(text)), out = [];
  for (let i = 0; i < s.length; i++) out.push(s.charCodeAt(i));
  return out;
}

function ecc(data, n) {
  let gen = [1];
  for (let i = 0; i < n; i++) {
    const next = [];
    for (let k = 0; k <= gen.length; k++) next[k] = (gen[k] || 0) ^ mul(gen[k - 1] || 0, EXP[i]);
    gen = next;
  }
  const rem = data.concat(new Array(n + 1).join('0').split('').map(() => 0));
  for (let i = 0; i < data.length; i++) {
    const c = rem[i];
    if (c) for (let k = 0; k < gen.length; k++) rem[i + k] ^= mul(gen[k], c);
  }
  return rem.slice(data.length);
}

function capacity(v) { return V[v].g.reduce((a, g) => a + g[0] * g[1], 0); }

function codewords(bytes, v) {
  const bits = [];
  const put = (val, n) => { for (let i = n - 1; i >= 0; i--) bits.push((val >> i) & 1); };
  put(4, 4);
  put(bytes.length, v < 10 ? 8 : 16);
  bytes.forEach((b) => put(b, 8));
  const total = capacity(v) * 8;
  put(0, Math.min(4, total - bits.length));
  while (bits.length % 8) bits.push(0);
  for (let pad = 0xec; bits.length < total; pad ^= 0xec ^ 0x11) put(pad, 8);
  const data = [];
  for (let i = 0; i < bits.length; i += 8) data.push(parseInt(bits.slice(i, i + 8).join(''), 2));
  const blocks = [], ecs = [];
  let at = 0;
  V[v].g.forEach((g) => {
    for (let i = 0; i < g[1]; i++) {
      const b = data.slice(at, at + g[0]);
      at += g[0];
      blocks.push(b); ecs.push(ecc(b, V[v].ec));
    }
  });
  const out = [];
  const longest = Math.max.apply(null, blocks.map((b) => b.length));
  for (let i = 0; i < longest; i++) blocks.forEach((b) => { if (i < b.length) out.push(b[i]); });
  for (let i = 0; i < V[v].ec; i++) ecs.forEach((e) => out.push(e[i]));
  return out;
}

const MASKS = [
  (r, c) => (r + c) % 2 === 0, (r) => r % 2 === 0, (r, c) => c % 3 === 0, (r, c) => (r + c) % 3 === 0,
  (r, c) => (Math.floor(r / 2) + Math.floor(c / 3)) % 2 === 0, (r, c) => ((r * c) % 2) + ((r * c) % 3) === 0,
  (r, c) => (((r * c) % 2) + ((r * c) % 3)) % 2 === 0, (r, c) => (((r + c) % 2) + ((r * c) % 3)) % 2 === 0,
];

function bch(val, poly, shift) {
  const top = poly.toString(2).length;
  let d = val << shift;
  while (d.toString(2).length >= top) d ^= poly << (d.toString(2).length - top);
  return (val << shift) | d;
}

function penalty(m) {
  const n = m.length;
  let p = 0, dark = 0;
  const line = (get) => {
    for (let i = 0; i < n; i++) {
      let run = 1, s = '';
      for (let k = 0; k < n; k++) {
        s += get(i, k) ? '1' : '0';
        if (k && get(i, k) === get(i, k - 1)) { run++; if (run === 5) p += 3; else if (run > 5) p++; } else run = 1;
      }
      for (let k = s.indexOf('1011101'); k >= 0; k = s.indexOf('1011101', k + 1)) {
        if (s.substr(k + 7, 4) === '0000' || (k >= 4 && s.substr(k - 4, 4) === '0000')) p += 40;
      }
    }
  };
  line((r, c) => m[r][c]);
  line((c, r) => m[r][c]);
  for (let r = 0; r < n; r++) {
    for (let c = 0; c < n; c++) {
      if (m[r][c]) dark++;
      if (r && c && m[r][c] === m[r - 1][c] && m[r][c] === m[r][c - 1] && m[r][c] === m[r - 1][c - 1]) p += 3;
    }
  }
  return p + Math.floor(Math.abs((dark * 100) / (n * n) - 50) / 5) * 10;
}

/** Matrix of true (dark) / false rows, or null when the text is too long. */
export function qr(text) {
  const bytes = utf8(String(text));
  let v = 1;
  while (v <= 10 && bytes.length > capacity(v) - (v < 10 ? 2 : 3)) v++;
  if (v > 10) return null;
  const n = 17 + 4 * v;
  const base = [], used = [];
  for (let r = 0; r < n; r++) { base.push([]); used.push([]); for (let c = 0; c < n; c++) { base[r][c] = false; used[r][c] = false; } }
  const set = (r, c, d) => { if (r >= 0 && c >= 0 && r < n && c < n) { base[r][c] = d; used[r][c] = true; } };
  [[0, 0], [0, n - 7], [n - 7, 0]].forEach((o) => {
    for (let r = -1; r < 8; r++) {
      for (let c = -1; c < 8; c++) {
        const ring = Math.max(Math.abs(r - 3), Math.abs(c - 3));
        set(o[0] + r, o[1] + c, ring !== 2 && ring < 4);
      }
    }
  });
  ALIGN[v].forEach((r) => ALIGN[v].forEach((c) => {
    if (used[r][c]) return;
    for (let y = -2; y < 3; y++) for (let x = -2; x < 3; x++) set(r + y, c + x, Math.max(Math.abs(y), Math.abs(x)) !== 1);
  }));
  for (let i = 8; i < n - 8; i++) { set(6, i, i % 2 === 0); set(i, 6, i % 2 === 0); }
  set(n - 8, 8, true);
  // places of the format and version bits
  for (let i = 0; i < 9; i++) { if (!used[8][i]) set(8, i, false); if (!used[i][8]) set(i, 8, false); }
  for (let i = 0; i < 8; i++) { if (!used[8][n - 1 - i]) set(8, n - 1 - i, false); if (!used[n - 1 - i][8]) set(n - 1 - i, 8, false); }
  if (v >= 7) {
    const bits = bch(v, 0x1f25, 12);
    for (let i = 0; i < 18; i++) {
      const d = ((bits >> i) & 1) === 1;
      set(Math.floor(i / 3), (i % 3) + n - 11, d); set((i % 3) + n - 11, Math.floor(i / 3), d);
    }
  }
  const words = codewords(bytes, v);
  const bit = (i) => ((words[i >> 3] || 0) >> (7 - (i & 7))) & 1;
  let best = null;
  MASKS.forEach((mask, k) => {
    const m = base.map((r) => r.slice());
    let i = 0, up = true;
    for (let c = n - 1; c > 0; c -= 2) {
      if (c === 6) c--;
      for (let s = 0; s < n; s++) {
        const r = up ? n - 1 - s : s;
        for (let x = 0; x < 2; x++) {
          if (used[r][c - x]) continue;
          const d = i < words.length * 8 ? bit(i) === 1 : false;
          i++;
          m[r][c - x] = mask(r, c - x) ? !d : d;
        }
      }
      up = !up;
    }
    // level M = 00
    const f = bch(k, 0x537, 10) ^ 0x5412;
    for (let b = 0; b < 15; b++) {
      const d = ((f >> b) & 1) === 1;
      if (b < 6) m[b][8] = d; else if (b < 8) m[b + 1][8] = d; else m[n - 15 + b][8] = d;
      if (b < 8) m[8][n - 1 - b] = d; else if (b < 9) m[8][7] = d; else m[8][14 - b] = d;
    }
    m[n - 8][8] = true;
    const p = penalty(m);
    if (!best || p < best.p) best = { p, m };
  });
  return best.m;
}
