//! Мир столкновений: коробки AABB, сетка ячеек по XZ, пересечения, лучи, высота пола.
use crate::map::BBox;
use std::cell::Cell;

pub const CELL: f64 = 4.0;

#[derive(Clone)]
pub struct World {
    pub boxes: Vec<BBox>,
    ox: f64,
    oz: f64,
    nx: i32,
    nz: i32,
    cells: Vec<Vec<u32>>,
    // Метки «эту коробку уже проверили». Cell, чтобы запросы к миру шли через &self.
    stamp: Vec<Cell<u32>>,
    stamp_id: Cell<u32>,
}

#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub t: f64,
    pub n: [f64; 3],
    /// Номер коробки в World::boxes.
    pub b: u32,
}

impl World {
    /// Декор (decor) в столкновениях не участвует: сквозь него ходят и стреляют.
    pub fn new(all: &[BBox]) -> World {
        let boxes: Vec<BBox> = all.iter().filter(|b| !b.decor).cloned().collect();
        let (mut minx, mut minz, mut maxx, mut maxz) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for b in &boxes {
            minx = minx.min(b.x0);
            minz = minz.min(b.z0);
            maxx = maxx.max(b.x1);
            maxz = maxz.max(b.z1);
        }
        let ox = (minx / CELL).floor() * CELL;
        let oz = (minz / CELL).floor() * CELL;
        let nx = ((maxx - ox) / CELL).ceil() as i32 + 1;
        let nz = ((maxz - oz) / CELL).ceil() as i32 + 1;
        let stamp = vec![Cell::new(0); boxes.len()];
        let mut w = World { boxes, ox, oz, nx, nz, cells: vec![Vec::new(); (nx * nz) as usize], stamp, stamp_id: Cell::new(1) };
        for i in 0..w.boxes.len() {
            let b = &w.boxes[i];
            let (cx0, cx1, cz0, cz1) = (w.cx(b.x0), w.cx(b.x1), w.cz(b.z0), w.cz(b.z1));
            for cz in cz0..=cz1 {
                for cx in cx0..=cx1 {
                    w.cells[(cz * nx + cx) as usize].push(i as u32);
                }
            }
        }
        w
    }
    fn cx(&self, x: f64) -> i32 {
        (((x - self.ox) / CELL).floor() as i32).clamp(0, self.nx - 1)
    }
    fn cz(&self, z: f64) -> i32 {
        (((z - self.oz) / CELL).floor() as i32).clamp(0, self.nz - 1)
    }
    fn next_stamp(&self) -> u32 {
        let id = self.stamp_id.get().wrapping_add(1);
        if id == 0 {
            for s in &self.stamp {
                s.set(0);
            }
            self.stamp_id.set(1);
            return 1;
        }
        self.stamp_id.set(id);
        id
    }

    /// Обходит коробки рядом с прямоугольником XZ. Замыкание возвращает true, чтобы остановиться.
    pub fn each_near(&self, x0: f64, z0: f64, x1: f64, z1: f64, mut f: impl FnMut(&BBox) -> bool) {
        let id = self.next_stamp();
        for cz in self.cz(z0)..=self.cz(z1) {
            for cx in self.cx(x0)..=self.cx(x1) {
                for &i in &self.cells[(cz * self.nx + cx) as usize] {
                    let i = i as usize;
                    if self.stamp[i].get() == id {
                        continue;
                    }
                    self.stamp[i].set(id);
                    if f(&self.boxes[i]) {
                        return;
                    }
                }
            }
        }
    }

    /// Все коробки, которые пересекает заданный объём.
    pub fn each_overlap(&self, lo: [f64; 3], hi: [f64; 3], mut f: impl FnMut(&BBox) -> bool) {
        self.each_near(lo[0], lo[2], hi[0], hi[2], |b| {
            b.x0 < hi[0] && b.x1 > lo[0] && b.y0 < hi[1] && b.y1 > lo[1] && b.z0 < hi[2] && b.z1 > lo[2] && f(b)
        });
    }
    pub fn overlaps(&self, lo: [f64; 3], hi: [f64; 3]) -> bool {
        let mut hit = false;
        self.each_overlap(lo, hi, |_| {
            hit = true;
            true
        });
        hit
    }

    /// Верх самой высокой коробки под точкой, но не выше max_y. NEG_INFINITY, если пола нет.
    pub fn floor_at(&self, x: f64, z: f64, max_y: f64) -> f64 {
        let mut best = f64::NEG_INFINITY;
        self.each_near(x, z, x, z, |b| {
            if !b.clip && x >= b.x0 && x <= b.x1 && z >= b.z0 && z <= b.z1 && b.y1 <= max_y + 1e-4 && b.y1 > best {
                best = b.y1;
            }
            false
        });
        best
    }

