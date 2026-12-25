//! Свет карты в одной текстуре. Сервер считает его для частой сетки точек на каждой грани. Здесь сетка грани
//! становится прямоугольником текстуры, а сама грань — двумя треугольниками. Видеокарте остаётся в десятки раз
//! меньше вершин, а свет между точками она сглаживает сама.
use osobnyak_core::map::Mat;
use osobnyak_core::mapgeom::Geometry;

/// Ширина текстуры: столько умеет любая видеокарта с WebGL2, самая широкая сетка — 161 точка.
const W: usize = 1024;
/// Чисел в вершине: место, текстура, место в текстуре света, материал.
pub const FLOATS: usize = 8;

/// Грань карты: четыре вершины подряд, начиная с first.
pub struct Quad {
    pub mat: Mat,
    pub first: u32,
    pub lo: [f64; 3],
    pub hi: [f64; 3],
}
pub struct Lightmap {
    pub w: usize,
    pub h: usize,
    /// RGB по 10 бит: полная яркость та же, что у 65535 в запечённом свете.
    pub px: Vec<u32>,
    pub verts: Vec<f32>,
    pub quads: Vec<Quad>,
}

fn texel(c: &[u16]) -> u32 {
    let k = |v: u16| (v as u32 * 1023 + 32767) / 65535;
    k(c[0]) | k(c[1]) << 10 | k(c[2]) << 20 | 3 << 30
}

/// Раскладывает прямоугольники по полкам: от высоких к низким, слева направо. Возвращает углы и общую высоту.
fn shelves(sizes: &[(usize, usize)]) -> (Vec<(usize, usize)>, usize) {
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse((sizes[i].1, sizes[i].0)));
    let mut at = vec![(0, 0); sizes.len()];
    let (mut x, mut y, mut tall) = (0, 0, 0);
    for i in order {
        let (w, h) = sizes[i];
        if x + w > W {
            (x, y, tall) = (0, y + tall, 0);
        }
        at[i] = (x, y);
        x += w;
        tall = tall.max(h);
    }
    (at, y + tall)
}

pub fn build(geom: &Geometry, colors: &[u16]) -> Lightmap {
    // вокруг каждой грани рамка в одну точку: сглаживание не должно зацепить соседей
    let sizes: Vec<(usize, usize)> = geom.groups.iter().flat_map(|g| &g.grids).map(|&[_, nu, nv]| (nu as usize + 3, nv as usize + 3)).collect();
    let (at, h) = shelves(&sizes);
    let mut out = Lightmap { w: W, h: h.max(1), px: vec![0; W * h.max(1)], verts: Vec::with_capacity(sizes.len() * 4 * FLOATS), quads: Vec::with_capacity(sizes.len()) };
    let mut spots = at.into_iter();
    let mut base = 0;
    for g in &geom.groups {
        for &[first, nu, nv] in &g.grids {
            let (x0, y0) = spots.next().unwrap_or_default();
            let (first, nu, nv) = (first as usize, nu as usize, nv as usize);
            let point = |i: usize, j: usize| first + j * (nu + 1) + i;
            for y in 0..nv + 3 {
                for x in 0..nu + 3 {
                    let v = base + point(x.saturating_sub(1).min(nu), y.saturating_sub(1).min(nv));
                    out.px[(y0 + y) * W + x0 + x] = colors.get(v * 3..v * 3 + 3).map_or(0, texel);
                }
            }
            let mut q = Quad { mat: g.mat, first: (out.verts.len() / FLOATS) as u32, lo: [f64::INFINITY; 3], hi: [f64::NEG_INFINITY; 3] };
            for (i, j) in [(0, 0), (nu, 0), (nu, nv), (0, nv)] {
                let (p, uv) = (g.pos[point(i, j)], g.uv[point(i, j)]);
                for k in 0..3 {
                    q.lo[k] = q.lo[k].min(p[k]);
                    q.hi[k] = q.hi[k].max(p[k]);
                }
                out.verts.extend(p.iter().chain(&uv).map(|&c| c as f32));
                out.verts.extend([(x0 + i) as f32 + 1.5, (y0 + j) as f32 + 1.5].iter().zip([W, out.h]).map(|(c, n)| c / n as f32));
                out.verts.push(g.mat as u8 as f32);
            }
            out.quads.push(q);
        }
        base += g.pos.len();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use osobnyak_core::map::mansion;
    use osobnyak_core::mapgeom::{build_geometry, CELL};
    use osobnyak_core::world::World;

    /// Берёт свет так же, как видеокарта: среднее четырёх соседних точек с весами.
    fn sample(l: &Lightmap, u: f32, v: f32) -> [f64; 3] {
        let (x, y) = (u as f64 * l.w as f64 - 0.5, v as f64 * l.h as f64 - 0.5);
        let (i, j, a, b) = (x.floor() as usize, y.floor() as usize, x.fract(), y.fract());
        std::array::from_fn(|k| {
            let at = |x: usize, y: usize| (l.px[y * l.w + x] >> (10 * k) & 1023) as f64 / 1023.0;
            (at(i, j) * (1.0 - a) + at(i + 1, j) * a) * (1.0 - b) + (at(i, j + 1) * (1.0 - a) + at(i + 1, j + 1) * a) * b
        })
    }

    #[test]
    fn every_baked_point_is_kept() {
        let map = mansion();
        let geom = build_geometry(&map, &World::new(&map.boxes), CELL);
        // у каждой вершины свой цвет: если грани перепутаны или задевают друг друга, это сразу видно
        let colors: Vec<u16> = (0..geom.verts * 3).map(|i| (i.wrapping_mul(40503) % 60000) as u16).collect();
        let l = build(&geom, &colors);
        assert!(l.w <= 2048 && l.h <= 2048, "{}x{}", l.w, l.h);
        assert_eq!(l.verts.len(), l.quads.len() * 4 * FLOATS);
        let (mut quads, mut base) = (l.quads.iter(), 0);
        for g in &geom.groups {
            for &[first, nu, nv] in &g.grids {
                let q = quads.next().unwrap();
                assert!(q.mat == g.mat);
                let c = |n: usize| &l.verts[(q.first as usize + n) * FLOATS..][..FLOATS];
                for (i, j) in [(0, 0), (nu, 0), (nu, nv), (0, nv), (nu / 2, nv / 2)] {
                    let (a, b) = (i as f32 / nu as f32, j as f32 / nv as f32);
                    let mix = |k: usize| c(0)[k] + (c(1)[k] - c(0)[k]) * a + (c(3)[k] - c(0)[k]) * b;
                    let v = (first + j * (nu + 1) + i) as usize;
                    for k in 0..3 {
                        assert!((mix(k) as f64 - g.pos[v][k]).abs() < 1e-3, "вершина уехала");
                    }
                    let got = sample(&l, mix(5), mix(6));
                    for k in 0..3 {
                        let want = colors[(base + v) * 3 + k] as f64 / 65535.0;
                        assert!((got[k] - want).abs() < 0.004, "{} вместо {want}", got[k]);
                    }
                }
            }
            base += g.pos.len();
        }
        println!("{} граней, текстура {}x{}, вершин было {}", l.quads.len(), l.w, l.h, geom.verts);
    }
}
