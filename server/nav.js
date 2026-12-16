// Навигационная сетка 0,5 м для ботов: строится из коробок карты при старте сервера.
import { HW, STAND_H, STEP } from '../shared/movement.js';

const G = 0.5;

export class Nav {
  constructor(world, bounds, seeds) {
    this.w = world;
    this.x0 = bounds.x0; this.z0 = bounds.z0;
    this.nx = Math.ceil((bounds.x1 - bounds.x0) / G);
    this.nz = Math.ceil((bounds.z1 - bounds.z0) / G);
    this.cellNodes = new Map(); // ключ ячейки -> [id]
    this.nodes = [];            // {x,y,z,ix,iz,links:[id]}
    this.build();
    this.prune(seeds);
  }
  key(ix, iz) { return iz * this.nx + ix; }

  fits(x, y, z, hw = HW) {
    // низкие препятствия (ступени) не мешают: игрок на них заходит
    return !this.w.overlap(x - hw, y + STEP, z - hw, x + hw, y + STAND_H, z + hw);
  }

  build() {
    const w = this.w;
    for (let iz = 0; iz < this.nz; iz++) for (let ix = 0; ix < this.nx; ix++) {
      const x = this.x0 + (ix + 0.5) * G, z = this.z0 + (iz + 0.5) * G;
      const cand = w.near(x, z, x, z);
      const tops = [];
      for (const b of cand) if (!b.clip && x > b.x0 && x < b.x1 && z > b.z0 && z < b.z1 && b.y1 < 9) tops.push(b.y1);
      tops.sort((a, b) => a - b);
      const uniq = [];
      for (const y of tops) { if (uniq.length && y - uniq[uniq.length - 1] < 0.05) uniq[uniq.length - 1] = y; else uniq.push(y); }
      for (const y of uniq) {
        if (!this.fits(x, y, z)) continue;
        // опора: пол под точкой — именно эта высота
        if (Math.abs(w.floorAt(x, z, y + STEP) - y) > 0.01) continue;
        const id = this.nodes.length;
        this.nodes.push({ x, y, z, ix, iz, links: [] });
        const k = this.key(ix, iz);
        if (!this.cellNodes.has(k)) this.cellNodes.set(k, []);
        this.cellNodes.get(k).push(id);
      }
    }
    for (const n of this.nodes) {
      for (let dz = -1; dz <= 1; dz++) for (let dx = -1; dx <= 1; dx++) {
        if (!dx && !dz) continue;
        const ids = this.cellNodes.get(this.key(n.ix + dx, n.iz + dz));
        if (!ids) continue;
        for (const id of ids) {
          const m = this.nodes[id];
          if (Math.abs(m.y - n.y) > 0.95) continue;
          if (this.walkable(n, m, dx && dz)) n.links.push(id);
        }
      }
    }
  }

  walkable(a, b, diag) {
    const y = Math.max(a.y, b.y);
    let prev = a.y;
    for (const t of [0.25, 0.5, 0.75]) {
      const x = a.x + (b.x - a.x) * t, z = a.z + (b.z - a.z) * t;
      const f = this.w.floorAt(x, z, y + 0.01);
      if (Math.abs(f - prev) > STEP + 0.02) return false; // обрыв или стенка
      if (!this.fits(x, f, z, diag ? HW + 0.08 : HW)) return false;
      prev = f;
    }
    return Math.abs(b.y - prev) <= STEP + 0.02;
  }

  // оставляем только узлы, связанные с точками спавна
  prune(seeds) {
    const keep = new Uint8Array(this.nodes.length);
    const q = [];
    for (const s of seeds) { const id = this.nearest(s.x, s.y, s.z, true); if (id >= 0 && !keep[id]) { keep[id] = 1; q.push(id); } }
    while (q.length) {
      const id = q.pop();
      for (const l of this.nodes[id].links) if (!keep[l]) { keep[l] = 1; q.push(l); }
    }
    const remap = new Int32Array(this.nodes.length).fill(-1);
    const nn = [];
    this.nodes.forEach((n, i) => { if (keep[i]) { remap[i] = nn.length; nn.push(n); } });
    for (const n of nn) n.links = n.links.map((l) => remap[l]).filter((l) => l >= 0);
    this.nodes = nn;
    this.cellNodes = new Map();
    nn.forEach((n, i) => {
      const k = this.key(n.ix, n.iz);
      if (!this.cellNodes.has(k)) this.cellNodes.set(k, []);
      this.cellNodes.get(k).push(i);
    });
  }

