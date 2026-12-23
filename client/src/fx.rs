//! Эффекты: следы пуль, искры, кровь, отметины на стенах. Память постоянная, старое вытесняется новым.
use crate::gfx::{Kind, Sprites};
use crate::m4::Camera;
use crate::sys::{random, rnd};
use osobnyak_core::hypot3;
use std::collections::VecDeque;

type P3 = [f64; 3];
const TRACER_LIFE: f64 = 0.09;

struct Tracer {
    a: P3,
    b: P3,
    life: f64,
    bright: f64,
}
struct Drop {
    p: P3,
    v: P3,
    life: f64,
    col: [f32; 3],
}

/// Клуб дыма или огня: растёт и тает.
struct Puff {
    p: P3,
    v: P3,
    t: f64,
    life: f64,
    size: [f64; 2],
    col: [f32; 4],
    kind: Kind,
}

#[derive(Default)]
pub struct Fx {
    puffs: Vec<Puff>,
    /// Дымовые завесы с сервера: место и сколько ещё держатся.
    pub clouds: Vec<(P3, f64)>,
    tracers: Vec<Tracer>,
    drops: Vec<Drop>,
    decals: VecDeque<(P3, P3)>,
    /// Где камера: брызги прямо у неё не рисуем.
    pub cam: P3,
}

fn push<T>(v: &mut Vec<T>, max: usize, x: T) {
    if v.len() >= max {
        v.remove(0);
    }
    v.push(x);
}

impl Fx {
    pub fn tracer(&mut self, a: P3, b: P3, bright: f64) {
        push(&mut self.tracers, 64, Tracer { a, b, life: TRACER_LIFE, bright });
    }
    pub fn burst(&mut self, p: P3, n: usize, col: [f32; 3], speed: f64, life: f64, normal: P3) {
        if hypot3(p[0] - self.cam[0], p[1] - self.cam[1], p[2] - self.cam[2]) < 0.7 {
            return;
        }
        for _ in 0..n {
            let r = [random() - 0.5, random() * 0.8, random() - 0.5];
            let v = std::array::from_fn(|k| (r[k] + normal[k] * 0.6) * speed);
            push(&mut self.drops, 256, Drop { p, v, life: life * rnd(0.6, 1.2), col });
        }
    }
    pub fn decal(&mut self, p: P3, n: P3) {
        if self.decals.len() >= 160 {
            self.decals.pop_front();
        }
        self.decals.push_back((std::array::from_fn(|k| p[k] + n[k] * 0.004), n));
    }
    pub fn boom(&mut self, p: P3, r: f64) {
        let k = r / 7.0;
        let mut add = |v: P3, life: f64, size: [f64; 2], col: [f32; 4], kind: Kind| push(&mut self.puffs, 120, Puff { p, v, t: 0.0, life, size, col, kind });
        add([0.0; 3], 0.16, [1.6 * k, 2.6 * k], [1.0, 0.8, 0.45, 1.0], Kind::Star);
        for i in 0..26 {
            let v = [rnd(-5.0, 5.0) * k, rnd(0.5, 5.5) * k, rnd(-5.0, 5.0) * k];
            let dark = rnd(0.12, 0.3) as f32;
            if i % 2 == 0 {
                add(v, rnd(0.25, 0.5), [0.5 * k, 1.3 * k], [1.0, rnd(0.4, 0.7) as f32, 0.12, 0.9], Kind::Round);
            } else {
                add(v.map(|x| x * 0.5), rnd(0.9, 1.8), [0.6 * k, 2.0 * k], [dark, dark, dark, 0.75], Kind::Smoke);
            }
        }
        self.burst(p, 40, [1.0, 0.75, 0.3], 11.0, 0.7, [0.0, 0.4, 0.0]);
    }
    pub fn clear_decals(&mut self) {
        self.decals.clear();
        self.puffs.clear();
    }

