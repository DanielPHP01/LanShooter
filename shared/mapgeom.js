// Геометрия карты и запекание света в цвета вершин. Один и тот же код у сервера и клиента.
// Сервер считает свет при старте и отдаёт готовый буфер (/bake.bin), клиент строит геометрию сам.

export const CELL = 0.35;      // шаг сетки вершин на гранях, м
export const PACK = 40000;     // масштаб при упаковке в Uint16 для передачи

// Метры на один повтор текстуры (0 — растянуть по грани).
export const TEX_SCALE = {
  grass: 3, leaves: 2.5, hedge: 2, cobble: 2, path: 3, brick: 1.2, plaster: 3, ceiling: 3, wallpaper: 2.2, wood: 1.2,
  woodDark: 1.2, tile: 2, marble: 2, stone: 2, concrete: 3, roof: 1.5, crate: 1.2, metal: 2, water: 3, shelf: 1.5,
  bark: 1.5, brass: 1, bed: 2, painting: 0, painting2: 0,
};

// Грани: origin, ребро u, ребро v (u × v = нормаль)
function faces(b) {
  const dx = b.x1 - b.x0, dy = b.y1 - b.y0, dz = b.z1 - b.z0;
  return [
    ['px', [1, 0, 0], [b.x1, b.y0, b.z1], [0, 0, -dz], [0, dy, 0]],
    ['nx', [-1, 0, 0], [b.x0, b.y0, b.z0], [0, 0, dz], [0, dy, 0]],
    ['py', [0, 1, 0], [b.x0, b.y1, b.z1], [dx, 0, 0], [0, 0, -dz]],
    ['ny', [0, -1, 0], [b.x0, b.y0, b.z0], [dx, 0, 0], [0, 0, dz]],
    ['pz', [0, 0, 1], [b.x0, b.y0, b.z1], [dx, 0, 0], [0, dy, 0]],
    ['nz', [0, 0, -1], [b.x1, b.y0, b.z0], [-dx, 0, 0], [0, dy, 0]],
  ];
}

function solidAt(world, x, y, z) {
  const c = world.near(x, z, x, z);
  for (const b of c) if (!b.clip && x > b.x0 && x < b.x1 && y > b.y0 && y < b.y1 && z > b.z0 && z < b.z1) return true;
  return false;
}

// Строит буферы по материалам. cell — шаг сетки на гранях (м).
export function buildGeometry(map, world, cell = CELL) {
  const groups = new Map();
  const grp = (m) => { if (!groups.has(m)) groups.set(m, { mat: m, pos: [], nrm: [], uv: [], idx: [] }); return groups.get(m); };
  let culled = 0;
  for (const b of map.boxes) {
    if (b.clip) continue;
    for (const [fk, n, o, eu, ev] of faces(b)) {
      const lu = Math.hypot(...eu), lv = Math.hypot(...ev);
      if (lu < 1e-4 || lv < 1e-4) continue;
      // скрытая грань: все пробные точки чуть снаружи — внутри другой коробки
      if (!b.decor) {
        let hidden = true;
        for (const [a, c] of [[0.5, 0.5], [0.03, 0.03], [0.97, 0.03], [0.03, 0.97], [0.97, 0.97]]) {
          const x = o[0] + eu[0] * a + ev[0] * c + n[0] * 0.02, y = o[1] + eu[1] * a + ev[1] * c + n[1] * 0.02, z = o[2] + eu[2] * a + ev[2] * c + n[2] * 0.02;
          if (!solidAt(world, x, y, z)) { hidden = false; break; }
        }
        if (hidden) { culled++; continue; }
        if (fk === 'ny' && b.y0 <= 0.001) { culled++; continue; }
      }
      const m = (b.fm && b.fm[fk]) || b.m;
      const g = grp(m);
      const sc = TEX_SCALE[m] ?? 2;
      const nu = Math.max(1, Math.min(160, Math.ceil(lu / cell))), nv = Math.max(1, Math.min(160, Math.ceil(lv / cell)));
      const base = g.pos.length / 3;
      const uu = eu.map((v) => v / lu), vv = ev.map((v) => v / lv);
      for (let j = 0; j <= nv; j++) for (let i = 0; i <= nu; i++) {
        const x = o[0] + eu[0] * i / nu + ev[0] * j / nv, y = o[1] + eu[1] * i / nu + ev[1] * j / nv, z = o[2] + eu[2] * i / nu + ev[2] * j / nv;
        g.pos.push(x, y, z); g.nrm.push(n[0], n[1], n[2]);
        if (sc === 0) g.uv.push(i / nu, j / nv);
        else g.uv.push((x * uu[0] + y * uu[1] + z * uu[2]) / sc, (x * vv[0] + y * vv[1] + z * vv[2]) / sc);
      }
      for (let j = 0; j < nv; j++) for (let i = 0; i < nu; i++) {
        const a = base + j * (nu + 1) + i, bb = a + 1, c = a + nu + 2, d = a + nu + 1;
        g.idx.push(a, bb, c, a, c, d);
      }
    }
  }
  const out = [...groups.values()].sort((p, q) => (p.mat < q.mat ? -1 : 1));
  let verts = 0;
  for (const g of out) verts += g.pos.length / 3;
  return { groups: out, verts, culled };
}

// Направления полусферы (косинусное распределение, золотая спираль), в локальной системе z = нормаль.
const HEMI_N = 14;
const HEMI = [];
for (let i = 0; i < HEMI_N; i++) {
  const u = (i + 0.5) / HEMI_N, phi = i * 2.399963229728653;
  HEMI.push([Math.cos(phi) * Math.sqrt(u), Math.sin(phi) * Math.sqrt(u), Math.sqrt(1 - u)]);
}
const AO_R = 1.7;     // радиус затенения углов, м
const SKY_R = 60;     // дальше этого неба не закрывает ничего