  nearest(x, y, z, any = false) {
    const ix = Math.floor((x - this.x0) / G), iz = Math.floor((z - this.z0) / G);
    let best = -1, bd = Infinity;
    for (let r = 0; r <= 8; r++) {
      for (let dz = -r; dz <= r; dz++) for (let dx = -r; dx <= r; dx++) {
        if (Math.max(Math.abs(dx), Math.abs(dz)) !== r) continue;
        const ids = this.cellNodes.get(this.key(ix + dx, iz + dz));
        if (!ids) continue;
        for (const id of ids) {
          const n = this.nodes[id];
          const dy = Math.abs(n.y - y);
          if (!any && dy > 1.2) continue;
          const d = (n.x - x) ** 2 + (n.z - z) ** 2 + dy * dy * 4;
          if (d < bd) { bd = d; best = id; }
        }
      }
      if (best >= 0 && r >= 1) break;
    }
    return best;
  }

  // A* по узлам. Возвращает массив точек {x,y,z} или null.
  path(from, to) {
    const N = this.nodes.length;
    if (from < 0 || to < 0) return null;
    if (!this.g || this.g.length !== N) { this.g = new Float32Array(N); this.came = new Int32Array(N); this.seen = new Uint32Array(N); this.closed = new Uint32Array(N); this.gen = 0; }
    const gen = ++this.gen;
    const g = this.g, came = this.came, seen = this.seen, closed = this.closed, nodes = this.nodes;
    const T = nodes[to];
    const heap = new Heap();
    g[from] = 0; came[from] = -1; seen[from] = gen;
    heap.push(from, 0);
    let it = 0;
    while (heap.size) {
      const cur = heap.pop();
      if (cur === to) break;
      if (closed[cur] === gen) continue;
      closed[cur] = gen;
      if (++it > 40000) return null;
      const c = nodes[cur];
      for (const l of c.links) {
        if (closed[l] === gen) continue;
        const m = nodes[l];
        const ng = g[cur] + Math.hypot(m.x - c.x, (m.y - c.y) * 2, m.z - c.z);
        if (seen[l] !== gen || ng < g[l]) {
          seen[l] = gen; g[l] = ng; came[l] = cur;
          heap.push(l, ng + Math.hypot(T.x - m.x, T.y - m.y, T.z - m.z));
        }
      }
    }
    if (seen[to] !== gen) return null;
    const out = [];
    for (let c = to; c !== -1; c = came[c]) { const n = nodes[c]; out.push({ x: n.x, y: n.y, z: n.z }); if (out.length > 5000) break; }
    return out.reverse();
  }
}

class Heap {
  constructor() { this.a = []; this.p = []; }
  get size() { return this.a.length; }
  push(v, pr) {
    const a = this.a, p = this.p; let i = a.length; a.push(v); p.push(pr);
    while (i > 0) { const j = (i - 1) >> 1; if (p[j] <= pr) break; a[i] = a[j]; p[i] = p[j]; i = j; }
    a[i] = v; p[i] = pr;
  }
  pop() {
    const a = this.a, p = this.p; const top = a[0];
    const lv = a.pop(), lp = p.pop();
    if (a.length) {
      let i = 0; const n = a.length;
      for (;;) { let c = 2 * i + 1; if (c >= n) break; if (c + 1 < n && p[c + 1] < p[c]) c++; if (p[c] >= lp) break; a[i] = a[c]; p[i] = p[c]; i = c; }
      a[i] = lv; p[i] = lp;
    }
    return top;
  }
}
