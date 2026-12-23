//! Модели: разбор .glb и детали, собранные кодом. Всё лежит в одном буфере, деталь — это отрезок индексов.
use osobnyak_core::hypot3;
use osobnyak_core::json::Json;
use std::collections::HashMap;

#[derive(Clone, Copy, Default, Debug)]
pub struct Part {
    pub first: i32,
    pub count: i32,
}

/// Вершина — 20 байт: место 3×f32, нормаль 4×i8, цвет 4×u8.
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
    fn count(&self) -> u32 {
        (self.verts.len() / STRIDE as usize) as u32
    }
    fn vertex(&mut self, p: [f32; 3], n: [f32; 3], c: [f32; 3]) {
        for v in p {
            self.verts.extend(v.to_le_bytes());
        }
        self.verts.extend(n.map(|v| (v.clamp(-1.0, 1.0) * 127.0) as i8 as u8));
        self.verts.push(0);
        self.verts.extend(c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8));
        self.verts.push(255);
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
                let m = j.get("materials").at(p.get("material").num() as usize).get("pbrMetallicRoughness").get("baseColorFactor");
                let c = [0, 1, 2].map(|k| m.at(k).opt_num().unwrap_or(1.0) as f32);
                let v3 = |b: &[u8], i: usize| -> [f32; 3] {
                    std::array::from_fn(|k| f32::from_le_bytes(b[i * 12 + k * 4..][..4].try_into().unwrap()))
                };
                let base = self.count();
                for i in 0..n {
                    self.vertex(v3(pos, i), v3(nrm, i), c);
                }
                self.idx.extend(idx.chunks_exact(2).map(|b| base + u16::from_le_bytes([b[0], b[1]]) as u32));
            }
            let part = Part { first: first as i32, count: (self.idx.len() - first) as i32 };
            self.parts.insert(node.get("name").str().to_string(), part);
        }
        Some(())
    }

    /// Чего нет в файлах из Blender, собираем из коробок и трубок: дробовик, кочерга, гранаты, заряд.
    pub fn build_props(&mut self) {
        const STEEL: [f32; 3] = [0.3, 0.31, 0.34];
        const DARK: [f32; 3] = [0.13, 0.13, 0.15];
        const WOOD: [f32; 3] = [0.47, 0.29, 0.15];
        self.build("wpn_shotgun", |m| {
            m.tube([0.0, 0.035, -0.18], [0.0, 0.035, -0.86], 0.021, 0.021, STEEL);
            m.tube([0.0, -0.008, -0.18], [0.0, -0.008, -0.74], 0.018, 0.018, DARK);
            m.cube([0.0, 0.01, -0.08], [0.052, 0.1, 0.26], STEEL);
            m.cube([0.0, 0.066, -0.06], [0.02, 0.014, 0.2], DARK);
            m.cube([0.0, -0.01, -0.48], [0.056, 0.058, 0.19], WOOD);
            m.cube([0.0, -0.07, 0.07], [0.042, 0.13, 0.06], WOOD);
            m.cube([0.0, -0.025, 0.2], [0.046, 0.09, 0.24], WOOD);
            m.cube([0.0, -0.045, 0.35], [0.05, 0.14, 0.1], WOOD);
            m.cube([0.0, 0.062, -0.85], [0.008, 0.014, 0.012], [0.85, 0.8, 0.6]);
        });
        self.build("wpn_poker", |m| {
            m.tube([0.0, -0.09, 0.05], [0.0, 0.0, -0.06], 0.019, 0.017, WOOD);
            m.tube([0.0, 0.0, -0.06], [0.0, 0.42, -0.6], 0.011, 0.009, DARK);
            m.tube([0.0, 0.42, -0.6], [0.0, 0.5, -0.7], 0.009, 0.002, STEEL);
            m.tube([0.0, 0.42, -0.6], [0.0, 0.36, -0.69], 0.01, 0.004, STEEL);
            m.tube([0.0, -0.105, 0.068], [0.0, -0.085, 0.044], 0.026, 0.026, [0.62, 0.5, 0.22]);
        });
        for (name, body, band) in [("frag", [0.2, 0.27, 0.13], [0.7, 0.62, 0.2]), ("smoke", [0.45, 0.47, 0.5], [0.85, 0.85, 0.88])] {
            self.build(name, |m| {
                m.tube([0.0, -0.06, 0.0], [0.0, 0.05, 0.0], 0.045, 0.045, body);
                m.tube([0.0, -0.01, 0.0], [0.0, 0.015, 0.0], 0.047, 0.047, band);
                m.tube([0.0, 0.05, 0.0], [0.0, 0.085, 0.0], 0.02, 0.018, STEEL);
                m.cube([0.03, 0.05, 0.0], [0.012, 0.08, 0.02], STEEL);
            });
        }
        // заряд: три шашки, стянутые лентой, и пульт
        self.build("charge", |m| {
            for x in [-0.075, 0.0, 0.075] {
                m.tube([x, 0.045, -0.17], [x, 0.045, 0.17], 0.04, 0.04, [0.62, 0.2, 0.13]);
            }
            m.cube([0.0, 0.045, -0.09], [0.25, 0.092, 0.035], DARK);
            m.cube([0.0, 0.045, 0.09], [0.25, 0.092, 0.035], DARK);
            m.cube([0.0, 0.1, 0.0], [0.13, 0.035, 0.1], [0.2, 0.23, 0.2]);
            m.cube([0.0, 0.119, -0.012], [0.09, 0.006, 0.04], [0.55, 0.75, 0.4]);
            m.tube([0.05, 0.1, 0.035], [0.05, 0.22, 0.05], 0.004, 0.003, STEEL);
        });
    }

    /// Деталь из простых тел: build рисует, имя запоминается.
    pub fn build(&mut self, name: &str, build: impl FnOnce(&mut Models)) {
        let first = self.idx.len();
        build(self);
        self.parts.insert(name.into(), Part { first: first as i32, count: (self.idx.len() - first) as i32 });
    }
    /// Коробка: центр, размеры, цвет.
    pub fn cube(&mut self, c: [f32; 3], s: [f32; 3], col: [f32; 3]) {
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
                    self.vertex(p, n, col);
                }
                self.idx.extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
            }
        }
    }
    /// Труба или конус от a (радиус r0) до b (радиус r1) с крышками.
    pub fn tube(&mut self, a: [f32; 3], b: [f32; 3], r0: f32, r1: f32, col: [f32; 3]) {
        const N: u32 = 12;
        let d = [0, 1, 2].map(|k| (b[k] - a[k]) as f64);
        let l = hypot3(d[0], d[1], d[2]).max(1e-6);
        let d = d.map(|v| (v / l) as f32);
        let up = if d[1].abs() > 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        let cross = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        let u = cross(d, up);
        let ul = (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt();
        let u = u.map(|v| v / ul);
        let v = cross(d, u);
        let base = self.count();
        for i in 0..=N {
            let (s, c) = (i as f32 / N as f32 * std::f32::consts::TAU).sin_cos();
            let n: [f32; 3] = std::array::from_fn(|k| u[k] * c + v[k] * s);
            for (p, r, cap) in [(a, r0, -1.0), (b, r1, 1.0)] {
                let q = std::array::from_fn(|k| p[k] + n[k] * r);
                self.vertex(q, n, col);
                self.vertex(q, d.map(|x| x * cap), col);
            }
        }
        for i in 0..N {
            let k = base + i * 4;
            self.idx.extend([k, k + 2, k + 6, k, k + 6, k + 4]);
            if i > 0 && i < N {
                self.idx.extend([base + 1, k + 1, k + 5, base + 3, k + 3, k + 7]);
            }
        }
    }
}
