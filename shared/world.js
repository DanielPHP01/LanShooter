// Мир столкновений: список AABB-коробок, пространственный хеш по XZ, пересечения, лучи, высота пола.
// Один и тот же код работает на сервере (node) и в браузере.

export const CELL = 4;

export class World {
  constructor(boxes) {
    // Коробка: {x0,y0,z0,x1,y1,z1, m, clip?, decor?}. decor — без столкновений и без попаданий.
    this.boxes = boxes.filter((b) => !b.decor);
    let minx = Infinity, minz = Infinity, maxx = -Infinity, maxz = -Infinity;
    for (const b of this.boxes) {
      minx = Math.min(minx, b.x0); minz = Math.min(minz, b.z0);
      maxx = Math.max(maxx, b.x1); maxz = Math.max(maxz, b.z1);
    }
    this.ox = Math.floor(minx / CELL) * CELL;
    this.oz = Math.floor(minz / CELL) * CELL;
    this.nx = Math.ceil((maxx - this.ox) / CELL) + 1;
    this.nz = Math.ceil((maxz - this.oz) / CELL) + 1;
    this.cells = new Array(this.nx * this.nz);
    for (let i = 0; i < this.cells.length; i++) this.cells[i] = [];
    this.boxes.forEach((b, i) => {
      b.i = i;
      const cx0 = this.cx(b.x0), cx1 = this.cx(b.x1), cz0 = this.cz(b.z0), cz1 = this.cz(b.z1);
      for (let cz = cz0; cz <= cz1; cz++) for (let cx = cx0; cx <= cx1; cx++) this.cells[cz * this.nx + cx].push(b);
    });
    this.stamp = new Uint32Array(this.boxes.length);
    this.stampId = 1;
    this.tmp = [];
  }
  cx(x) { return Math.max(0, Math.min(this.nx - 1, Math.floor((x - this.ox) / CELL))); }
  cz(z) { return Math.max(0, Math.min(this.nz - 1, Math.floor((z - this.oz) / CELL))); }

  // Все коробки, чей XZ-прямоугольник задевает область. Возвращает общий массив (не хранить).
  near(x0, z0, x1, z1) {
    const out = this.tmp; out.length = 0;
    const id = ++this.stampId;
    if (id > 0xfffffff0) { this.stamp.fill(0); this.stampId = 1; }
    const cx0 = this.cx(x0), cx1 = this.cx(x1), cz0 = this.cz(z0), cz1 = this.cz(z1);
    for (let cz = cz0; cz <= cz1; cz++) for (let cx = cx0; cx <= cx1; cx++) {
      const cell = this.cells[cz * this.nx + cx];
      for (let k = 0; k < cell.length; k++) {
        const b = cell[k];
        if (this.stamp[b.i] === id) continue;
        this.stamp[b.i] = id;
        out.push(b);
      }
    }
    return out;
  }

  // Есть ли пересечение AABB с геометрией. Если list передан — складывает туда все пересечения.
  overlap(x0, y0, z0, x1, y1, z1, list) {
    const cand = this.near(x0, z0, x1, z1);
    let hit = null;
    for (let k = 0; k < cand.length; k++) {
      const b = cand[k];
      if (b.x0 < x1 && b.x1 > x0 && b.y0 < y1 && b.y1 > y0 && b.z0 < z1 && b.z1 > z0) {
        if (!list) return b;
        list.push(b); hit = b;
      }
    }
    return hit;
  }

  // Самая высокая крыша коробки под точкой (x,z) не выше maxY. -Infinity, если ничего нет.
  floorAt(x, z, maxY) {
    const cand = this.near(x, z, x, z);
    let best = -Infinity;
    for (const b of cand) {
      if (b.clip) continue;
      if (x >= b.x0 && x <= b.x1 && z >= b.z0 && z <= b.z1 && b.y1 <= maxY + 1e-4 && b.y1 > best) best = b.y1;
    }
    return best;
  }

