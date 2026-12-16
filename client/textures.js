// Процедурные текстуры 64×64 в ретро-стиле: рисуются кодом при загрузке, ничего не скачивается.
import * as THREE from 'three';

let seed = 1;
const rand = () => { seed = (seed * 16807) % 2147483647; return (seed - 1) / 2147483646; };
const clamp = (v) => Math.max(0, Math.min(255, v | 0));

function canvas(n = 64) {
  const c = document.createElement('canvas');
  c.width = c.height = n;
  return c;
}

// Заполняет пиксели функцией f(x,y) -> [r,g,b]
function pix(n, f) {
  const c = canvas(n), g = c.getContext('2d'), img = g.createImageData(n, n);
  for (let y = 0; y < n; y++) for (let x = 0; x < n; x++) {
    const [r, gg, b] = f(x, y), o = (y * n + x) * 4;
    img.data[o] = clamp(r); img.data[o + 1] = clamp(gg); img.data[o + 2] = clamp(b); img.data[o + 3] = 255;
  }
  g.putImageData(img, 0, 0);
  return c;
}
const noise = (a) => (rand() - 0.5) * a;

const GEN = {
  grass: () => pix(64, () => { const v = noise(40); return [70 + v, 112 + v + noise(20), 44 + v * 0.5]; }),
  leaves: () => pix(64, (x, y) => { const v = noise(70); const d = ((x * 7 + y * 13) % 11 < 2) ? -30 : 0; return [44 + v + d, 86 + v + d, 36 + v * 0.4]; }),
  hedge: () => pix(64, (x, y) => { const v = noise(60); const d = ((x * 5 + y * 3) % 9 < 2) ? -25 : 10; return [40 + v + d, 92 + v + d, 40 + v * 0.4]; }),
  cobble: () => pix(64, (x, y) => {
    const row = Math.floor(y / 8), off = row % 2 ? 4 : 0, cx = (x + off) % 8, cy = y % 8;
    const edge = cx === 0 || cy === 0;
    const s = ((Math.floor((x + off) / 8) * 31 + row * 17) % 7) * 6;
    const v = noise(18);
    return edge ? [62 + v, 60 + v, 58 + v] : [118 + s + v, 114 + s + v, 108 + s + v];
  }),
  path: () => pix(64, () => { const v = noise(36); return [168 + v, 150 + v, 112 + v * 0.8]; }),
  brick: () => pix(64, (x, y) => {
    const row = Math.floor(y / 8), off = row % 2 ? 8 : 0, bx = (x + off) % 16, by = y % 8;
    if (bx === 0 || by === 0) return [150 + noise(10), 142 + noise(10), 128];
    const t = ((Math.floor((x + off) / 16) * 13 + row * 7) % 5) * 7, v = noise(22);
    return [140 + t + v, 62 + t * 0.4 + v, 46 + v];
  }),
  plaster: () => pix(64, () => { const v = noise(14); return [214 + v, 204 + v, 178 + v]; }),
  ceiling: () => pix(64, () => { const v = noise(10); return [222 + v, 220 + v, 212 + v]; }),
  wallpaper: () => pix(64, (x, y) => {
    const stripe = (x % 16) < 8;
    const dot = ((x % 16) === 12 && (y % 8) === 4) || ((x % 16) === 4 && (y % 8) === 0);
    const v = noise(8);
    if (dot) return [196, 170, 96];
    return stripe ? [116 + v, 38 + v, 40 + v] : [134 + v, 50 + v, 50 + v];
  }),
  wood: () => pix(64, (x, y) => {
    const plank = Math.floor(x / 8), cut = (y + plank * 23) % 64 === 0;
    if (x % 8 === 0 || cut) return [70, 44, 24];
    const t = (plank * 37 % 5) * 8, grain = Math.sin((y + plank * 9) * 0.7 + x) * 6, v = noise(10);
    return [150 + t + grain + v, 98 + t * 0.6 + grain + v, 56 + grain * 0.5 + v];
  }),
  woodDark: () => pix(64, (x, y) => { const g = Math.sin(y * 0.9 + Math.sin(x * 0.3) * 2) * 8, v = noise(10); return [86 + g + v, 52 + g + v, 30 + v]; }),
  tile: () => pix(64, (x, y) => { const c = ((x >> 4) + (y >> 4)) % 2, v = noise(8); const e = x % 16 === 0 || y % 16 === 0; if (e) return [90, 90, 90]; return c ? [220 + v, 218 + v, 210 + v] : [52 + v, 56 + v, 64 + v]; }),
  marble: () => pix(64, (x, y) => {
    const c = ((x >> 5) + (y >> 5)) % 2, vein = Math.abs(Math.sin(x * 0.18 + Math.sin(y * 0.11) * 3)) < 0.08 ? -40 : 0, v = noise(10);
    const e = x % 32 === 0 || y % 32 === 0;
    if (e) return [120, 116, 108];
    return c ? [214 + vein + v, 210 + vein + v, 200 + vein + v] : [170 + vein + v, 160 + vein + v, 150 + vein + v];
  }),
  stone: () => pix(64, (x, y) => {
    const row = Math.floor(y / 16), off = row % 2 ? 16 : 0, bx = (x + off) % 32, by = y % 16;
    if (bx === 0 || by === 0) return [110, 106, 98];
    const v = noise(16), t = ((Math.floor((x + off) / 32) + row) % 3) * 6;
    return [184 + t + v, 178 + t + v, 162 + t + v];
  }),
  concrete: () => pix(64, (x, y) => { const v = noise(20); const e = y % 32 === 0 ? -30 : 0; return [128 + v + e, 128 + v + e, 124 + v + e]; }),
  roof: () => pix(64, (x, y) => {
    const row = Math.floor(y / 8), off = row % 2 ? 4 : 0, e = (x + off) % 8 === 0 || y % 8 === 7;
    const v = noise(14);
    return e ? [34, 34, 40] : [70 + v, 72 + v, 84 + v];
  }),
  crate: () => pix(64, (x, y) => {
    const b = x < 5 || y < 5 || x > 58 || y > 58 || Math.abs(x - y) < 4 || Math.abs(x + y - 63) < 4;
    const v = noise(14), g = Math.sin(y * 0.8) * 5;
    if (x === 0 || y === 0 || x === 63 || y === 63) return [60, 40, 20];
    return b ? [128 + v, 88 + v, 44 + v] : [176 + v + g, 132 + v + g, 70 + v];
  }),
  metal: () => pix(64, (x, y) => { const v = noise(10); const e = (y % 32 === 0) ? -40 : 0; return [70 + v + e, 92 + v + e, 104 + v + e]; }),
  water: () => pix(64, (x, y) => { const w = Math.sin(x * 0.4 + Math.sin(y * 0.3) * 2) * 14; return [40 + w, 90 + w, 130 + w]; }),
  shelf: () => pix(64, (x, y) => {
    if (y % 16 < 2) return [70, 44, 24];
    const book = Math.floor(x / 4) + Math.floor(y / 16) * 5;
    const cols = [[120, 30, 30], [30, 60, 110], [40, 90, 40], [150, 120, 50], [90, 40, 90], [60, 50, 40]];
    const c = cols[(book * 7) % cols.length];
    const e = x % 4 === 0 ? -30 : 0, top = y % 16 < 4 && (book % 3 === 0) ? 1 : 0;
    if (top) return [40, 28, 18];
    return [c[0] + e, c[1] + e, c[2] + e];
  }),
  bark: () => pix(64, (x, y) => { const g = ((x * 3 + Math.sin(y * 0.4) * 4) % 8 < 2) ? -20 : 0, v = noise(14); return [92 + g + v, 66 + g + v, 42 + v]; }),
  brass: () => pix(64, () => { const v = noise(20); return [196 + v, 160 + v, 70]; }),
  bed: () => pix(64, (x, y) => { const v = noise(8); return y < 16 ? [230 + v, 230 + v, 225] : [120 + v, 40 + v, 50 + v]; }),
  painting: () => pix(64, (x, y) => {
    if (x < 4 || y < 4 || x > 59 || y > 59) return [170, 130, 50];
    const sky = y < 34; const hill = y > 34 + Math.sin(x * 0.15) * 6;
    const v = noise(14);
    return sky ? [120 + v, 150 + v, 190 + v] : hill ? [60 + v, 100 + v, 50 + v] : [150 + v, 140 + v, 90 + v];
  }),
  painting2: () => pix(64, (x, y) => {
    if (x < 4 || y < 4 || x > 59 || y > 59) return [170, 130, 50];
    const d = Math.hypot(x - 32, y - 26), v = noise(10);
    if (d < 10) return [200 + v, 170 + v, 140 + v];
    if (y > 40 && Math.abs(x - 32) < 14) return [40 + v, 40 + v, 70 + v];
    return [70 + v, 30 + v, 30 + v];
  }),
};

const cache = {};
export function texture(name) {
  if (cache[name]) return cache[name];
  seed = 1 + [...name].reduce((a, c) => a * 31 + c.charCodeAt(0), 7) % 100000;
  const gen = GEN[name] || GEN.plaster;
  const t = new THREE.CanvasTexture(gen());
  t.wrapS = t.wrapT = THREE.RepeatWrapping;
  t.magFilter = THREE.NearestFilter;
  t.minFilter = THREE.NearestMipmapLinearFilter;
  t.anisotropy = 1;
  t.colorSpace = THREE.NoColorSpace;
  cache[name] = t;
  return t;
}
export const MATERIAL_NAMES = Object.keys(GEN);
