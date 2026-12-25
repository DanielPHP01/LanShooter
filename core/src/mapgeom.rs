//! Геометрия карты и запекание света в вершины. Сервер считает свет при старте и отдаёт готовый буфер,
//! клиент строит геометрию сам: код общий, поэтому порядок вершин совпадает.
use crate::hypot3;
use crate::map::{BBox, Map, Mat, MATS};
use crate::world::{Hit, World};

/// Шаг сетки вершин на гранях, м.
pub const CELL: f64 = 0.35;
/// Масштаб яркости при упаковке в u16.
pub const PACK: f64 = 40000.0;

/// Метры на один повтор текстуры (0 — растянуть по грани).
fn tex_scale(m: Mat) -> f64 {
    use Mat::*;
    match m {
        Grass | Path | Plaster | Ceiling | Concrete | Water => 3.0,
        Leaves => 2.5,
        Wallpaper => 2.2,
        Brick | Wood | WoodDark | Crate => 1.2,
        Roof | Shelf | Bark => 1.5,
        Brass => 1.0,
        Painting | Painting2 => 0.0,
        Hedge | Cobble | Tile | Marble | Stone | Metal | Bed | Clip => 2.0,
    }
}

/// Средний цвет материала: столько света он отражает в комнату. Совпадение с текстурами проверяет light.rs.
pub fn albedo(m: Mat) -> [f32; 3] {
    use Mat::*;
    match m {
        Bark => [0.38, 0.29, 0.21],
        Bed => [0.55, 0.38, 0.39],
        Brass => [0.77, 0.61, 0.28],
        Brick => [0.56, 0.32, 0.27],
        Ceiling => [0.89, 0.88, 0.84],
        Clip | Plaster => [0.83, 0.81, 0.77],
        Cobble => [0.39, 0.38, 0.36],
        Concrete => [0.52, 0.51, 0.49],
        Crate => [0.58, 0.42, 0.23],
        Grass => [0.34, 0.48, 0.19],
        Hedge => [0.16, 0.38, 0.16],
        Leaves => [0.19, 0.38, 0.15],
        Marble => [0.74, 0.73, 0.71],
        Metal => [0.37, 0.39, 0.41],
        Painting => [0.49, 0.54, 0.51],
        Painting2 => [0.37, 0.24, 0.19],
        Path => [0.67, 0.60, 0.47],
        Roof => [0.30, 0.31, 0.35],
        Shelf => [0.35, 0.29, 0.28],
        Stone => [0.73, 0.71, 0.67],
        Tile => [0.53, 0.53, 0.52],
        Wallpaper => [0.46, 0.16, 0.15],
        Water => [0.16, 0.38, 0.52],
        Wood => [0.67, 0.45, 0.26],
        WoodDark => [0.39, 0.24, 0.14],
    }
}

struct Face {
    n: [f64; 3],
    o: [f64; 3],
    u: [f64; 3],
    v: [f64; 3],
}
/// Грани коробки: +x −x +y −y +z −z. u × v = нормаль.
fn faces(b: &BBox) -> [Face; 6] {
    let (dx, dy, dz) = (b.x1 - b.x0, b.y1 - b.y0, b.z1 - b.z0);
    let f = |n, o, u, v| Face { n, o, u, v };
    [
        f([1.0, 0.0, 0.0], [b.x1, b.y0, b.z1], [0.0, 0.0, -dz], [0.0, dy, 0.0]),
        f([-1.0, 0.0, 0.0], [b.x0, b.y0, b.z0], [0.0, 0.0, dz], [0.0, dy, 0.0]),
        f([0.0, 1.0, 0.0], [b.x0, b.y1, b.z1], [dx, 0.0, 0.0], [0.0, 0.0, -dz]),
        f([0.0, -1.0, 0.0], [b.x0, b.y0, b.z0], [dx, 0.0, 0.0], [0.0, 0.0, dz]),
        f([0.0, 0.0, 1.0], [b.x0, b.y0, b.z1], [dx, 0.0, 0.0], [0.0, dy, 0.0]),
        f([0.0, 0.0, -1.0], [b.x1, b.y0, b.z0], [-dx, 0.0, 0.0], [0.0, dy, 0.0]),
    ]
}