const sunOf = (map) => {
  const L = map.sun.dir, l = Math.hypot(L[0], L[1], L[2]);
  return [L[0] / l, L[1] / l, L[2] / l];
};

// Яркость в точке (линейная, до тон-кривой): солнце с мягкой полутенью, небо с затенением, лампы.
// Возвращает [r,g,b] без ограничения сверху.
export function lightAt(map, world, px, py, pz, nx, ny, nz) {
  const x = px + nx * 0.03, y = py + ny * 0.03, z = pz + nz * 0.03;
  // ортонормальный базис касательной плоскости: t, bi (n — нормаль)
  let ux = 0, uy = 1, uz = 0;
  if (Math.abs(ny) > 0.9) { ux = 1; uy = 0; }
  let tx = uy * nz - uz * ny, ty = uz * nx - ux * nz, tz = ux * ny - uy * nx;
  const tl = Math.hypot(tx, ty, tz); tx /= tl; ty /= tl; tz /= tl;
  const bx = ny * tz - nz * ty, by = nz * tx - nx * tz, bz = nx * ty - ny * tx;

  // небо и затенение: один луч на направление полусферы
  let vis = 0, ao = 0;
  for (const [lx, ly, lz] of HEMI) {
    const dx = tx * lx + bx * ly + nx * lz, dy = ty * lx + by * ly + ny * lz, dz = tz * lx + bz * ly + nz * lz;
    const h = world.raycast(x, y, z, dx, dy, dz, SKY_R);
    if (!h) { vis++; ao += 1; } else ao += Math.min(1, h.t / AO_R);
  }
  vis /= HEMI_N; ao /= HEMI_N;

  // солнце: три луча в конусе ~4° дают мягкий край тени
  const L = sunOf(map);
  const ndl = nx * L[0] + ny * L[1] + nz * L[2];
  let sun = 0;
  if (ndl > 0) {
    let lit = 0;
    for (const [a, b] of [[0, 0], [0.07, 0], [0, 0.07]]) {
      let sx = L[0] + tx * a + bx * b, sy = L[1] + ty * a + by * b, sz = L[2] + tz * a + bz * b;
      const sl = Math.hypot(sx, sy, sz); sx /= sl; sy /= sl; sz /= sl;
      if (!world.raycast(x, y, z, sx, sy, sz, 160)) lit++;
    }
    sun = ndl * lit / 3;
  }

  let r = map.sun.color[0] * sun * 0.95, g = map.sun.color[1] * sun * 0.95, b = map.sun.color[2] * sun * 0.95;
  const amb = (0.1 + 0.5 * vis) * (0.28 + 0.72 * ao);   // небо, которое закрыто стенами, и углы темнее
  const fill = (0.035 + 0.03 * ao);                      // отражённый свет от стен и пола
  r += map.sky[0] * amb * 0.95 + fill; g += map.sky[1] * amb * 0.9 + fill * 0.97; b += map.sky[2] * amb * 0.85 + fill * 0.9;

  // лампы: затенение от стен и углов
  for (const li of map.lights) {
    const dx = li.p[0] - x, dy = li.p[1] - y, dz = li.p[2] - z;
    const d = Math.hypot(dx, dy, dz);
    if (d > li.r || d < 1e-3) continue;
    const nd = (dx * nx + dy * ny + dz * nz) / d;
    if (nd <= 0) continue;
    if (world.raycast(x, y, z, dx / d, dy / d, dz / d, d - 0.15)) continue;
    const att = (1 - d / li.r) ** 2 * li.i * (0.3 + 0.7 * nd) * (0.45 + 0.55 * ao);
    r += li.c[0] * att; g += li.c[1] * att; b += li.c[2] * att;
  }
  return [r, g, b];
}

// Тон-кривая: до 0.7 линейно, дальше мягко уходит к 1.5. Яркие блики не обрезаются жёстко.
export const tone = (c) => (c <= 0.7 ? c : 0.7 + 0.8 * (1 - Math.exp(-(c - 0.7) / 0.8)));

// Средняя яркость для персонажей и оружия (одно число).
export function lightLevel(map, world, px, py, pz, nx, ny, nz) {
  const c = lightAt(map, world, px, py, pz, nx, ny, nz);
  return Math.max(0.35, Math.min(1.35, (tone(c[0]) + tone(c[1]) + tone(c[2])) / 3));
}

// Цвета всех вершин (по порядку групп), Float32, уже с тон-кривой.
export function bakeColors(map, world, geom) {
  const out = new Float32Array(geom.verts * 3);
  let k = 0;
  for (const g of geom.groups) {
    const p = g.pos, n = g.nrm;
    for (let i = 0; i < p.length; i += 3) {
      const c = lightAt(map, world, p[i], p[i + 1], p[i + 2], n[i], n[i + 1], n[i + 2]);
      out[k++] = tone(c[0]); out[k++] = tone(c[1]); out[k++] = tone(c[2]);
    }
  }
  return out;
}

// Упаковка для передачи: Uint16, масштаб PACK.
export function packColors(f) {
  const u = new Uint16Array(f.length);
  for (let i = 0; i < f.length; i++) u[i] = Math.max(0, Math.min(65535, Math.round(f[i] * PACK)));
  return u;
}

export function mapHash(map) {
  const s = JSON.stringify([map.boxes, map.lights, map.sun, map.sky]);
  let h = 2166136261;
  for (let i = 0; i < s.length; i++) { h ^= s.charCodeAt(i); h = Math.imul(h, 16777619); }
  return (h >>> 0).toString(16);
}
