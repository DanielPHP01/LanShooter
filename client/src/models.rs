//! Модели: разбор .glb и детали, собранные кодом. Всё лежит в одном буфере, деталь — это отрезок индексов.
use osobnyak_core::json::Json;
use std::collections::HashMap;

/// Материалы: от номера зависят блики и рисунок поверхности (см. MODEL_FS в gfx.rs).
pub mod mat {
    pub const CLOTH: u8 = 0;
    pub const STEEL: u8 = 1;
    pub const WOOD: u8 = 2;
    pub const POLY: u8 = 3;
    pub const SKIN: u8 = 4;
    pub const BRIGHT: u8 = 5;
    pub const BRASS: u8 = 6;
    pub const GLASS: u8 = 7;
    pub const GRIP: u8 = 8;
    pub const LEATHER: u8 = 9;
    pub const GLOW: u8 = 10;
}
/// Чем красим деталь: цвет и материал.
#[derive(Clone, Copy)]
pub struct Ink {
    pub c: [f32; 3],
    pub m: u8,
}
impl From<[f32; 3]> for Ink {
    fn from(c: [f32; 3]) -> Ink {
        Ink { c, m: mat::CLOTH }
    }
}
impl Ink {
    /// Цвет на ребре: краска там стёрта, дерево отполировано руками.
    fn edge(self) -> Ink {
        let k = match self.m {
            mat::STEEL | mat::POLY => 1.55,
            mat::GLOW | mat::GLASS => 1.0,
            _ => 1.14,
        };
        Ink { c: self.c.map(|v| (v * k).min(1.0)), m: self.m }
    }
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Part {
    pub first: i32,
    pub count: i32,
}

/// Вершина — 20 байт: место 3×f32, нормаль 4×i8, цвет 3×u8 и материал.
#[derive(Default)]
pub struct Models {
    pub verts: Vec<u8>,
    pub idx: Vec<u32>,
    parts: HashMap<String, Part>,
}
pub const STRIDE: i32 = 20;

impl Models {
    pub fn get(&self, name: &str) -> Part {
        self.parts.get(name).copied().unwrap_or_default()
    }
    /// Конец буфера индексов: отсюда начнётся следующая деталь.
    pub fn end(&self) -> i32 {
        self.idx.len() as i32
    }
    fn count(&self) -> u32 {
        (self.verts.len() / STRIDE as usize) as u32
    }
    fn vertex(&mut self, p: [f32; 3], n: [f32; 3], ink: Ink) {
        for v in p {
            self.verts.extend(v.to_le_bytes());
        }
        self.verts.extend(n.map(|v| (v.clamp(-1.0, 1.0) * 127.0) as i8 as u8));
        self.verts.push(0);
        self.verts.extend(ink.c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8));
        self.verts.push(ink.m);
    }

    /// Читает .glb из Blender. Узлы плоские, без поворотов; цвет берётся из материала.
    pub fn load_glb(&mut self, d: &[u8]) -> Option<()> {
        let word = |i: usize| Some(u32::from_le_bytes(d.get(i..i + 4)?.try_into().ok()?) as usize);
        if d.get(..4)? != b"glTF" {
            return None;
        }
        let jl = word(12)?;
        let j = Json::parse(std::str::from_utf8(d.get(20..20 + jl)?).ok()?)?;
        let bin = d.get(28 + jl..)?;
        // данные одного массива: байты и число элементов
        let array = |i: usize, size: usize| -> Option<(&[u8], usize)> {
            let a = j.get("accessors").at(i);
            let v = j.get("bufferViews").at(a.get("bufferView").num() as usize);
            let (off, n) = ((v.get("byteOffset").num() + a.get("byteOffset").num()) as usize, a.get("count").num() as usize);
            Some((bin.get(off..off + n * size)?, n))
        };
        for node in j.get("nodes").arr() {
            let first = self.idx.len();
            for p in j.get("meshes").at(node.get("mesh").num() as usize).get("primitives").arr() {
                let at = p.get("attributes");
                let (pos, n) = array(at.get("POSITION").num() as usize, 12)?;
                let (nrm, _) = array(at.get("NORMAL").num() as usize, 12)?;
                let (idx, _) = array(p.get("indices").num() as usize, 2)?;
                let material = j.get("materials").at(p.get("material").num() as usize);
                let code = match material.get("name").str() {
                    "skin" => mat::SKIN,
                    n if n.ends_with("boots") => mat::LEATHER,
                    n if n.ends_with("helmet") || n.ends_with("visor") => mat::POLY,
                    _ => mat::CLOTH,
                };
                let m = material.get("pbrMetallicRoughness").get("baseColorFactor");
                let c = [0, 1, 2].map(|k| m.at(k).opt_num().unwrap_or(1.0) as f32);
                let v3 = |b: &[u8], i: usize| -> [f32; 3] {
                    std::array::from_fn(|k| f32::from_le_bytes(b[i * 12 + k * 4..][..4].try_into().unwrap()))
                };
                let base = self.count();
                for i in 0..n {
                    self.vertex(v3(pos, i), v3(nrm, i), Ink { c, m: code });
                }
                self.idx.extend(idx.chunks_exact(2).map(|b| base + u16::from_le_bytes([b[0], b[1]]) as u32));
            }
            let part = Part { first: first as i32, count: (self.idx.len() - first) as i32 };
            self.parts.insert(node.get("name").str().to_string(), part);
        }
        Some(())
    }