  // Луч: обход ячеек хеша (2D DDA) и проверка коробок слэбами. clip-коробки лучи не задерживают.
  // Возвращает {t, b, nx, ny, nz} или null.
  raycast(ox, oy, oz, dx, dy, dz, maxT) {
    const id = ++this.stampId;
    let best = maxT, bestB = null, bnx = 0, bny = 0, bnz = 0;
    let cx = Math.floor((ox - this.ox) / CELL), cz = Math.floor((oz - this.oz) / CELL);
    const stepX = dx > 0 ? 1 : -1, stepZ = dz > 0 ? 1 : -1;
    const tdx = dx !== 0 ? Math.abs(CELL / dx) : Infinity;
    const tdz = dz !== 0 ? Math.abs(CELL / dz) : Infinity;
    let tmx = dx !== 0 ? ((this.ox + (cx + (dx > 0 ? 1 : 0)) * CELL) - ox) / dx : Infinity;
    let tmz = dz !== 0 ? ((this.oz + (cz + (dz > 0 ? 1 : 0)) * CELL) - oz) / dz : Infinity;
    let tEnter = 0;
    for (let guard = 0; guard < 512; guard++) {
      if (cx >= 0 && cz >= 0 && cx < this.nx && cz < this.nz) {
        const cell = this.cells[cz * this.nx + cx];
        for (let k = 0; k < cell.length; k++) {
          const b = cell[k];
          if (b.clip || this.stamp[b.i] === id) continue;
          this.stamp[b.i] = id;
          // слэбы
          let t0 = 0, t1 = best, n = 0, s = 0;
          if (dx !== 0) {
            let a = (b.x0 - ox) / dx, c = (b.x1 - ox) / dx, sa = -1;
            if (a > c) { const q = a; a = c; c = q; sa = 1; }
            if (a > t0) { t0 = a; n = 0; s = sa; }
            if (c < t1) t1 = c;
          } else if (ox < b.x0 || ox > b.x1) continue;
          if (t0 > t1) continue;
          if (dy !== 0) {
            let a = (b.y0 - oy) / dy, c = (b.y1 - oy) / dy, sa = -1;
            if (a > c) { const q = a; a = c; c = q; sa = 1; }
            if (a > t0) { t0 = a; n = 1; s = sa; }
            if (c < t1) t1 = c;
          } else if (oy < b.y0 || oy > b.y1) continue;
          if (t0 > t1) continue;
          if (dz !== 0) {
            let a = (b.z0 - oz) / dz, c = (b.z1 - oz) / dz, sa = -1;
            if (a > c) { const q = a; a = c; c = q; sa = 1; }
            if (a > t0) { t0 = a; n = 2; s = sa; }
            if (c < t1) t1 = c;
          } else if (oz < b.z0 || oz > b.z1) continue;
          if (t0 > t1) continue;
          if (t0 < best) {
            best = t0; bestB = b;
            bnx = n === 0 ? s : 0; bny = n === 1 ? s : 0; bnz = n === 2 ? s : 0;
          }
        }
      }
      const tNext = Math.min(tmx, tmz);
      if (bestB && best <= tNext) break;
      if (tNext > best || tNext > maxT) break;
      tEnter = tNext;
      if (tmx < tmz) { tmx += tdx; cx += stepX; } else { tmz += tdz; cz += stepZ; }
      if ((cx < -1 && stepX < 0) || (cx > this.nx && stepX > 0) || (cz < -1 && stepZ < 0) || (cz > this.nz && stepZ > 0)) break;
    }
    void tEnter;
    return bestB ? { t: best, b: bestB, nx: bnx, ny: bny, nz: bnz } : null;
  }

  // Прямая видимость между двумя точками.
  visible(ax, ay, az, bx, by, bz) {
    const dx = bx - ax, dy = by - ay, dz = bz - az;
    const len = Math.hypot(dx, dy, dz);
    if (len < 1e-6) return true;
    const h = this.raycast(ax, ay, az, dx / len, dy / len, dz / len, len);
    return !h;
  }
}

// Луч против AABB (для хитбоксов игроков). Возвращает t или -1.
export function rayBox(ox, oy, oz, dx, dy, dz, x0, y0, z0, x1, y1, z1, maxT) {
  let t0 = 0, t1 = maxT;
  if (dx !== 0) { let a = (x0 - ox) / dx, c = (x1 - ox) / dx; if (a > c) { const q = a; a = c; c = q; } if (a > t0) t0 = a; if (c < t1) t1 = c; }
  else if (ox < x0 || ox > x1) return -1;
  if (dy !== 0) { let a = (y0 - oy) / dy, c = (y1 - oy) / dy; if (a > c) { const q = a; a = c; c = q; } if (a > t0) t0 = a; if (c < t1) t1 = c; }
  else if (oy < y0 || oy > y1) return -1;
  if (dz !== 0) { let a = (z0 - oz) / dz, c = (z1 - oz) / dz; if (a > c) { const q = a; a = c; c = q; } if (a > t0) t0 = a; if (c < t1) t1 = c; }
  else if (oz < z0 || oz > z1) return -1;
  return t0 <= t1 ? t0 : -1;
}
