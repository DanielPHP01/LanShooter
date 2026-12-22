//! Отрисовка: карта кусками, небо, модели и плоские спрайты эффектов. Четыре шейдера на всю игру.
use crate::m4::{Camera, M4};
use crate::models::{Models, Part, STRIDE};
use crate::sys::*;
use osobnyak_core::map::{Map, Mat, MATS};
use osobnyak_core::mapgeom::Geometry;
use osobnyak_core::{hypot3, textures};

const FOG: &str = "
uniform vec3 fogc;
vec3 fog(vec3 c, float d) { return mix(c, fogc, smoothstep(48.0, 250.0, d)); }
";
const FOG_COLOR: [f32; 3] = [0.8, 0.83, 0.84];

const WORLD_VS: &str = "
layout(location=0) in vec3 p; layout(location=1) in vec2 uv; layout(location=2) in vec3 col; layout(location=3) in float lay;
uniform mat4 vp; out vec2 v_uv; out vec3 v_col; out float v_lay; out float v_d;
void main() { gl_Position = vp * vec4(p, 1.0); v_uv = uv; v_col = col * 1.638375; v_lay = lay; v_d = gl_Position.w; }";
const WORLD_FS: &str = "
precision highp sampler2DArray;
in vec2 v_uv; in vec3 v_col; in float v_lay; in float v_d; out vec4 o;
uniform sampler2DArray tex; uniform float alpha; uniform float time;
void main() {
  vec2 uv = v_uv;
  if (alpha < 1.0) uv += 0.04 * vec2(sin(time + v_uv.y * 9.0), cos(time * 0.8 + v_uv.x * 9.0));
  o = vec4(fog(texture(tex, vec3(uv, floor(v_lay + 0.5))).rgb * v_col, v_d), alpha);
}";

const SKY_VS: &str = "
uniform vec3 rt, up, fw; out vec3 v_dir;
void main() {
  vec2 q = vec2(gl_VertexID == 1 ? 3.0 : -1.0, gl_VertexID == 2 ? 3.0 : -1.0);
  v_dir = fw + rt * q.x + up * q.y; gl_Position = vec4(q, 1.0, 1.0);
}";
const SKY_FS: &str = "
in vec3 v_dir; out vec4 o; uniform vec3 sun; uniform float time;
float h(vec2 p) { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5); }
float n(vec2 p) { vec2 i = floor(p), f = fract(p); f = f * f * (3.0 - 2.0 * f);
  return mix(mix(h(i), h(i + vec2(1, 0)), f.x), mix(h(i + vec2(0, 1)), h(i + vec2(1, 1)), f.x), f.y); }
void main() {
  vec3 d = normalize(v_dir);
  vec3 c = d.y < 0.0 ? vec3(0.36, 0.34, 0.31) : mix(vec3(0.8, 0.83, 0.84), vec3(0.34, 0.55, 0.86), sqrt(d.y));
  float s = max(0.0, dot(d, sun));
  if (d.y > 0.02) {
    vec2 q = d.xz / (d.y + 0.15) * 1.6 + time * 0.004;
    float k = n(q) * 0.55 + n(q * 2.3 + 7.0) * 0.3 + n(q * 5.1) * 0.15;
    c = mix(c, vec3(0.93, 0.93, 0.92) + 0.07 * s, smoothstep(0.5, 0.85, k) * smoothstep(0.02, 0.2, d.y) * 0.75);
  }
  c += (pow(s, 60.0) * 1.1 + pow(s, 8.0) * 0.14) * vec3(1.0, 0.93, 0.72);
  o = vec4(c, 1.0);
}";

const MODEL_VS: &str = "
layout(location=0) in vec3 p; layout(location=1) in vec3 n; layout(location=2) in vec3 col;
uniform mat4 vp, m; uniform vec3 sun; out vec3 v_col; out float v_d;
void main() {
  vec3 w = normalize(mat3(m) * n);
  gl_Position = vp * (m * vec4(p, 1.0));
  v_col = col * (0.9 + 0.2 * w.y + 0.2 * dot(w, sun)); v_d = gl_Position.w;
}";
const MODEL_FS: &str = "
in vec3 v_col; in float v_d; out vec4 o; uniform float light;
void main() { o = vec4(fog(v_col * light, v_d), 1.0); }";