    /// Деталь из простых тел: build рисует, имя запоминается.
    pub fn build(&mut self, name: &str, build: impl FnOnce(&mut Models)) {
        let p = self.part(build);
        self.parts.insert(name.into(), p);
    }
    pub fn part(&mut self, build: impl FnOnce(&mut Models)) -> Part {
        let first = self.end();
        build(self);
        Part { first, count: self.end() - first }
    }
    /// Коробка: центр, размеры, цвет.
    pub fn cube(&mut self, c: [f32; 3], s: [f32; 3], ink: Ink) {
        for axis in 0..3 {
            for sign in [-1.0f32, 1.0] {
                let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                let base = self.count();
                let mut n = [0.0; 3];
                n[axis] = sign;
                for (a, b) in [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)] {
                    let mut p = c;
                    p[axis] += s[axis] * 0.5 * sign;
                    p[u] += s[u] * a;
                    p[v] += s[v] * b;
                    self.vertex(p, n, ink);
                }
                self.idx.extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
            }
        }
    }
    /// Коробка с фаской b на всех рёбрах.
    pub fn block(&mut self, c: [f32; 3], s: [f32; 3], b: f32, ink: Ink) {
        let (f, y, hf, hy) = (-c[2], c[1], s[2] / 2.0, s[1] / 2.0);
        self.prism(
            &[
                [f - hf + b, y - hy], [f + hf - b, y - hy], [f + hf, y - hy + b], [f + hf, y + hy - b],
                [f + hf - b, y + hy], [f - hf + b, y + hy], [f - hf, y + hy - b], [f - hf, y - hy + b],
            ],
            c[0] - s[0] / 2.0, c[0] + s[0] / 2.0, b, ink,
        );
    }

    /// Боковой профиль из точек (вперёд, вверх), выдавленный поперёк от x0 до x1, с фаской b по обоим краям.
    pub fn prism(&mut self, pts: &[[f32; 2]], x0: f32, x1: f32, b: f32, ink: Ink) {
        let mut pts = pts.to_vec();
        pts.dedup_by(|a, b| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() < 1e-6);
        let n = pts.len();
        let area: f32 = (0..n).map(|i| cross2(pts[i], pts[(i + 1) % n])).sum();
        if area < 0.0 {
            pts.reverse();
        }
        // наружные нормали рёбер; в пологих углах сглаживаем, на гранях оставляем излом
        let en: Vec<[f32; 2]> = (0..n).map(|i| {
            let (a, c) = (pts[i], pts[(i + 1) % n]);
            norm2([c[1] - a[1], a[0] - c[0]])
        }).collect();
        let dot = |i: usize| en[(i + n - 1) % n][0] * en[i][0] + en[(i + n - 1) % n][1] * en[i][1];
        let sum = |i: usize| [en[(i + n - 1) % n][0] + en[i][0], en[(i + n - 1) % n][1] + en[i][1]];
        let normal = |i: usize, e: usize| if dot(i) > 0.76 { norm2(sum(i)) } else { en[e] };
        let inner: Vec<[f32; 2]> = (0..n).map(|i| {
            let k = b / (1.0 + dot(i)).max(0.5);
            [pts[i][0] - sum(i)[0] * k, pts[i][1] - sum(i)[1] * k]
        }).collect();
        let at = |x: f32, q: [f32; 2]| [x, q[1], -q[0]];
        for i in 0..n {
            let j = (i + 1) % n;
            let (na, nb) = (normal(i, i), normal(j, i));
            self.quad(
                [at(x0 + b, pts[i]), at(x1 - b, pts[i]), at(x1 - b, pts[j]), at(x0 + b, pts[j])],
                [at(0.0, na), at(0.0, na), at(0.0, nb), at(0.0, nb)], ink,
            );
            if b > 0.0 {
                for (x, sx) in [(x0, -1.0f32), (x1, 1.0)] {
                    let slant = |q: [f32; 2]| [sx * 0.707, q[1] * 0.707, -q[0] * 0.707];
                    let edge = x - sx * b;
                    self.quad([at(edge, pts[i]), at(x, inner[i]), at(x, inner[j]), at(edge, pts[j])], [slant(na), slant(na), slant(nb), slant(nb)], ink.edge());
                }
            }
        }
        let tris = triangulate(&inner);
        for (x, sx) in [(x0, -1.0f32), (x1, 1.0)] {
            let base = self.count();
            for q in &inner {
                self.vertex(at(x, *q), [sx, 0.0, 0.0], ink);
            }
            self.idx.extend(tris.iter().map(|&t| base + t));
        }
    }
    fn quad(&mut self, p: [[f32; 3]; 4], n: [[f32; 3]; 4], ink: Ink) {
        let base = self.count();
        for (p, n) in p.into_iter().zip(n) {
            self.vertex(p, n, ink);
        }
        self.idx.extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
    }

    /// Токарное тело: ось из точки a вдоль d, профиль из точек (вдоль оси, радиус). Концы закрыты крышками.
    /// soft — плавный переход между кольцами, иначе видны ступени.
    pub fn turn(&mut self, a: [f32; 3], d: [f32; 3], prof: &[[f32; 2]], seg: u32, soft: bool, ink: Ink) {
        let d = norm3(d);
        let up = if d[1].abs() > 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        let u = norm3(cross3(d, up));
        let v = cross3(d, u);
        let ring = |m: &mut Models, q: [f32; 2], n: [f32; 2], ink: Ink| {
            let base = m.count();
            for i in 0..=seg {
                let (s, c) = (i as f32 / seg as f32 * std::f32::consts::TAU).sin_cos();
                let r: [f32; 3] = std::array::from_fn(|k| u[k] * c + v[k] * s);
                m.vertex(std::array::from_fn(|k| a[k] + d[k] * q[0] + r[k] * q[1]), std::array::from_fn(|k| r[k] * n[0] + d[k] * n[1]), ink);
            }
            base
        };
        // нормаль отрезка профиля: (поперёк оси, вдоль оси)
        let sn: Vec<[f32; 2]> = prof.windows(2).map(|w| norm2([w[1][0] - w[0][0], w[0][1] - w[1][1]])).collect();
        for (i, w) in prof.windows(2).enumerate() {
            let near = |j: Option<usize>| match j.and_then(|j| sn.get(j)) {
                Some(o) if soft => norm2([o[0] + sn[i][0], o[1] + sn[i][1]]),
                _ => sn[i],
            };
            // короткий косой поясок — это фаска, она светлее
            let l = (w[1][0] - w[0][0]).abs() + (w[1][1] - w[0][1]).abs();
            let ink = if !soft && l < 0.004 && sn[i][0].abs() > 0.3 && sn[i][1].abs() > 0.3 { ink.edge() } else { ink };
            let (p, q) = (ring(self, w[0], near(i.checked_sub(1)), ink), ring(self, w[1], near(Some(i + 1)), ink));
            for k in 0..seg {
                self.idx.extend([p + k, q + k, q + k + 1, p + k, q + k + 1, p + k + 1]);
            }
        }
        let (first, last) = (prof[0], prof[prof.len() - 1]);
        if first != last {
            for (q, side) in [(first, -1.0), (last, 1.0)] {
                if q[1] > 1e-4 {
                    let base = ring(self, q, [0.0, side], ink);
                    for k in 1..seg - 1 {
                        self.idx.extend([base, base + k, base + k + 1]);
                    }
                }
            }
        }
    }
    /// Токарное тело вдоль ствола: в профиле сразу (вперёд, радиус).
    pub fn lathe(&mut self, x: f32, y: f32, prof: &[[f32; 2]], seg: u32, ink: Ink) {
        self.turn([x, y, 0.0], [0.0, 0.0, -1.0], prof, seg, false, ink);
    }
    /// Плоский кружок: дуло, линза, метка прицела.
    pub fn disc(&mut self, c: [f32; 3], d: [f32; 3], r: f32, seg: u32, ink: Ink) {
        // один слой: у плоского токарного тела крышка совпала бы с ним самим и рябила
        let d = norm3(d);
        let up = if d[1].abs() > 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        let u = norm3(cross3(d, up));
        let v = cross3(d, u);
        let base = self.count();
        for i in 0..seg {
            let (s, k) = (i as f32 / seg as f32 * std::f32::consts::TAU).sin_cos();
            self.vertex(std::array::from_fn(|a| c[a] + (u[a] * k + v[a] * s) * r), d, ink);
        }
        for i in 1..seg - 1 {
            self.idx.extend([base, base + i, base + i + 1]);
        }
    }
    /// Палец или рука: цилиндр со скруглёнными концами.
    pub fn capsule(&mut self, a: [f32; 3], b: [f32; 3], ra: f32, rb: f32, seg: u32, ink: Ink) {
        let d = [0, 1, 2].map(|k| b[k] - a[k]);
        let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-5);
        let mut prof = Vec::with_capacity(8);
        for i in 0..4 {
            let (s, c) = (i as f32 / 3.0 * std::f32::consts::FRAC_PI_2).sin_cos();
            prof.push([-ra * c, ra * s]);
        }
        for i in 0..4 {
            let (s, c) = (i as f32 / 3.0 * std::f32::consts::FRAC_PI_2).sin_cos();
            prof.push([l + rb * s, rb * c]);
        }
        self.turn(a, d, &prof, seg, true, ink);
    }
    /// Эллипсоид: ладонь.
    pub fn blob(&mut self, c: [f32; 3], r: [f32; 3], ink: Ink) {
        const SEG: u32 = 14;
        const ROW: u32 = 9;
        let base = self.count();
        for j in 0..=ROW {
            let (sy, cy) = (j as f32 / ROW as f32 * std::f32::consts::PI).sin_cos();
            for i in 0..=SEG {
                let (s, k) = (i as f32 / SEG as f32 * std::f32::consts::TAU).sin_cos();
                let q = [sy * k, cy, sy * s];
                self.vertex(std::array::from_fn(|a| c[a] + q[a] * r[a]), norm3(std::array::from_fn(|a| q[a] / r[a])), ink);
            }
        }
        for j in 0..ROW {
            for i in 0..SEG {
                let k = base + j * (SEG + 1) + i;
                self.idx.extend([k, k + 1, k + SEG + 2, k, k + SEG + 2, k + SEG + 1]);
            }
        }
    }
    /// Труба или конус от a (радиус r0) до b (радиус r1) с крышками.
    pub fn tube(&mut self, a: [f32; 3], b: [f32; 3], r0: f32, r1: f32, ink: Ink) {
        let d = [0, 1, 2].map(|k| b[k] - a[k]);
        let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        self.turn(a, d, &[[0.0, r0], [l, r1]], 12, false, ink);
    }
}

