// Процедурные текстуры 128×128: рисуются кодом при загрузке, ничего не скачивается.
// Шум периодический (тайлится без швов), с мипмапами и анизотропной фильтрацией.
import * as THREE from 'three';

const N = 128;

// Детерминированный хэш координат в [0,1)
const hash = (x, y, s) => {
  let h = (Math.imul(x | 0, 374761393) + Math.imul(y | 0, 668265263) + Math.imul(s | 0, 982451653)) | 0;
  h = Math.imul(h ^ (h >>> 13), 1274126177);
  h ^= h >>> 16;
  return (h >>> 0) / 4294967295;
};
const mod = (a, p) => ((a % p) + p) % p;

// Периодический value-noise: Px, Py — период в ячейках решётки
function vn(x, y, Px, Py, s) {
  const xi = Math.floor(x), yi = Math.floor(y);
  const xf = x - xi, yf = y - yi;
  const u = xf * xf * (3 - 2 * xf), v = yf * yf * (3 - 2 * yf);
  const x0 = mod(xi, Px), y0 = mod(yi, Py), x1 = (x0 + 1) % Px, y1 = (y0 + 1) % Py;
  const a = hash(x0, y0, s), b = hash(x1, y0, s), c = hash(x0, y1, s), d = hash(x1, y1, s);
  return a + (b - a) * u + (c - a) * v + (a - b - c + d) * u * v;
}
// fbm по пикселю (0..N). Px, Py — сколько «пятен» по каждой оси на всю текстуру.
function fbm(px, py, Px, Py, s, oct = 4) {
  let sum = 0, amp = 0.5, tot = 0, f = 1;
  for (let i = 0; i < oct; i++) {
    sum += amp * vn((px / N) * Px * f, (py / N) * Py * f, Px * f, Py * f, s + i * 17);
    tot += amp; amp *= 0.5; f *= 2;
  }
  return sum / tot;
}
const grain = (x, y, s, a) => (hash(x, y, s) - 0.5) * a;
const mix = (a, b, t) => a + (b - a) * t;
const clamp = (v) => Math.max(0, Math.min(255, v));
// тёплый оттенок серого (камень, штукатурка)
const tint = (v, w = 1) => [v, v * (1 - 0.04 * w), v * (1 - 0.1 * w)];

function paint(f) {
  const c = document.createElement('canvas');
  c.width = c.height = N;
  const g = c.getContext('2d'), img = g.createImageData(N, N), d = img.data;
  for (let y = 0; y < N; y++) for (let x = 0; x < N; x++) {
    const [r, gg, b] = f(x, y), o = (y * N + x) * 4;
    d[o] = clamp(r); d[o + 1] = clamp(gg); d[o + 2] = clamp(b); d[o + 3] = 255;
  }
  g.putImageData(img, 0, 0);
  return c;
}