fn solid_at(w: &World, p: [f64; 3]) -> bool {
    let mut hit = false;
    w.each_near(p[0], p[2], p[0], p[2], |b| {
        hit = !b.clip && p[0] > b.x0 && p[0] < b.x1 && p[1] > b.y0 && p[1] < b.y1 && p[2] > b.z0 && p[2] < b.z1;
        hit
    });
    hit
}

pub struct Group {
    pub mat: Mat,
    pub pos: Vec<[f64; 3]>,
    pub nrm: Vec<[f64; 3]>,
    pub uv: Vec<[f64; 2]>,
    pub idx: Vec<u32>,
    /// Сетки граней подряд: первая вершина в этой группе и число клеток по двум осям.
    pub grids: Vec<[u32; 3]>,
}
pub struct Geometry {
    /// По одной группе на материал, в алфавитном порядке материалов.
    pub groups: Vec<Group>,
    pub verts: usize,
    /// Сколько граней выброшено, потому что их не видно.
    pub culled: usize,
    pub faces: FaceMap,
}
/// Где в буфере лежит сетка грани: первая вершина, шаги по двум осям и материал.
#[derive(Clone, Copy)]
struct Grid {
    base: u32,
    nu: u32,
    nv: u32,
    m: Mat,
}
/// По номеру коробки в World и стороне находит сетку вершин: так луч узнаёт цвет места, в которое попал.
pub struct FaceMap(Vec<[Option<Grid>; 6]>);
impl FaceMap {
    /// Ближайшая вершина к точке попадания p и материал грани. None — грань скрыта.
    pub fn at(&self, w: &World, h: &Hit, p: [f64; 3]) -> Option<(u32, Mat)> {
        let axis = h.n.iter().position(|v| *v != 0.0)?;
        let side = axis * 2 + (h.n[axis] < 0.0) as usize;
        let g = self.0.get(h.b as usize)?[side]?;
        let f = &faces(&w.boxes[h.b as usize])[side];
        let part = |e: &[f64; 3], n: u32| {
            let l2 = e[0] * e[0] + e[1] * e[1] + e[2] * e[2];
            let k = ((p[0] - f.o[0]) * e[0] + (p[1] - f.o[1]) * e[1] + (p[2] - f.o[2]) * e[2]) / l2;
            ((k * n as f64 + 0.5) as i64).clamp(0, n as i64) as u32
        };
        Some((g.base + part(&f.v, g.nv) * (g.nu + 1) + part(&f.u, g.nu), g.m))
    }
}

