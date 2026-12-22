//! Геометрия карты и запекание света в вершины. Сервер считает свет при старте и отдаёт готовый буфер,
//! клиент строит геометрию сам: код общий, поэтому порядок вершин совпадает.
use crate::hypot3;
use crate::map::{BBox, Map, Mat, MATS};
use crate::world::World;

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
}
pub struct Geometry {
    /// По одной группе на материал, в алфавитном порядке материалов.
    pub groups: Vec<Group>,
    pub verts: usize,
    /// Сколько граней выброшено, потому что их не видно.
    pub culled: usize,
}

pub fn build_geometry(map: &Map, w: &World, cell: f64) -> Geometry {
    let mut by_mat: Vec<Group> = MATS.iter().map(|&mat| Group { mat, pos: vec![], nrm: vec![], uv: vec![], idx: vec![] }).collect();
    let mut culled = 0;
    let at = |f: &Face, a: f64, c: f64| -> [f64; 3] { std::array::from_fn(|i| f.o[i] + f.u[i] * a + f.v[i] * c) };
    for b in &map.boxes {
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
    by_mat.retain(|g| !g.pos.is_empty());
    let verts = by_mat.iter().map(|g| g.pos.len()).sum();
    Geometry { groups: by_mat, verts, culled }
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

    /// Яркость в точке до тон-кривой: солнце с мягкой полутенью, небо с затенением углов, лампы.
    pub fn at(&self, map: &Map, w: &World, p: [f64; 3], n: [f64; 3]) -> [f64; 3] {
        let q: [f64; 3] = std::array::from_fn(|i| p[i] + n[i] * 0.03);
        let up = if n[1].abs() > 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        let t = norm(cross(up, n));
        let bi = cross(n, t);

        // небо и затенение: один луч на направление полусферы
        let (mut vis, mut ao) = (0.0, 0.0);
        for l in &self.hemi {
            let d = std::array::from_fn(|i| t[i] * l[0] + bi[i] * l[1] + n[i] * l[2]);
            match w.raycast(q, d, SKY_R) {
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

        // небо, закрытое стенами, и углы темнее; плюс отражённый свет от стен и пола
        let amb = (0.1 + 0.5 * vis) * (0.28 + 0.72 * ao);
        let fill = 0.035 + 0.03 * ao;
        let mut c = [
            map.sun_color[0] * sun * 0.95 + map.sky[0] * amb * 0.95 + fill,
            map.sun_color[1] * sun * 0.95 + map.sky[1] * amb * 0.9 + fill * 0.97,
            map.sun_color[2] * sun * 0.95 + map.sky[2] * amb * 0.85 + fill * 0.9,
        ];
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
            let att = (1.0 - dist / li.r).powi(2) * li.i * (0.3 + 0.7 * nd) * (0.45 + 0.55 * ao);
            for i in 0..3 {
                c[i] += li.c[i] * att;
            }
        }
        c
    }

    /// Средняя яркость для персонажей и оружия.
    pub fn level(&self, map: &Map, w: &World, p: [f64; 3]) -> f64 {
        let c = self.at(map, w, p, [0.0, 1.0, 0.0]);
        ((tone(c[0]) + tone(c[1]) + tone(c[2])) / 3.0).clamp(0.35, 1.35)
    }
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

/// Цвета всех вершин по порядку групп, упакованные в u16 (масштаб PACK). Считает в несколько потоков.
pub fn bake_colors(map: &Map, w: &World, geom: &Geometry, threads: usize) -> Vec<u16> {
    let pts: Vec<([f64; 3], [f64; 3])> = geom.groups.iter().flat_map(|g| g.pos.iter().copied().zip(g.nrm.iter().copied())).collect();
    let mut out = vec![0u16; pts.len() * 3];
    let light = Lighter::new(map);
    // куски мельче числа потоков, чтобы тяжёлые места (дом) не достались одному потоку
    const CHUNK: usize = 2048;
    let work = std::sync::Mutex::new(pts.chunks(CHUNK).zip(out.chunks_mut(CHUNK * 3)));
    std::thread::scope(|s| {
        for _ in 0..threads.max(1) {
            // у каждого потока своя копия мира: метки обхода внутри не потокобезопасны
            let (w, light, work) = (w.clone(), &light, &work);
            s.spawn(move || loop {
                let Some((src, dst)) = work.lock().unwrap().next() else { break };
                for (i, &(p, n)) in src.iter().enumerate() {
                    let c = light.at(map, &w, p, n);
                    for k in 0..3 {
                        dst[i * 3 + k] = crate::round_half_up(tone(c[k]) * PACK).clamp(0.0, 65535.0) as u16;
                    }
                }
            });
        }
    });
    out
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
pub const BAKE_MAGIC: &[u8; 4] = b"LSB2";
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