    /// Луч по сетке ячеек. Невидимые стенки (clip) лучи не задерживают.
    pub fn raycast(&self, o: [f64; 3], d: [f64; 3], max_t: f64) -> Option<Hit> {
        let id = self.next_stamp();
        let [ox, oy, oz] = o;
        let [dx, dy, dz] = d;
        let mut best = max_t;
        let mut hit: Option<([f64; 3], u32)> = None;
        let mut cx = ((ox - self.ox) / CELL).floor() as i32;
        let mut cz = ((oz - self.oz) / CELL).floor() as i32;
        let step_x = if dx > 0.0 { 1 } else { -1 };
        let step_z = if dz > 0.0 { 1 } else { -1 };
        let inf = f64::INFINITY;
        let tdx = if dx != 0.0 { (CELL / dx).abs() } else { inf };
        let tdz = if dz != 0.0 { (CELL / dz).abs() } else { inf };
        let mut tmx = if dx != 0.0 { ((self.ox + (cx + (dx > 0.0) as i32) as f64 * CELL) - ox) / dx } else { inf };
        let mut tmz = if dz != 0.0 { ((self.oz + (cz + (dz > 0.0) as i32) as f64 * CELL) - oz) / dz } else { inf };
        for _ in 0..512 {
            if cx >= 0 && cz >= 0 && cx < self.nx && cz < self.nz {
                for &i in &self.cells[(cz * self.nx + cx) as usize] {
                    let i = i as usize;
                    let b = &self.boxes[i];
                    if b.clip || self.stamp[i].get() == id {
                        continue;
                    }
                    self.stamp[i].set(id);
                    let (mut t0, mut t1) = (0.0, best);
                    let mut axis = 0usize;
                    let mut sign = 0.0;
                    let mut miss = false;
                    for (k, (o, d, lo, hi)) in [(ox, dx, b.x0, b.x1), (oy, dy, b.y0, b.y1), (oz, dz, b.z0, b.z1)].into_iter().enumerate() {
                        if d != 0.0 {
                            let (mut a, mut c, mut s) = ((lo - o) / d, (hi - o) / d, -1.0);
                            if a > c {
                                std::mem::swap(&mut a, &mut c);
                                s = 1.0;
                            }
                            if a > t0 {
                                t0 = a;
                                axis = k;
                                sign = s;
                            }
                            if c < t1 {
                                t1 = c;
                            }
                        } else if o < lo || o > hi {
                            miss = true;
                            break;
                        }
                        if t0 > t1 {
                            miss = true;
                            break;
                        }
                    }
                    if !miss && t0 < best {
                        best = t0;
                        let mut n = [0.0; 3];
                        n[axis] = sign;
                        hit = Some((n, i as u32));
                    }
                }
            }
            let t_next = tmx.min(tmz);
            if (hit.is_some() && best <= t_next) || t_next > best || t_next > max_t {
                break;
            }
            if tmx < tmz {
                tmx += tdx;
                cx += step_x;
            } else {
                tmz += tdz;
                cz += step_z;
            }
            if (cx < -1 && step_x < 0) || (cx > self.nx && step_x > 0) || (cz < -1 && step_z < 0) || (cz > self.nz && step_z > 0) {
                break;
            }
        }
        hit.map(|(n, b)| Hit { t: best, n, b })
    }

    /// Прямая видимость между двумя точками.
    pub fn visible(&self, a: [f64; 3], b: [f64; 3]) -> bool {
        let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let len = crate::hypot3(d[0], d[1], d[2]);
        len < 1e-6 || self.raycast(a, [d[0] / len, d[1] / len, d[2] / len], len).is_none()
    }
}

/// Луч против одной коробки (хитбоксы игроков).
pub fn ray_box(o: [f64; 3], d: [f64; 3], lo: [f64; 3], hi: [f64; 3], max_t: f64) -> Option<f64> {
    let (mut t0, mut t1) = (0.0f64, max_t);
    for k in 0..3 {
        if d[k] != 0.0 {
            let (a, c) = ((lo[k] - o[k]) / d[k], (hi[k] - o[k]) / d[k]);
            t0 = t0.max(a.min(c));
            t1 = t1.min(a.max(c));
        } else if o[k] < lo[k] || o[k] > hi[k] {
            return None;
        }
    }
    (t0 <= t1).then_some(t0)
}