const SPRITE_VS: &str = "
layout(location=0) in vec3 p; layout(location=1) in vec3 uk; layout(location=2) in vec4 col;
uniform mat4 vp; out vec3 v_uk; out vec4 v_col;
void main() { gl_Position = vp * vec4(p, 1.0); v_uk = uk; v_col = col; }";
const SPRITE_FS: &str = "
in vec3 v_uk; in vec4 v_col; out vec4 o;
void main() {
  vec2 q = v_uk.xy; float r = length(q), a = 1.0, add = 1.0; vec3 c = v_col.rgb;
  int k = int(v_uk.z + 0.5);
  if (k == 0) a = 1.0 - smoothstep(0.55, 1.0, r);                       // искра, кровь
  else if (k == 1) {                                                     // вспышка: звезда
    float t = atan(q.y, q.x), ray = pow(abs(cos(t * 3.5)), 14.0) * (1.0 - smoothstep(0.2, 1.0, r));
    float core = exp(-r * r * 9.0);
    a = clamp(core + ray * 0.8, 0.0, 1.0) * (1.0 - smoothstep(0.8, 1.0, r)); add = 0.0;
    c = mix(c, vec3(1.0, 0.98, 0.88), core);
  }
  else if (k == 3) { a = 1.0 - smoothstep(0.05, 1.0, r); }               // тень под ногами
  else if (k == 4) { a = (1.0 - smoothstep(0.15, 1.0, r)); a *= a; }     // дым
  else if (k == 5) { a = 1.0 - abs(q.y); add = 0.0; }                    // след пули
  a *= v_col.a;
  o = vec4(c * a, a * add);
}";

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Round = 0,
    Star = 1,
    Flat = 2,
    Shadow = 3,
    #[allow(dead_code)]
    Smoke = 4,
    Tracer = 5,
}

/// Набор спрайтов на кадр: по 6 вершин, в вершине 10 чисел.
#[derive(Default)]
pub struct Sprites {
    data: Vec<f32>,
}
impl Sprites {
    /// Прямоугольник с центром c и полуосями u, v; цвета у двух концов оси u.
    pub fn quad2(&mut self, c: [f64; 3], u: [f64; 3], v: [f64; 3], c0: [f32; 4], c1: [f32; 4], kind: Kind) {
        for (a, b) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            for k in 0..3 {
                self.data.push((c[k] + u[k] * a + v[k] * b) as f32);
            }
            self.data.extend([a as f32, b as f32, kind as u8 as f32]);
            self.data.extend(if a < 0.0 { c0 } else { c1 });
        }
    }
    pub fn quad(&mut self, c: [f64; 3], u: [f64; 3], v: [f64; 3], col: [f32; 4], kind: Kind) {
        self.quad2(c, u, v, col, col, kind);
    }
    /// Лицом к камере, с поворотом rot.
    pub fn billboard(&mut self, cam: &Camera, c: [f64; 3], half: f64, rot: f64, col: [f32; 4], kind: Kind) {
        let (s, k) = rot.sin_cos();
        let u = std::array::from_fn(|i| (cam.right[i] * k + cam.up[i] * s) * half);
        let v = std::array::from_fn(|i| (cam.up[i] * k - cam.right[i] * s) * half);
        self.quad(c, u, v, col, kind);
    }
}