pub fn build_geometry(map: &Map, w: &World, cell: f64) -> Geometry {
    let mut by_mat: Vec<Group> = MATS.iter().map(|&mat| Group { mat, pos: vec![], nrm: vec![], uv: vec![], idx: vec![], grids: vec![] }).collect();
    let mut culled = 0;
    let mut face_map: Vec<[Option<Grid>; 6]> = Vec::with_capacity(w.boxes.len());
    let at = |f: &Face, a: f64, c: f64| -> [f64; 3] { std::array::from_fn(|i| f.o[i] + f.u[i] * a + f.v[i] * c) };
    for b in &map.boxes {
        // номера в World — это коробки по порядку без декора
        if !b.decor {
            face_map.push([None; 6]);
        }
        if b.clip {
            continue;
        }
        for (fi, f) in faces(b).iter().enumerate() {
            let (lu, lv) = (hypot3(f.u[0], f.u[1], f.u[2]), hypot3(f.v[0], f.v[1], f.v[2]));
            if lu < 1e-4 || lv < 1e-4 {
                continue;
            }
            if !b.decor {
                // скрытая грань: все пробные точки чуть снаружи попали внутрь других коробок
                let hidden = [(0.5, 0.5), (0.03, 0.03), (0.97, 0.03), (0.03, 0.97), (0.97, 0.97)].iter().all(|&(a, c)| {
                    let p = at(f, a, c);
                    solid_at(w, std::array::from_fn(|i| p[i] + f.n[i] * 0.02))
                });
                if hidden || (fi == 3 && b.y0 <= 0.001) {
                    culled += 1;
                    continue;
                }
            }
            let m = match b.fm {
                Some((side, m)) if side as usize == fi => m,
                _ => b.m,
            };
            let g = &mut by_mat[m as usize];
            let sc = tex_scale(m);
            let nu = ((lu / cell).ceil() as usize).clamp(1, 160);
            let nv = ((lv / cell).ceil() as usize).clamp(1, 160);
            let base = g.pos.len() as u32;
            g.grids.push([base, nu as u32, nv as u32]);
            if !b.decor {
                face_map.last_mut().unwrap()[fi] = Some(Grid { base, nu: nu as u32, nv: nv as u32, m });
            }
            for j in 0..=nv {
                for i in 0..=nu {
                    let (a, c) = (i as f64 / nu as f64, j as f64 / nv as f64);
                    let p = at(f, a, c);
                    g.pos.push(p);
                    g.nrm.push(f.n);
                    g.uv.push(if sc == 0.0 {
                        [a, c]
                    } else {
                        let dot = |e: &[f64; 3], l: f64| (p[0] * e[0] + p[1] * e[1] + p[2] * e[2]) / l / sc;
                        [dot(&f.u, lu), dot(&f.v, lv)]
                    });
                }
            }
            let row = nu as u32 + 1;
            for j in 0..nv as u32 {
                for i in 0..nu as u32 {
                    let a = base + j * row + i;
                    g.idx.extend([a, a + 1, a + row + 1, a, a + row + 1, a + row]);
                }
            }
        }
    }
    // номера внутри материала превращаем в номера в общем буфере
    let mut start = [0u32; MATS.len()];
    let mut verts = 0;
    for (s, g) in start.iter_mut().zip(&by_mat) {
        *s = verts as u32;
        verts += g.pos.len();
    }
    for g in face_map.iter_mut().flatten().flatten() {
        g.base += start[g.m as usize];
    }
    by_mat.retain(|g| !g.pos.is_empty());
    Geometry { groups: by_mat, verts, culled, faces: FaceMap(face_map) }
}

const HEMI_N: usize = 14;
/// Радиус затенения углов, м.
const AO_R: f64 = 1.7;
/// Дальше этого неба не закрывает ничего.
const SKY_R: f64 = 60.0;

/// Готовые направления лучей, чтобы не считать их для каждой вершины.
pub struct Lighter {
    hemi: [[f64; 3]; HEMI_N],
    sun: [f64; 3],
}
impl Lighter {
    pub fn new(map: &Map) -> Lighter {
        // косинусное распределение по полусфере, золотая спираль; z = нормаль
        let hemi = std::array::from_fn(|i| {
            let u = (i as f64 + 0.5) / HEMI_N as f64;
            let (s, c) = (i as f64 * 2.399963229728653).sin_cos();
            [c * u.sqrt(), s * u.sqrt(), (1.0 - u).sqrt()]
        });
        Lighter { hemi, sun: norm(map.sun_dir) }
    }

