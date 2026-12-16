// Геометрия карты для отрисовки и запекание света в цвета вершин.
// Без three.js: сервер печёт свет один раз (кэш на диске), клиент только строит буферы и получает цвета.

export const TEX_SCALE = {
  grass: 2, leaves: 1.6, hedge: 1.2, cobble: 1.6, path: 2, brick: 2, plaster: 2, ceiling: 2, wallpaper: 1.6, wood: 2,
  woodDark: 1, tile: 1, marble: 2, stone: 1.6, concrete: 2.5, roof: 1.5, crate: 0, metal: 2, water: 2, shelf: 1.2,
  bark: 1, brass: 1, bed: 0, painting: 0, painting2: 0,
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
export function buildGeometry(map, world, cell = 0.75) {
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
      const nu = Math.max(1, Math.min(96, Math.ceil(lu / cell))), nv = Math.max(1, Math.min(96, Math.ceil(lv / cell)));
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

// Свет в точке p с нормалью n. Возвращает [r,g,b] (может быть больше 1).
export function lightAt(map, world, px, py, pz, nx, ny, nz, skyRays = true) {
  const L = map.sun.dir, ll = Math.hypot(L[0], L[1], L[2]);
  const lx = L[0] / ll, ly = L[1] / ll, lz = L[2] / ll;
  const x = px + nx * 0.04, y = py + ny * 0.04, z = pz + nz * 0.04;
  let r = 0, g = 0, b = 0;
  const ndl = nx * lx + ny * ly + nz * lz;
  if (ndl > 0 && !world.raycast(x, y, z, lx, ly, lz, 160)) {
    const s = ndl * 0.95;
    r += map.sun.color[0] * s; g += map.sun.color[1] * s; b += map.sun.color[2] * s;
  }
  // небо: доля лучей, ушедших наружу
  let vis = 0, cnt = 0;
  if (skyRays) {
    let tx, ty, tz;
    if (Math.abs(ny) > 0.9) { tx = 1; ty = 0; tz = 0; } else { tx = 0; ty = 1; tz = 0; }
    let bx = ny * tz - nz * ty, by = nz * tx - nx * tz, bz = nx * ty - ny * tx;
    const bl = Math.hypot(bx, by, bz); bx /= bl; by /= bl; bz /= bl;
    const cx = ny * bz - nz * by, cy = nz * bx - nx * bz, cz = nx * by - ny * bx;
    const dirs = [[nx + 0, ny + 0.6, nz], [nx + bx * 0.9, ny + by * 0.9 + 0.5, nz + bz * 0.9], [nx - bx * 0.9, ny - by * 0.9 + 0.5, nz - bz * 0.9],
      [nx + cx * 0.9, ny + cy * 0.9 + 0.5, nz + cz * 0.9], [nx - cx * 0.9, ny - cy * 0.9 + 0.5, nz - cz * 0.9]];
    for (const d of dirs) {
      const l = Math.hypot(d[0], d[1], d[2]);
      if (d[1] / l < -0.2) continue;
      cnt++;
      if (!world.raycast(x, y, z, d[0] / l, d[1] / l, d[2] / l, 60)) vis++;
    }
  } else { vis = 1; cnt = 1; }
  const v = cnt ? vis / cnt : 0;
  const face = 0.75 + 0.25 * ny;
  const sky = map.sky;
  const amb = 0.13 + 0.5 * v * face;
  r += sky[0] * amb * 0.9 + 0.05; g += sky[1] * amb * 0.85 + 0.045; b += sky[2] * amb * 0.8 + 0.04;
  // лампы
  for (const li of map.lights) {
    const dx = li.p[0] - x, dy = li.p[1] - y, dz = li.p[2] - z;
    const d = Math.hypot(dx, dy, dz);
    if (d > li.r || d < 1e-3) continue;
    const nd = (dx * nx + dy * ny + dz * nz) / d;
    if (nd <= 0) continue;
    if (world.raycast(x, y, z, dx / d, dy / d, dz / d, d - 0.15)) continue;
    const att = (1 - d / li.r) ** 2 * li.i * (0.35 + 0.65 * nd);
    r += li.c[0] * att; g += li.c[1] * att; b += li.c[2] * att;
  }
  return [r, g, b];
}

// Цвета всех вершин: Uint8 по 3 на вершину, значение = яркость × 100 (до 2.55).
export function bakeColors(map, world, geom) {
  const out = new Uint8Array(geom.verts * 3);
  let k = 0;
  for (const g of geom.groups) {
    const p = g.pos, n = g.nrm;
    for (let i = 0; i < p.length; i += 3) {
      const c = lightAt(map, world, p[i], p[i + 1], p[i + 2], n[i], n[i + 1], n[i + 2]);
      out[k++] = Math.min(255, Math.round(c[0] * 100));
      out[k++] = Math.min(255, Math.round(c[1] * 100));
      out[k++] = Math.min(255, Math.round(c[2] * 100));
    }
  }
  return out;
}

export function mapHash(map) {
  const s = JSON.stringify([map.boxes, map.lights, map.sun, map.sky]);
  let h = 2166136261;
  for (let i = 0; i < s.length; i++) { h ^= s.charCodeAt(i); h = Math.imul(h, 16777619); }
  return (h >>> 0).toString(16);
}