const GEN = {
  grass: () => paint((x, y) => {
    const m = fbm(x, y, 4, 4, 1) - 0.5, blade = grain(x, y, 2, 30);
    const dirt = Math.max(0, fbm(x, y, 12, 12, 3) - 0.6) * 3.4;
    return [mix(84 + m * 46 + blade * 0.5, 122, dirt), mix(124 + m * 34 + blade, 104, dirt), mix(48 + m * 20, 62, dirt)];
  }),
  leaves: () => paint((x, y) => {
    const r = fbm(x, y, 12, 12, 141) - 0.5, spot = hash(x, y, 142) > 0.92 ? -26 : 0;
    const v = r * 100 + spot;
    return [48 + v * 0.5, 98 + v, 40 + v * 0.4];
  }),
  hedge: () => paint((x, y) => {
    const r = fbm(x, y, 24, 24, 151) - 0.5, v = r * 90 + grain(x, y, 152, 22);
    return [42 + v * 0.45, 96 + v, 42 + v * 0.35];
  }),
  cobble: () => paint((x, y) => {
    const row = Math.floor(y / 11), off = (row % 2) * 8;
    const cx = Math.floor((x + off) / 16), lx = (x + off) % 16, ly = y % 11;
    const id = hash(cx, row, 5), edge = Math.min(lx, 15 - lx, ly, 10 - ly);
    const g = fbm(x, y, 16, 16, 9) - 0.5;
    if (edge < 1.2) return tint(58 + g * 24);
    const v = (120 + id * 52) * (0.9 + Math.min(1, edge / 3) * 0.1) + g * 60 + grain(x, y, 4, 16);
    return tint(v, 0.8);
  }),
  path: () => paint((x, y) => {
    const g = fbm(x, y, 12, 12, 161) - 0.5, p = hash(x, y, 162);
    const pb = p > 0.985 ? 46 : p < 0.03 ? -46 : 0;
    const v = 170 + g * 64 + pb + grain(x, y, 163, 20);
    return [v, v * 0.9, v * 0.7];
  }),
  brick: () => paint((x, y) => {
    const row = Math.floor(y / 12), off = (row % 2) * 16;
    const bx = (x + off) % 32, by = y % 12, id = hash(Math.floor((x + off) / 32), row, 7);
    const g = fbm(x, y, 16, 16, 11) - 0.5;
    if (bx < 2 || by < 2) return tint(164 + g * 40 + grain(x, y, 6, 20), 0.6);
    const edge = Math.min(bx, 31 - bx, by, 11 - by) < 3 ? 0.82 : 1;
    const v = (134 + id * 36) * (1 + g * 0.36) * edge + grain(x, y, 8, 22);
    return [v, v * 0.42 + g * 10, v * 0.33];
  }),
  plaster: () => paint((x, y) => {
    const g = fbm(x, y, 4, 4, 21) - 0.5, pit = hash(x, y, 23) > 0.993 ? -30 : 0;
    const v = 212 + g * 28 + grain(x, y, 24, 6) + pit;
    return tint(v, 0.7);
  }),
  ceiling: () => paint((x, y) => {
    const g = fbm(x, y, 4, 4, 26) - 0.5;
    const v = 226 + g * 14 + grain(x, y, 27, 5);
    return [v, v * 0.99, v * 0.95];
  }),
  wallpaper: () => paint((x, y) => {
    const g = fbm(x, y, 8, 8, 31) - 0.5, k = 1 + g * 0.45 + grain(x, y, 33, 0.1);
    const u = (x % 32) - 16, v = (y % 32) - 16, d = Math.abs(u) + Math.abs(v);
    if (d < 7) return [150 * k, 116 * k, 66 * k];
    const stripe = x % 32 < 16 ? 1 : 0.92;
    return [120 * k * stripe, 34 * k * stripe, 38 * k * stripe];
  }),
  wood: () => paint((x, y) => {
    const plank = Math.floor(x / 32), lx = x % 32, id = hash(plank, 0, 41);
    const streak = fbm(x, y, 16, 2, 42 + plank, 3) - 0.5;   // длинные волокна вдоль доски
    const v = streak * 96 + (id - 0.5) * 24;
    const seam = lx < 2 ? 0.5 : 1;
    return [(170 + v) * seam, (116 + v * 0.66) * seam, (66 + v * 0.42) * seam];
  }),
  woodDark: () => paint((x, y) => {
    const plank = Math.floor(x / 32), lx = x % 32, id = hash(plank, 1, 43);
    const streak = fbm(x, y, 16, 2, 44 + plank, 3) - 0.5;
    const v = streak * 80 + (id - 0.5) * 20;
    const seam = lx < 2 ? 0.45 : 1;
    return [(100 + v) * seam, (62 + v * 0.6) * seam, (36 + v * 0.36) * seam];
  }),
  tile: () => paint((x, y) => {
    const cx = Math.floor(x / 32), cy = Math.floor(y / 32), lx = x % 32, ly = y % 32;
    const g = fbm(x, y, 4, 4, 51) - 0.5;
    if (lx < 2 || ly < 2) return tint(124 + g * 18, 0.4);
    const light = (cx + cy) % 2 === 0;
    const v = (light ? 226 : 58) + g * (light ? 24 : 12) + grain(x, y, 52, 8);
    return light ? [v, v * 0.98, v * 0.94] : [v * 0.86, v * 0.92, v];
  }),
  marble: () => paint((x, y) => {
    const cx = Math.floor(x / 64), cy = Math.floor(y / 64), lx = x % 64, ly = y % 64;
    if (lx < 2 || ly < 2) return [120, 116, 108];
    const r = fbm(x, y, 3, 3, 61, 4), vein = 1 - Math.abs(r * 2 - 1);
    const base = (cx + cy) % 2 ? 222 : 202;
    const v = base - Math.pow(vein, 14) * 70 + (fbm(x, y, 8, 8, 62) - 0.5) * 14;
    return [v, v * 0.985, v * 0.955];
  }),
  stone: () => paint((x, y) => {
    const row = Math.floor(y / 32), off = (row % 2) * 32, bx = (x + off) % 64, by = y % 32;
    if (bx < 2 || by < 2) return tint(118 + (fbm(x, y, 6, 6, 72) - 0.5) * 30, 0.6);
    const id = hash(Math.floor((x + off) / 64), row, 71);
    const g = fbm(x, y, 6, 6, 73) - 0.5;
    return tint(196 + (id - 0.5) * 34 + g * 56 + grain(x, y, 74, 10), 0.8);
  }),
  concrete: () => paint((x, y) => {
    const g = fbm(x, y, 6, 6, 81) - 0.5, seam = y % 32 < 1 ? -22 : 0, pit = hash(x, y, 82) > 0.99 ? -40 : 0;
    const v = 134 + g * 44 + grain(x, y, 83, 12) + seam + pit;
    return [v, v * 0.99, v * 0.96];
  }),
  roof: () => paint((x, y) => {
    const row = Math.floor(y / 12), off = (row % 2) * 8, bx = (x + off) % 16, by = y % 12;
    const id = hash(Math.floor((x + off) / 16), row, 91), g = fbm(x, y, 8, 8, 92) - 0.5;
    if (bx < 1 || by > 10) return [40 + g * 10, 38 + g * 10, 46 + g * 10];
    const v = 74 + id * 26 + g * 30;
    return [v * 0.95, v * 0.97, v * 1.08];
  }),
  crate: () => paint((x, y) => {
    if (x < 6 || y < 6 || x > 121 || y > 121) return [92, 60, 30];
    const seam = y % 26 < 2;
    const g = fbm(x, y, 2, 16, 101) - 0.5, grainV = grain(x, y, 102, 14);
    let v = 172 + g * 60 + grainV;
    if (seam) v *= 0.55;
    if (Math.abs(x - y) < 4 || Math.abs(x + y - 127) < 4) v *= 0.7;
    return [v, v * 0.73, v * 0.4];
  }),
  metal: () => paint((x, y) => {
    const s = (hash(0, y, 111) - 0.5) * 16, seam = y % 42 < 1.5 ? -30 : 0;
    const rust = Math.max(0, (fbm(x, y, 4, 4, 113) - 0.5) * 2 - 0.1);
    const r = 92 + s + seam, g = 104 + s + seam, b = 116 + s + seam;
    return [mix(r, 128, rust), mix(g, 74, rust), mix(b, 44, rust)];
  }),
  water: () => paint((x, y) => {
    const w = Math.sin((x / N) * Math.PI * 6 + (fbm(x, y, 6, 2, 121) - 0.5) * 9);
    return [40 + w * 8, 96 + w * 14, 132 + w * 18];
  }),
  shelf: () => paint((x, y) => {
    if (y % 32 < 4) return tint(96 + (fbm(x, y, 8, 2, 131) - 0.5) * 20, 0.8);
    const cxB = Math.floor(x / 9), cyB = Math.floor(y / 32), id = hash(cxB, cyB, 122);
    const cols = [[124, 32, 32], [34, 64, 116], [44, 96, 44], [156, 124, 52], [96, 44, 96], [64, 54, 42], [150, 140, 120]];
    const c = cols[Math.floor(id * cols.length) % cols.length];
    const e = x % 9 < 1 ? 0.6 : 1, g = 1 + (fbm(x, y, 16, 4, 123) - 0.5) * 0.3;
    return [c[0] * e * g, c[1] * e * g, c[2] * e * g];
  }),
  bark: () => paint((x, y) => {
    const r = fbm(x, y, 16, 3, 132) - 0.5, v = 92 + r * 80 + grain(x, y, 133, 10);
    return [v * 1.05, v * 0.8, v * 0.6];
  }),
  brass: () => paint((x, y) => {
    const v = 196 + (fbm(x, y, 6, 6, 171) - 0.5) * 60;
    return [v, v * 0.8, v * 0.36];
  }),
  bed: () => paint((x, y) => {
    const g = fbm(x, y, 6, 6, 181) - 0.5;
    if (y < 40) { const v = 232 + g * 30 + grain(x, y, 182, 5); return [v, v, v * 0.96]; }
    const k = 0.8 + g * 0.4;
    return [122 * k, 42 * k, 52 * k];
  }),
  painting: () => paint((x, y) => {
    if (x < 6 || y < 6 || x > 121 || y > 121) return [170, 130, 50];
    const g = fbm(x, y, 4, 4, 191) - 0.5, horizon = 74 + Math.sin((x / N) * Math.PI * 4) * 8;
    if (y < horizon) return [120 + g * 40, 150 + g * 30, 196 + g * 20];
    if (y < 100) return [70 + g * 40, 110 + g * 30, 60 + g * 20];
    return [150 + g * 40, 140 + g * 30, 96 + g * 20];
  }),
  painting2: () => paint((x, y) => {
    if (x < 6 || y < 6 || x > 121 || y > 121) return [170, 130, 50];
    const d = Math.hypot(x - 64, y - 52), g = fbm(x, y, 4, 4, 201) - 0.5;
    if (d < 22) return [200 + g * 30, 170 + g * 30, 140 + g * 20];
    if (y > 80 && Math.abs(x - 64) < 28) return [40 + g * 20, 40 + g * 20, 70 + g * 20];
    return [70 + g * 40, 30 + g * 20, 30 + g * 20];
  }),
};

const cache = {};
export function texture(name) {
  if (cache[name]) return cache[name];
  const gen = GEN[name] || GEN.plaster;
  const t = new THREE.CanvasTexture(gen());
  t.wrapS = t.wrapT = THREE.RepeatWrapping;
  t.magFilter = THREE.LinearFilter;
  t.minFilter = THREE.LinearMipmapLinearFilter;
  t.anisotropy = 8;
  t.colorSpace = THREE.NoColorSpace;
  cache[name] = t;
  return t;
}
export const MATERIAL_NAMES = Object.keys(GEN);