fn cross2(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[1] - b[0] * a[1]
}
fn norm2(v: [f32; 2]) -> [f32; 2] {
    let l = (v[0] * v[0] + v[1] * v[1]).sqrt().max(1e-9);
    [v[0] / l, v[1] / l]
}
fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn norm3(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-9);
    v.map(|x| x / l)
}
/// Точки дуги: центр, радиус, углы в градусах, число отрезков.
pub fn arc(c: [f32; 2], r: f32, a0: f32, a1: f32, n: usize) -> Vec<[f32; 2]> {
    (0..=n).map(|i| {
        let (s, k) = (a0 + (a1 - a0) * i as f32 / n as f32).to_radians().sin_cos();
        [c[0] + r * k, c[1] + r * s]
    }).collect()
}
/// Полоса толщиной t вдоль ломаной: спусковая скоба, антабка.
pub fn band(path: &[[f32; 2]], t: f32) -> Vec<[f32; 2]> {
    let n = path.len();
    let side = |k: f32| {
        (0..n).map(move |i| {
            let (a, b) = (path[i.saturating_sub(1)], path[(i + 1).min(n - 1)]);
            let d = norm2([b[0] - a[0], b[1] - a[1]]);
            [path[i][0] - d[1] * k, path[i][1] + d[0] * k]
        }).collect::<Vec<_>>()
    };
    let mut out = side(t / 2.0);
    out.extend(side(-t / 2.0).into_iter().rev());
    out
}

