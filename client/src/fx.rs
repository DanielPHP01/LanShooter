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

#[derive(Default)]
pub struct Fx {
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
    pub fn clear_decals(&mut self) {
        self.decals.clear();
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
