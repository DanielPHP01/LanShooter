// Проверка карты: спавны помещаются, маршруты ботов проходимы, план этажей в PNG (tools/out/plan.png).
import fs from 'fs';
import zlib from 'zlib';
import { MAP } from '../shared/map_mansion.js';
import { World } from '../shared/world.js';
import { Nav } from '../server/nav.js';
import { HW, STAND_H, newBody, moveBody, K } from '../shared/movement.js';

const t0 = Date.now();
const w = new World(MAP.boxes);
const seeds = [...MAP.spawns[0], ...MAP.spawns[1]];
const nav = new Nav(w, MAP.bounds, seeds);
console.log(`коробок ${MAP.boxes.length}, узлов навигации ${nav.nodes.length}, ${Date.now() - t0} мс`);
let bad = 0;
for (const s of seeds) {
  if (w.overlap(s.x - HW, s.y + 0.01, s.z - HW, s.x + HW, s.y + STAND_H, s.z + HW)) { console.log('СПАВН В СТЕНЕ', s); bad++; }
}
const a = nav.nearest(MAP.spawns[0][0].x, 0, MAP.spawns[0][0].z), b = nav.nearest(MAP.spawns[1][0].x, 0, MAP.spawns[1][0].z);
const p = nav.path(a, b);
console.log('путь спавн→спавн:', p ? `${p.length} узлов` : 'НЕТ');
if (!p) bad++;
MAP.routes.forEach((r, i) => {
  let prev = nav.nearest(MAP.spawns[0][2].x, 0, MAP.spawns[0][2].z);
  r.forEach((pt, j) => {
    const id = nav.nearest(pt[0], pt[1], pt[2]);
    const n = nav.nodes[id];
    if (id < 0 || Math.hypot(n.x - pt[0], n.z - pt[2]) > 1.5 || Math.abs(n.y - pt[1]) > 0.6) { console.log(`маршрут ${i} точка ${j} вне сетки`, pt, n); bad++; return; }
    if (!nav.path(prev, id)) { console.log(`маршрут ${i}: нет пути к точке ${j}`, pt); bad++; }
    prev = id;
  });
});
MAP.holds.forEach((h, i) => {
  const id = nav.nearest(h.p[0], h.p[1], h.p[2]);
  const n = nav.nodes[id];
  if (id < 0 || Math.hypot(n.x - h.p[0], n.z - h.p[2]) > 1.5 || Math.abs(n.y - h.p[1]) > 0.6) { console.log(`точка обороны ${i} вне сетки`, h.p, n); bad++; }
  else if (!nav.path(b, id)) { console.log(`точка обороны ${i}: нет пути`); bad++; }
});
// физика: подъём по парадной лестнице
const body = newBody(0, 0, 0, Math.PI);
for (let i = 0; i < 60 * 4; i++) moveBody(w, body, { k: K.F, yaw: Math.PI, pitch: 0 }, 1, false);
console.log(`лестница: после 4 с бега на север z=${body.z.toFixed(2)} y=${body.y.toFixed(2)} (ждём y≈4.2)`);
if (Math.abs(body.y - 4.2) > 0.05) bad++;
const b2 = newBody(19.9, 0, 8.6, Math.PI);
for (let i = 0; i < 60 * 3; i++) moveBody(w, b2, { k: K.F, yaw: Math.PI, pitch: 0 }, 1, false);
console.log(`служебная лестница: z=${b2.z.toFixed(2)} y=${b2.y.toFixed(2)}`);
if (Math.abs(b2.y - 4.2) > 0.05) bad++;

// план: два уровня рядом
const S = 6, W0 = Math.ceil((MAP.bounds.x1 - MAP.bounds.x0) * S), H0 = Math.ceil((MAP.bounds.z1 - MAP.bounds.z0) * S);
const W2 = W0 * 2 + 10, img = Buffer.alloc(W2 * H0 * 3, 255);
function px(x, y, c) { if (x < 0 || y < 0 || x >= W2 || y >= H0) return; const o = (y * W2 + x) * 3; img[o] = c[0]; img[o + 1] = c[1]; img[o + 2] = c[2]; }
for (let lvl = 0; lvl < 2; lvl++) {
  const base = lvl ? 4.2 : 0, ox = lvl ? W0 + 10 : 0;
  for (let j = 0; j < H0; j++) for (let i = 0; i < W0; i++) {
    const x = MAP.bounds.x0 + (i + 0.5) / S, z = MAP.bounds.z1 - (j + 0.5) / S;
    const fl = w.floorAt(x, z, base + 0.5);
    const wall = w.overlap(x - 0.01, base + 0.3, z - 0.01, x + 0.01, base + 1.6, z + 0.01);
    let c = [235, 235, 235];
    if (fl > base - 0.6) c = [200, 210, 190];
    if (wall) c = wall.y1 - base < 1.3 ? [150, 120, 80] : [40, 40, 40];
    px(ox + i, j, c);
  }
  for (const n of nav.nodes) if (Math.abs(n.y - base) < 2.1 && (lvl ? n.y > 2.1 : n.y <= 2.1)) {
    const i = Math.floor((n.x - MAP.bounds.x0) * S), j = Math.floor((MAP.bounds.z1 - n.z) * S);
    px(ox + i, j, [60, 140, 230]);
  }
  for (const [t, col] of [[0, [220, 40, 30]], [1, [30, 60, 220]]]) for (const s of MAP.spawns[t]) {
    const i = Math.floor((s.x - MAP.bounds.x0) * S), j = Math.floor((MAP.bounds.z1 - s.z) * S);
    if (!lvl) for (let d = -3; d <= 3; d++) { px(i + d, j, col); px(i, j + d, col); }
  }
}
function png(wd, ht, rgb) {
  const raw = Buffer.alloc((wd * 3 + 1) * ht);
  for (let y = 0; y < ht; y++) { raw[y * (wd * 3 + 1)] = 0; rgb.copy(raw, y * (wd * 3 + 1) + 1, y * wd * 3, (y + 1) * wd * 3); }
  const crcT = new Int32Array(256).map((_, n) => { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; return c; });
  const crc = (b) => { let c = -1; for (const v of b) c = crcT[(c ^ v) & 255] ^ (c >>> 8); return (c ^ -1) >>> 0; };
  const chunk = (type, data) => { const l = Buffer.alloc(4); l.writeUInt32BE(data.length); const td = Buffer.concat([Buffer.from(type), data]); const c = Buffer.alloc(4); c.writeUInt32BE(crc(td)); return Buffer.concat([l, td, c]); };
  const ih = Buffer.alloc(13); ih.writeUInt32BE(wd, 0); ih.writeUInt32BE(ht, 4); ih[8] = 8; ih[9] = 2;
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', ih), chunk('IDAT', zlib.deflateSync(raw)), chunk('IEND', Buffer.alloc(0))]);
}
fs.mkdirSync(new URL('./out/', import.meta.url), { recursive: true });
fs.writeFileSync(new URL('./out/plan.png', import.meta.url), png(W2, H0, img));
console.log(bad ? `ОШИБОК: ${bad}` : 'карта в порядке');
process.exit(bad ? 1 : 0);