/// Разбивает простой многоугольник (обход против часовой) на треугольники, отрезая «уши».
fn triangulate(p: &[[f32; 2]]) -> Vec<u32> {
    let mut left: Vec<usize> = (0..p.len()).collect();
    let mut out = Vec::new();
    let turn = |a: usize, b: usize, c: usize| cross2([p[b][0] - p[a][0], p[b][1] - p[a][1]], [p[c][0] - p[a][0], p[c][1] - p[a][1]]);
    while left.len() > 3 {
        let n = left.len();
        let ear = (0..n).find(|&i| {
            let (a, b, c) = (left[(i + n - 1) % n], left[i], left[(i + 1) % n]);
            turn(a, b, c) > 1e-10 && left.iter().all(|&q| q == a || q == b || q == c || turn(a, b, q) < 0.0 || turn(b, c, q) < 0.0 || turn(c, a, q) < 0.0)
        });
        // вырожденный остаток: отрезаем любой угол, площади в нём почти нет
        let i = ear.unwrap_or(0);
        out.extend([left[(i + n - 1) % n], left[i], left[(i + 1) % n]].map(|v| v as u32));
        left.remove(i);
    }
    out.extend(left.iter().map(|&v| v as u32));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Шейдер рассчитывает на это: материал он берёт из вершин и считает его одинаковым на всём треугольнике.
    #[test]
    fn one_material_per_triangle() {
        let mut m = Models::default();
        m.load_glb(include_bytes!("../../web/actors.glb")).unwrap();
        crate::guns::build(&mut m);
        crate::guns::build_props(&mut m);
        let of = |i: u32| m.verts[i as usize * STRIDE as usize + 19];
        assert!(m.idx.len() > 30000);
        assert!(m.idx.chunks_exact(3).all(|t| of(t[0]) == of(t[1]) && of(t[1]) == of(t[2])));
    }

    #[test]
    fn concave_shapes_keep_their_area() {
        let area = |p: &[[f32; 2]]| triangulate(p).chunks_exact(3).map(|t| {
            let [a, b, c] = [0, 1, 2].map(|k| p[t[k] as usize]);
            let s = cross2([b[0] - a[0], b[1] - a[1]], [c[0] - a[0], c[1] - a[1]]) / 2.0;
            assert!(s > -1e-6, "треугольник вывернут");
            s
        }).sum::<f32>();
        let l = [[0.0, 0.0], [2.0, 0.0], [2.0, 1.0], [1.0, 1.0], [1.0, 3.0], [0.0, 3.0]];
        assert!((area(&l) - 4.0).abs() < 1e-5);
        let mut guard = band(&arc([0.0, 0.0], 1.0, 180.0, 360.0, 12), 0.1);
        guard.reverse();
        let a = area(&guard).abs();
        assert!((a - 0.314).abs() < 0.01, "{a}");
    }
}