    /// Прямой свет в точке до тон-кривой: небо с затенением углов, лампы и отдельно солнце с мягкой полутенью.
    /// В hits попадает, во что упёрся каждый луч полусферы: оттуда потом придёт отражённый свет.
    fn direct(&self, map: &Map, w: &World, p: [f64; 3], n: [f64; 3], hits: &mut [Option<Hit>; HEMI_N]) -> [[f64; 3]; 2] {
        let q: [f64; 3] = std::array::from_fn(|i| p[i] + n[i] * 0.03);
        let (t, bi) = basis(n);

        // небо и затенение: один луч на направление полусферы
        let (mut vis, mut ao) = (0.0, 0.0);
        for (l, hit) in self.hemi.iter().zip(hits.iter_mut()) {
            *hit = w.raycast(q, turn(l, t, bi, n), SKY_R);
            match hit {
                None => {
                    vis += 1.0;
                    ao += 1.0;
                }
                Some(h) => ao += (h.t / AO_R).min(1.0),
            }
        }
        vis /= HEMI_N as f64;
        ao /= HEMI_N as f64;

        // солнце: три луча в конусе около 4° дают мягкий край тени
        let ndl = n[0] * self.sun[0] + n[1] * self.sun[1] + n[2] * self.sun[2];
        let mut sun = 0.0;
        if ndl > 0.0 {
            let lit = [(0.0, 0.0), (0.07, 0.0), (0.0, 0.07)]
                .iter()
                .filter(|&&(a, b)| {
                    let s = norm(std::array::from_fn(|i| self.sun[i] + t[i] * a + bi[i] * b));
                    w.raycast(q, s, 160.0).is_none()
                })
                .count();
            sun = ndl * lit as f64 / 3.0;
        }

        // небо, закрытое стенами, и углы темнее; остаток света, чтобы нигде не было черноты
        let amb = (0.08 + 0.5 * vis) * (0.22 + 0.78 * ao);
        let fill = 0.05 + 0.04 * ao;
        let mut c = [map.sky[0] * amb * 0.95 + fill, map.sky[1] * amb * 0.9 + fill * 0.97, map.sky[2] * amb * 0.85 + fill * 0.9];
        for li in &map.lights {
            let d = [li.p[0] - q[0], li.p[1] - q[1], li.p[2] - q[2]];
            let dist = hypot3(d[0], d[1], d[2]);
            if dist > li.r || dist < 1e-3 {
                continue;
            }
            let nd = (d[0] * n[0] + d[1] * n[1] + d[2] * n[2]) / dist;
            if nd <= 0.0 || w.raycast(q, [d[0] / dist, d[1] / dist, d[2] / dist], dist - 0.15).is_some() {
                continue;
            }
            let att = (1.0 - dist / li.r).powi(2) * li.i * LAMP * (0.3 + 0.7 * nd) * (0.45 + 0.55 * ao);
            for i in 0..3 {
                c[i] += li.c[i] * att;
            }
        }
        [c, map.sun_color.map(|v| v * sun * SUN)]
    }

    /// Свет вокруг точки для бойцов и оружия: сверху, снизу и солнце, если оно сюда достаёт.
    /// Отражённая часть берётся из уже посчитанных цветов карты, поэтому в красной комнате и отсвет красный.
    pub fn probe(&self, map: &Map, w: &World, faces: &FaceMap, colors: &[u16], p: [f64; 3]) -> Probe {
        let half = |y: f64| -> ([f32; 3], [f64; 3]) {
            let n = [0.0, y, 0.0];
            let mut hits = [None; HEMI_N];
            let [c, sun] = self.direct(map, w, p, n, &mut hits);
            let (t, bi) = basis(n);
            let mut sum = c.map(|v| v as f32);
            for (l, h) in self.hemi.iter().zip(&hits) {
                let Some(h) = h else { continue };
                let d = turn(l, t, bi, n);
                let Some((v, m)) = faces.at(w, h, std::array::from_fn(|i| p[i] + n[i] * 0.03 + d[i] * h.t)) else { continue };
                let Some(col) = colors.get(v as usize * 3..v as usize * 3 + 3) else { continue };
                for ((s, c), a) in sum.iter_mut().zip(col).zip(albedo(m)) {
                    *s += *c as f32 / PACK as f32 * a * BOUNCE / HEMI_N as f32;
                }
            }
            (sum, sun)
        };
        let (up, sun) = half(1.0);
        let (down, _) = half(-1.0);
        // в direct солнце уже умножено на наклон площадки: возвращаем полную силу
        Probe { up, down, sun: sun.map(|v| (v / self.sun[1]) as f32) }
    }
}
/// Сила солнца, ламп и доля отражённого света.
const LAMP: f64 = 1.95;
const SUN: f64 = 1.15;
const BOUNCE: f32 = 0.9;