    pub fn update(&mut self, dt: f64) {
        for t in &mut self.tracers {
            t.life -= dt;
        }
        self.tracers.retain(|t| t.life > 0.0);
        for d in &mut self.drops {
            d.life -= dt;
            d.v[1] -= 9.0 * dt;
            for k in 0..3 {
                d.p[k] += d.v[k] * dt;
            }
        }
        self.drops.retain(|d| d.life > 0.0);
        for f in &mut self.puffs {
            f.t += dt;
            for k in 0..3 {
                f.v[k] *= (-dt * 3.0).exp();
                f.p[k] += f.v[k] * dt;
            }
        }
        self.puffs.retain(|f| f.t < f.life);
        self.clouds.iter_mut().for_each(|c| c.1 -= dt);
    }

    pub fn draw_decals(&self, s: &mut Sprites) {
        for (p, n) in &self.decals {
            const R: f64 = 0.055;
            let (u, v) = if n[1].abs() > 0.5 {
                ([R, 0.0, 0.0], [0.0, 0.0, R])
            } else if n[0].abs() > 0.5 {
                ([0.0, 0.0, R], [0.0, R, 0.0])
            } else {
                ([R, 0.0, 0.0], [0.0, R, 0.0])
            };
            s.quad(*p, u, v, [0.06, 0.05, 0.045, 0.9], Kind::Round);
        }
    }
    /// Завесы и клубы рисуем от дальних к ближним, иначе прозрачность ляжет неверно.
    pub fn draw_smoke(&self, cam: &Camera, s: &mut Sprites) {
        let mut list: Vec<(f64, P3, f64, f64, [f32; 4], Kind)> = Vec::new();
        let far = |p: &P3| hypot3(p[0] - cam.p[0], p[1] - cam.p[1], p[2] - cam.p[2]);
        for (c, left) in &self.clouds {
            const N: usize = 22;
            let grow = ((14.0 - left) / 0.8).clamp(0.05, 1.0);
            let a = (left / 1.5).clamp(0.0, 1.0) as f32;
            for i in 0..N {
                // точки ровно по шару (спираль Фибоначчи), клубы медленно вращаются
                let y = 1.0 - 2.0 * (i as f64 + 0.5) / N as f64;
                let (r, w) = ((1.0 - y * y).sqrt(), i as f64 * 2.4 + left * 0.07);
                let k = if i % 3 == 0 { 0.7 } else { 1.7 } * grow;
                let p = [c[0] + w.cos() * r * k, c[1] + 1.25 * grow + y * k * 0.75, c[2] + w.sin() * r * k];
                let g = 0.6 + 0.12 * y as f32 + 0.05 * (i % 4) as f32;
                list.push((far(&p), p, 1.75 * grow, w, [g, g, g * 1.02, a * 0.92], Kind::Smoke));
            }
        }
        for f in &self.puffs {
            let k = f.t / f.life;
            let mut c = f.col;
            c[3] *= (1.0 - k) as f32;
            list.push((far(&f.p), f.p, f.size[0] + (f.size[1] - f.size[0]) * k.sqrt(), f.life * 40.0, c, f.kind));
        }
        list.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (_, p, half, rot, col, kind) in list {
            s.billboard(cam, p, half, rot, col, kind);
        }
    }
    pub fn draw(&self, cam: &Camera, s: &mut Sprites) {
        for d in &self.drops {
            s.billboard(cam, d.p, 0.027, 0.0, [d.col[0], d.col[1], d.col[2], 1.0], Kind::Round);
        }
        for t in &self.tracers {
            let half: P3 = std::array::from_fn(|k| (t.b[k] - t.a[k]) / 2.0);
            let mid: P3 = std::array::from_fn(|k| (t.a[k] + t.b[k]) / 2.0);
            let e: P3 = std::array::from_fn(|k| t.a[k] - cam.p[k]);
            let c = [half[1] * e[2] - half[2] * e[1], half[2] * e[0] - half[0] * e[2], half[0] * e[1] - half[1] * e[0]];
            let l = hypot3(c[0], c[1], c[2]);
            if l < 1e-6 {
                continue;
            }
            let side = c.map(|v| v / l * 0.014);
            let k = (t.life / TRACER_LIFE * t.bright * 0.9) as f32;
            s.quad2(mid, half, side, [0.5, 0.42, 0.2, k], [1.0, 0.85, 0.5, k], Kind::Tracer);
        }
    }
}