struct Prog {
    id: i32,
    u: Vec<(&'static str, i32)>,
}
impl Prog {
    fn new(vs: &str, fs: &str, names: &[&'static str]) -> Prog {
        let id = gl_program(vs, fs);
        Prog { id, u: names.iter().map(|n| (*n, gl_uniform(id, n))).collect() }
    }
    fn at(&self, n: &str) -> i32 {
        self.u.iter().find(|u| u.0 == n).map_or(0, |u| u.1)
    }
    fn v3(&self, n: &str, v: [f32; 3]) {
        gl_u3(self.at(n), v[0], v[1], v[2]);
    }
}

/// Кусок карты: его рисуем, только если коробка попала в кадр.
struct Chunk {
    lo: [f64; 3],
    hi: [f64; 3],
    first: i32,
    count: i32,
}

pub struct Gfx {
    world: Prog,
    sky: Prog,
    model: Prog,
    sprite: Prog,
    world_vao: i32,
    model_vao: i32,
    sprite_vao: i32,
    sprite_buf: i32,
    tex: i32,
    chunks: Vec<Chunk>,
    water: (i32, i32),
    sun: [f32; 3],
    /// Для счётчика в отладке.
    pub calls: u32,
    pub tris: u32,
}

const CHUNK: f64 = 12.0;

impl Gfx {
    pub fn new(map: &Map, geom: &Geometry, colors: &[u16], models: &Models) -> Gfx {
        let fog = |fs: &str| format!("{FOG}{fs}");
        let world = Prog::new(WORLD_VS, &fog(WORLD_FS), &["vp", "alpha", "time", "fogc"]);
        let sky = Prog::new(SKY_VS, SKY_FS, &["rt", "up", "fw", "sun", "time"]);
        let model = Prog::new(MODEL_VS, &fog(MODEL_FS), &["vp", "m", "sun", "light", "fogc"]);
        let sprite = Prog::new(SPRITE_VS, SPRITE_FS, &["vp"]);

        // карта: вершины подряд, треугольники разложены по квадратам 12×12 м
        let mut v: Vec<u8> = Vec::with_capacity(geom.verts * 28);
        let mut cells: Vec<(i64, Vec<u32>, [f64; 3], [f64; 3])> = Vec::new();
        let mut water = Vec::new();
        let mut col = colors.chunks_exact(3);
        let mut base = 0u32;
        for g in &geom.groups {
            for (p, uv) in g.pos.iter().zip(&g.uv) {
                for c in p.iter().chain(uv) {
                    v.extend((*c as f32).to_le_bytes());
                }
                for c in col.next().unwrap_or(&[0; 3]).iter().chain(&[g.mat as u16]) {
                    v.extend(c.to_le_bytes());
                }
            }
            if g.mat == Mat::Water {
                water.extend(g.idx.iter().map(|i| i + base));
            } else {
                for t in g.idx.chunks_exact(3) {
                    let p = t.iter().map(|&i| g.pos[i as usize]);
                    let mid = p.clone().fold([0.0; 3], |a, q| std::array::from_fn(|k| a[k] + q[k] / 3.0));
                    let key = (mid[0] / CHUNK).floor() as i64 * 1000 + (mid[2] / CHUNK).floor() as i64;
                    let i = cells.iter().position(|c| c.0 == key).unwrap_or_else(|| {
                        cells.push((key, vec![], [f64::INFINITY; 3], [f64::NEG_INFINITY; 3]));
                        cells.len() - 1
                    });
                    let c = &mut cells[i];
                    c.1.extend(t.iter().map(|i| i + base));
                    for q in p {
                        for k in 0..3 {
                            c.2[k] = c.2[k].min(q[k]);
                            c.3[k] = c.3[k].max(q[k]);
                        }
                    }
                }
            }
            base += g.pos.len() as u32;
        }
        let mut idx = Vec::new();
        let chunks = cells.into_iter().map(|(_, list, lo, hi)| {
            let first = idx.len() as i32;
            let count = list.len() as i32;
            idx.extend(list);
            Chunk { lo, hi, first, count }
        }).collect();
        let water_at = (idx.len() as i32, water.len() as i32);
        idx.extend(water);
        let world_vao = vao(&v, false, 28, &[(3, FLOAT, 0, 0), (2, FLOAT, 0, 12), (3, USHORT, 1, 20), (1, USHORT, 0, 26)], Some(&idx)).0;

        let model_vao = vao(&models.verts, false, STRIDE, &[(3, FLOAT, 0, 0), (3, BYTE, 1, 12), (3, UBYTE, 1, 16)], Some(&models.idx)).0;
        let (sprite_vao, sprite_buf) = vao(&[], true, 40, &[(3, FLOAT, 0, 0), (3, FLOAT, 0, 12), (4, FLOAT, 0, 24)], None);

        // текстуры рисуются сверху вниз, а координата v растёт вверх: переворачиваем строки
        let row = textures::N * 4;
        let mut px = Vec::with_capacity(MATS.len() * row * textures::N);
        for m in MATS {
            for r in textures::paint(m).chunks_exact(row).rev() {
                px.extend(r);
            }
        }
        let tex = gl_texture_array(textures::N as i32, MATS.len() as i32, &px);
        let l = hypot3(map.sun_dir[0], map.sun_dir[1], map.sun_dir[2]);
        Gfx {
            world, sky, model, sprite, world_vao, model_vao, sprite_vao, sprite_buf, tex, chunks, water: water_at,
            sun: map.sun_dir.map(|v| (v / l) as f32), calls: 0, tris: 0,
        }
    }