#[derive(Clone, Copy, Debug, Default)]
pub struct Probe {
    pub up: [f32; 3],
    pub down: [f32; 3],
    pub sun: [f32; 3],
}
impl Probe {
    /// Не темнее заданного: врага и своё оружие должно быть видно в любой комнате.
    pub fn at_least(mut self, min: f32) -> Probe {
        for c in [&mut self.up, &mut self.down] {
            let top = c[0].max(c[1]).max(c[2]).max(1e-3);
            if top < min {
                *c = c.map(|v| (v / top * 0.5 + 0.5) * min);
            }
        }
        self
    }
}

/// Две оси поперёк нормали.
fn basis(n: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let up = if n[1].abs() > 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let t = norm(cross(up, n));
    (t, cross(n, t))
}
fn turn(l: &[f64; 3], t: [f64; 3], bi: [f64; 3], n: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| t[i] * l[0] + bi[i] * l[1] + n[i] * l[2])
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn norm(v: [f64; 3]) -> [f64; 3] {
    let l = hypot3(v[0], v[1], v[2]);
    [v[0] / l, v[1] / l, v[2] / l]
}

/// Тон-кривая: до 0,7 линейно, дальше мягко уходит к 1,5.
pub fn tone(c: f64) -> f64 {
    if c <= 0.7 { c } else { 0.7 + 0.8 * (1.0 - (-(c - 0.7) / 0.8).exp()) }
}

/// Делит работу на куски и раздаёт потокам, по одному на каждое личное состояние из own.
/// С одним состоянием потоков нет вовсе: в браузере их не запустить.
fn parallel<S: Send, A: Sync, B: Send>(own: Vec<S>, src: &[A], dst: &mut [B], f: impl Fn(&mut S, &A, &mut B) + Sync) {
    // куски мельче числа потоков, чтобы тяжёлые места (дом) не достались одному потоку
    const CHUNK: usize = 2048;
    let work = std::sync::Mutex::new(src.chunks(CHUNK).zip(dst.chunks_mut(CHUNK)));
    let run = |mut own: S| loop {
        let Some((a, b)) = work.lock().unwrap().next() else { break };
        a.iter().zip(b).for_each(|(a, b)| f(&mut own, a, b));
    };
    if own.len() < 2 {
        own.into_iter().for_each(run);
        return;
    }
    let run = &run;
    std::thread::scope(|s| {
        for own in own {
            s.spawn(move || run(own));
        }
    });
}

