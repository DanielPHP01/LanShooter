//! Навигационная сетка 0,5 м для ботов: строится из коробок карты при старте сервера.
use crate::map::{Rect, Spawn};
use crate::movement::{HW, STAND_H, STEP};
use crate::world::World;
use crate::{hypot2, hypot3};

const G: f64 = 0.5;

#[derive(Clone, Debug)]
pub struct Node {
    pub p: [f64; 3],
    ix: i32,
    iz: i32,
    pub links: Vec<u32>,
}

pub struct Nav {
    x0: f64,
    z0: f64,
    nx: i32,
    nz: i32,
    cells: Vec<Vec<u32>>,
    pub nodes: Vec<Node>,
    // рабочая память поиска пути
    gen: u32,
    g: Vec<f32>,
    came: Vec<i32>,
    seen: Vec<u32>,
    closed: Vec<u32>,
}

fn fits(w: &World, x: f64, y: f64, z: f64, hw: f64) -> bool {
    // низкие препятствия (ступени) не мешают: игрок на них заходит
    !w.overlaps([x - hw, y + STEP, z - hw], [x + hw, y + STAND_H, z + hw])
}

fn walkable(w: &World, a: &Node, b: &Node, diag: bool) -> bool {
    let y = a.p[1].max(b.p[1]);
    let mut prev = a.p[1];
    for t in [0.25, 0.5, 0.75] {
        let (x, z) = (a.p[0] + (b.p[0] - a.p[0]) * t, a.p[2] + (b.p[2] - a.p[2]) * t);
        let f = w.floor_at(x, z, y + 0.01);
        // обрыв или стенка
        if (f - prev).abs() > STEP + 0.02 || !fits(w, x, f, z, if diag { HW + 0.08 } else { HW }) {
            return false;
        }
        prev = f;
    }
    (b.p[1] - prev).abs() <= STEP + 0.02
}

impl Nav {
    pub fn new(w: &World, bounds: &Rect, seeds: &[Spawn]) -> Nav {
        let nx = ((bounds.x1 - bounds.x0) / G).ceil() as i32;
        let nz = ((bounds.z1 - bounds.z0) / G).ceil() as i32;
        let mut n = Nav {
            x0: bounds.x0, z0: bounds.z0, nx, nz, cells: vec![Vec::new(); (nx * nz) as usize], nodes: Vec::new(),
            gen: 0, g: Vec::new(), came: Vec::new(), seen: Vec::new(), closed: Vec::new(),
        };
        n.build(w);
        n.prune(seeds);
        let len = n.nodes.len();
        n.g = vec![0.0; len];
        n.came = vec![0; len];
        n.seen = vec![0; len];
        n.closed = vec![0; len];
        n
    }
    fn cell(&self, ix: i32, iz: i32) -> &[u32] {
        if ix < 0 || iz < 0 || ix >= self.nx || iz >= self.nz {
            return &[];
        }
        &self.cells[(iz * self.nx + ix) as usize]
    }

    fn build(&mut self, w: &World) {
        for iz in 0..self.nz {
            for ix in 0..self.nx {
                let (x, z) = (self.x0 + (ix as f64 + 0.5) * G, self.z0 + (iz as f64 + 0.5) * G);
                let mut tops: Vec<f64> = Vec::new();
                w.each_near(x, z, x, z, |b| {
                    if !b.clip && x > b.x0 && x < b.x1 && z > b.z0 && z < b.z1 && b.y1 < 9.0 {
                        tops.push(b.y1);
                    }
                    false
                });
                tops.sort_by(|a, b| a.partial_cmp(b).unwrap());
                let mut uniq: Vec<f64> = Vec::new();
                for y in tops {
                    match uniq.last_mut() {
                        Some(l) if y - *l < 0.05 => *l = y,
                        _ => uniq.push(y),
                    }
                }
                for y in uniq {
                    // место для игрока есть, и пол под точкой — именно эта высота
                    if fits(w, x, y, z, HW) && (w.floor_at(x, z, y + STEP) - y).abs() <= 0.01 {
                        self.cells[(iz * self.nx + ix) as usize].push(self.nodes.len() as u32);
                        self.nodes.push(Node { p: [x, y, z], ix, iz, links: Vec::new() });
                    }
                }
            }
        }
        for i in 0..self.nodes.len() {
            let n = &self.nodes[i];
            let mut links = Vec::with_capacity(8);
            for dz in -1..=1 {
                for dx in -1..=1 {
                    if dx == 0 && dz == 0 {
                        continue;
                    }
                    for &id in self.cell(n.ix + dx, n.iz + dz) {
                        let m = &self.nodes[id as usize];
                        if (m.p[1] - n.p[1]).abs() <= 0.95 && walkable(w, n, m, dx != 0 && dz != 0) {
                            links.push(id);
                        }
                    }
                }
            }
            self.nodes[i].links = links;
        }
    }