    fn draw(&mut self, first: i32, n: i32, indexed: bool) {
        if n > 0 {
            gl_draw(first, n, indexed as i32);
            self.calls += 1;
            self.tris += n as u32 / 3;
        }
    }

    pub fn begin(&mut self, w: i32, h: i32) {
        (self.calls, self.tris) = (0, 0);
        gl_begin(w, h);
    }

    /// Карта и небо. Небо последним: рисуется только там, где карты нет.
    pub fn world(&mut self, cam: &Camera, time: f64) {
        gl_state(0, 1, 1, 0);
        self.use_world(cam, 1.0, time);
        let dist = |c: &Chunk| {
            let d: [f64; 3] = std::array::from_fn(|k| (c.lo[k] - cam.p[k]).max(cam.p[k] - c.hi[k]).max(0.0));
            hypot3(d[0], d[1], d[2])
        };
        let mut seen: Vec<(f64, i32, i32)> = self.chunks.iter().filter(|c| cam.sees(c.lo, c.hi)).map(|c| (dist(c), c.first, c.count)).collect();
        seen.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, first, count) in seen {
            self.draw(first, count, true);
        }

        gl_state(0, 0, 0, 0);
        gl_use(self.sky.id);
        let t = (cam.fov.to_radians() / 2.0).tan();
        self.sky.v3("fw", cam.fwd.map(|v| v as f32));
        self.sky.v3("rt", cam.right.map(|v| (v * t * cam.aspect) as f32));
        self.sky.v3("up", cam.up.map(|v| (v * t) as f32));
        self.sky.v3("sun", self.sun);
        gl_u1(self.sky.at("time"), (time % 10000.0) as f32);
        self.draw(0, 3, false);
    }
    fn use_world(&self, cam: &Camera, alpha: f32, time: f64) {
        gl_use(self.world.id);
        gl_bind_texture(self.tex);
        gl_bind_vao(self.world_vao);
        gl_m4(self.world.at("vp"), &cam.vp);
        gl_u1(self.world.at("alpha"), alpha);
        gl_u1(self.world.at("time"), (time % 1000.0) as f32);
        self.world.v3("fogc", FOG_COLOR);
    }
    pub fn water(&mut self, cam: &Camera, time: f64) {
        gl_state(1, 0, 1, 0);
        self.use_world(cam, 0.82, time);
        self.draw(self.water.0, self.water.1, true);
    }

    /// Начинает рисование моделей; дальше — part() для каждой детали.
    pub fn models(&mut self, vp: &M4, sun: Option<[f32; 3]>) {
        gl_state(0, 1, 0, 0);
        gl_use(self.model.id);
        gl_bind_vao(self.model_vao);
        gl_m4(self.model.at("vp"), vp);
        self.model.v3("sun", sun.unwrap_or(self.sun));
        self.model.v3("fogc", FOG_COLOR);
    }
    pub fn part(&mut self, p: Part, m: &M4, light: f64) {
        gl_u1(self.model.at("light"), light as f32);
        gl_m4(self.model.at("m"), m);
        self.draw(p.first, p.count, true);
    }

    /// Рисует набор спрайтов. decal — лежат на поверхности, чуть ближе к камере, чтобы не мерцали.
    pub fn sprites(&mut self, vp: &M4, s: &mut Sprites, decal: bool) {
        if s.data.is_empty() {
            return;
        }
        gl_state(2, 0, 0, decal as i32);
        gl_use(self.sprite.id);
        gl_m4(self.sprite.at("vp"), vp);
        gl_buffer_data(self.sprite_buf, false, &s.data, true);
        gl_bind_vao(self.sprite_vao);
        self.draw(0, s.data.len() as i32 / 10, false);
        s.data.clear();
    }
}

/// Буфер вершин с описанием полей (размер, тип, нормировать ли, смещение) и, если нужно, индексами.
fn vao(data: &[u8], dynamic: bool, stride: i32, attrs: &[(i32, i32, i32, i32)], idx: Option<&[u32]>) -> (i32, i32) {
    let (vao, buf) = (gl_vao(), gl_buffer());
    gl_buffer_data(buf, false, data, dynamic);
    for (loc, &(size, ty, norm, off)) in attrs.iter().enumerate() {
        gl_attr(vao, buf, loc as i32, size, ty, norm, stride, off);
    }
    if let Some(idx) = idx {
        let ib = gl_buffer();
        gl_buffer_data(ib, true, idx, false);
        gl_index(vao, ib);
    }
    (vao, buf)
}