/// Цвета всех вершин по порядку групп, упакованные в u16 (масштаб PACK). Считает в несколько потоков.
/// Сначала прямой свет, потом два отражения: каждый луч полусферы уже знает, в какую вершину он попал.
pub fn bake_colors(map: &Map, w: &World, geom: &Geometry, threads: usize) -> Vec<u16> {
    let pts: Vec<([f64; 3], [f64; 3])> = geom.groups.iter().flat_map(|g| g.pos.iter().copied().zip(g.nrm.iter().copied())).collect();
    /// Прямой свет вершины и куда ушли её лучи: номер вершины и материал.
    #[derive(Clone, Copy)]
    struct Spot {
        c: [f32; 3],
        to: [u32; HEMI_N],
        m: [Mat; HEMI_N],
    }
    let mut spots = vec![Spot { c: [0.0; 3], to: [u32::MAX; HEMI_N], m: [Mat::Clip; HEMI_N] }; pts.len()];
    let light = Lighter::new(map);
    let threads = threads.max(1);
    // у каждого потока своя копия мира: метки обхода внутри не потокобезопасны
    parallel(vec![w.clone(); threads], &pts, &mut spots, |w, &(p, n), s| {
        let mut hits = [None; HEMI_N];
        let [c, sun] = light.direct(map, w, p, n, &mut hits);
        s.c = std::array::from_fn(|k| (c[k] + sun[k]) as f32);
        let (t, bi) = basis(n);
        for (i, h) in hits.iter().enumerate() {
            let Some(h) = h else { continue };
            let d = turn(&light.hemi[i], t, bi, n);
            if let Some((v, m)) = geom.faces.at(w, h, std::array::from_fn(|k| p[k] + n[k] * 0.03 + d[k] * h.t)) {
                (s.to[i], s.m[i]) = (v, m);
            }
        }
    });
    let mut lit: Vec<[f32; 3]> = spots.iter().map(|s| s.c).collect();
    for _ in 0..2 {
        let from = &lit;
        let mut next = vec![[0.0f32; 3]; pts.len()];
        parallel(vec![(); threads], &spots, &mut next, |_, s, d| {
            *d = s.c;
            for (&v, &m) in s.to.iter().zip(&s.m) {
                if v != u32::MAX {
                    let (e, a) = (from[v as usize], albedo(m));
                    for k in 0..3 {
                        d[k] += e[k] * a[k] * BOUNCE / HEMI_N as f32;
                    }
                }
            }
        });
        lit = next;
    }
    lit.iter().flatten().map(|&c| crate::round_half_up(tone(c as f64) * PACK).clamp(0.0, 65535.0) as u16).collect()
}

/// Отпечаток карты: клиент сверяет его, чтобы не натянуть свет от другой версии.
pub fn map_hash(map: &Map) -> u32 {
    let mut h: u32 = 2166136261;
    let mut eat = |v: f64| {
        for b in v.to_le_bytes() {
            h = (h ^ b as u32).wrapping_mul(16777619);
        }
    };
    for b in &map.boxes {
        for v in [b.x0, b.y0, b.z0, b.x1, b.y1, b.z1, b.m as u8 as f64, b.decor as u8 as f64] {
            eat(v);
        }
        if let Some((s, m)) = b.fm {
            eat(s as f64);
            eat(m as u8 as f64);
        }
    }
    for l in &map.lights {
        [l.p[0], l.p[1], l.p[2], l.r, l.c[0], l.c[1], l.c[2], l.i].into_iter().for_each(&mut eat);
    }
    map.sun_dir.into_iter().chain(map.sun_color).chain(map.sky).for_each(eat);
    h
}

/// Заголовок файла света: метка, число вершин, отпечаток карты.
pub const BAKE_MAGIC: &[u8; 4] = b"LSB3";
pub fn write_bake(map: &Map, geom: &Geometry, colors: &[u16]) -> Vec<u8> {
    let mut out = Vec::with_capacity(12 + colors.len() * 2);
    out.extend(BAKE_MAGIC);
    out.extend((geom.verts as u32).to_le_bytes());
    out.extend(map_hash(map).to_le_bytes());
    for c in colors {
        out.extend(c.to_le_bytes());
    }
    out
}
pub fn read_bake(map: &Map, geom: &Geometry, data: &[u8]) -> Option<Vec<u16>> {
    let word = |i: usize| Some(u32::from_le_bytes(data.get(i..i + 4)?.try_into().ok()?));
    if data.get(..4)? != BAKE_MAGIC || word(4)? != geom.verts as u32 || word(8)? != map_hash(map) || data.len() != 12 + geom.verts * 6 {
        return None;
    }
    Some(data[12..].chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect())
}