    /// Оставляем только узлы, до которых можно дойти от точек появления.
    fn prune(&mut self, seeds: &[Spawn]) {
        let mut keep = vec![false; self.nodes.len()];
        let mut q: Vec<u32> = Vec::new();
        for s in seeds {
            if let Some(id) = self.find([s.x, s.y, s.z], true) {
                if !keep[id as usize] {
                    keep[id as usize] = true;
                    q.push(id);
                }
            }
        }
        while let Some(id) = q.pop() {
            for &l in &self.nodes[id as usize].links {
                if !keep[l as usize] {
                    keep[l as usize] = true;
                    q.push(l);
                }
            }
        }
        let mut remap = vec![u32::MAX; self.nodes.len()];
        let mut nn: Vec<Node> = Vec::new();
        for (i, n) in self.nodes.drain(..).enumerate() {
            if keep[i] {
                remap[i] = nn.len() as u32;
                nn.push(n);
            }
        }
        self.cells.iter_mut().for_each(|c| c.clear());
        for (i, n) in nn.iter_mut().enumerate() {
            n.links = n.links.iter().map(|&l| remap[l as usize]).filter(|&l| l != u32::MAX).collect();
            self.cells[(n.iz * self.nx + n.ix) as usize].push(i as u32);
        }
        self.nodes = nn;
    }

    fn find(&self, p: [f64; 3], any: bool) -> Option<u32> {
        let ix = ((p[0] - self.x0) / G).floor() as i32;
        let iz = ((p[2] - self.z0) / G).floor() as i32;
        let (mut best, mut bd) = (None, f64::INFINITY);
        for r in 0..=8i32 {
            for dz in -r..=r {
                for dx in -r..=r {
                    if dx.abs().max(dz.abs()) != r {
                        continue;
                    }
                    for &id in self.cell(ix + dx, iz + dz) {
                        let n = &self.nodes[id as usize].p;
                        let dy = (n[1] - p[1]).abs();
                        if !any && dy > 1.2 {
                            continue;
                        }
                        let d = (n[0] - p[0]).powi(2) + (n[2] - p[2]).powi(2) + dy * dy * 4.0;
                        if d < bd {
                            bd = d;
                            best = Some(id);
                        }
                    }
                }
            }
            if best.is_some() && r >= 1 {
                break;
            }
        }
        best
    }
    /// Ближайший узел к точке (на том же этаже).
    pub fn at(&self, i: u32) -> [f64; 3] {
        self.nodes[i as usize].p
    }
    pub fn nearest(&self, p: [f64; 3]) -> Option<u32> {
        self.find(p, false)
    }

    /// A* по узлам. Возвращает точки пути от начала к цели.
    pub fn path(&mut self, from: Option<u32>, to: Option<u32>) -> Option<Vec<[f64; 3]>> {
        let (from, to) = (from? as usize, to? as usize);
        self.gen += 1;
        let gen = self.gen;
        let goal = self.nodes[to].p;
        let mut heap = Heap::default();
        self.g[from] = 0.0;
        self.came[from] = -1;
        self.seen[from] = gen;
        heap.push(from as u32, 0.0);
        let mut it = 0;
        while let Some(cur) = heap.pop() {
            let cur = cur as usize;
            if cur == to {
                break;
            }
            if self.closed[cur] == gen {
                continue;
            }
            self.closed[cur] = gen;
            it += 1;
            if it > 40000 {
                return None;
            }
            let c = self.nodes[cur].p;
            for &l in &self.nodes[cur].links {
                let li = l as usize;
                if self.closed[li] == gen {
                    continue;
                }
                let m = self.nodes[li].p;
                let ng = self.g[cur] as f64 + hypot3(m[0] - c[0], (m[1] - c[1]) * 2.0, m[2] - c[2]);
                if self.seen[li] != gen || ng < self.g[li] as f64 {
                    self.seen[li] = gen;
                    self.g[li] = ng as f32;
                    self.came[li] = cur as i32;
                    heap.push(l, ng + hypot3(goal[0] - m[0], goal[1] - m[1], goal[2] - m[2]));
                }
            }
        }
        if self.seen[to] != gen {
            return None;
        }
        let mut out = Vec::new();
        let mut c = to as i32;
        while c != -1 && out.len() <= 5000 {
            out.push(self.nodes[c as usize].p);
            c = self.came[c as usize];
        }
        out.reverse();
        Some(out)
    }

    /// Расстояние по плану между точками, удобно ботам.
    pub fn flat(a: [f64; 3], b: [f64; 3]) -> f64 {
        hypot2(a[0] - b[0], a[2] - b[2])
    }
}

/// Двоичная куча с приоритетом f64 (std::BinaryHeap требует Ord).
#[derive(Default)]
struct Heap(Vec<(f64, u32)>);
impl Heap {
    fn push(&mut self, v: u32, pr: f64) {
        let a = &mut self.0;
        let mut i = a.len();
        a.push((pr, v));
        while i > 0 {
            let j = (i - 1) >> 1;
            if a[j].0 <= pr {
                break;
            }
            a[i] = a[j];
            i = j;
        }
        a[i] = (pr, v);
    }
    fn pop(&mut self) -> Option<u32> {
        let a = &mut self.0;
        let top = a.first()?.1;
        let last = a.pop()?;
        let n = a.len();
        if n > 0 {
            let mut i = 0;
            loop {
                let mut c = 2 * i + 1;
                if c >= n {
                    break;
                }
                if c + 1 < n && a[c + 1].0 < a[c].0 {
                    c += 1;
                }
                if a[c].0 >= last.0 {
                    break;
                }
                a[i] = a[c];
                i = c;
            }
            a[i] = last;
        }
        Some(top)
    }
}
