//! Рисунок поверх кадра: план дома, имена своих, места для заряда, откуда прилетело.
use crate::m4::Camera;
use crate::sys::*;
use osobnyak_core::map::Map;
use osobnyak_core::{hypot2, hypot3};
use std::f64::consts::PI;

/// Точек плана на метр.
const K: f64 = 2.0;
/// Выше этой отметки камера на втором этаже.
const UPSTAIRS: f64 = 3.6;
pub const TEAM: [u32; 2] = [0xff8a6eff, 0x7fb8ffff];
const GOLD: u32 = 0xffd166ff;

pub struct Radar {
    img: [i32; 2],
    w: f64,
    h: f64,
    x1: f64,
    z1: f64,
}
impl Radar {
    /// План этажа — срез карты на уровне груди. Вверх — дом со стороны улицы, как видят его налётчики.
    pub fn new(map: &Map) -> Radar {
        let r = &map.bounds;
        let (w, h) = (((r.x1 - r.x0) * K) as i32, ((r.z1 - r.z0) * K) as i32);
        let img = [0.0, 4.2].map(|floor| {
            let mut px = vec![0u8; (w * h * 4) as usize];
            let mut fill = |x0: f64, z0: f64, x1: f64, z1: f64, c: [u8; 4]| {
                let col = |x: f64| ((r.x1 - x) * K).round() as i32;
                let row = |z: f64| ((r.z1 - z) * K).round() as i32;
                for y in row(z1).max(0)..row(z0).min(h) {
                    for x in col(x1).max(0)..col(x0).min(w) {
                        px[((y * w + x) * 4) as usize..][..4].copy_from_slice(&c);
                    }
                }
            };
            fill(r.x0, r.z0, r.x1, r.z1, [18, 22, 28, 170]);
            fill(-22.0, -8.0, 22.0, 20.0, [52, 48, 44, 200]);
            for b in map.boxes.iter().filter(|b| !b.clip && !b.decor && b.y0 < floor + 1.5 && b.y1 > floor + 0.6) {
                let tall = b.y1 > floor + 1.9;
                fill(b.x0, b.z0, b.x1.max(b.x0 + 0.5), b.z1.max(b.z0 + 0.5), if tall { [196, 200, 206, 235] } else { [112, 112, 110, 220] });
            }
            ov_new_image(w, h, &px)
        });
        Radar { img, w: w as f64, h: h as f64, x1: r.x1, z1: r.z1 }
    }
    fn at(&self, p: [f64; 3]) -> (f64, f64) {
        (12.0 + (self.x1 - p[0]) * K, 12.0 + (self.z1 - p[2]) * K)
    }
    pub fn draw(&self, map: &Map, cam: &Camera, mates: &[Mate], charge: Option<[f64; 3]>) {
        let up = cam.p[1] > UPSTAIRS + 0.4;
        ov_image(self.img[up as usize], 12.0, 12.0, self.w, self.h, 0.85);
        for s in &map.sites {
            let z = &s.zone;
            let (x, y) = self.at([(z.x0 + z.x1) / 2.0, 0.0, (z.z0 + z.z1) / 2.0]);
            ov_text(s.letter, x, y + 5.0, 14.0, GOLD);
        }
        for m in mates {
            let (x, y) = self.at(m.p);
            // кто на другом этаже — бледнее
            let c = if (m.p[1] > UPSTAIRS) == up { m.col } else { m.col & 0xffffff00 | 0x70 };
            ov_circle(x, y, 3.2, c);
        }
        if let Some(p) = charge {
            let (x, y) = self.at(p);
            ov_rect(x - 3.0, y - 3.0, 6.0, 6.0, 0xff5a36ff);
        }
        let (x, y) = self.at(cam.p);
        // вверх на плане — это +Z, вправо — −X
        let (dx, dy) = (cam.yaw.sin(), cam.yaw.cos());
        ov_line(x, y, x + dx * 11.0, y + dy * 11.0, 2.0, 0xffffffff);
        ov_circle(x, y, 3.6, 0xffffffff);
    }
}

pub struct Mate<'a> {
    pub p: [f64; 3],
    pub name: &'a str,
    pub col: u32,
    pub crouch: bool,
}

pub fn names(cam: &Camera, size: (f64, f64), mates: &[Mate]) {
    for m in mates {
        let top = m.p[1] + if m.crouch { 1.45 } else { 2.05 };
        let d = hypot3(m.p[0] - cam.p[0], m.p[1] - cam.p[1], m.p[2] - cam.p[2]);
        if let Some((x, y)) = cam.project([m.p[0], top, m.p[2]], size.0, size.1).filter(|_| d < 45.0) {
            let a = (255.0 * (1.1 - d / 45.0).clamp(0.3, 0.9)) as u32;
            ov_text(m.name, x, y, 13.0, m.col & 0xffffff00 | a);
        }
    }
}
/// Метка в мире: буква места и расстояние до него.
pub fn marker(cam: &Camera, size: (f64, f64), at: [f64; 3], label: &str) {
    let d = hypot2(at[0] - cam.p[0], at[2] - cam.p[2]);
    if let Some((x, y)) = cam.project(at, size.0, size.1).filter(|_| d > 3.0) {
        ov_text(label, x, y, 18.0, 0xffd166d0);
        ov_text(&format!("{d:.0} м"), x, y + 15.0, 12.0, 0xffffffb0);
    }
}
/// Дуга у прицела показывает, откуда попали. at — место стрелка, k — от 1 до 0.
pub fn hurt_from(cam: &Camera, size: (f64, f64), at: [f64; 2], k: f64) {
    let (dx, dz) = (at[0] - cam.p[0], at[1] - cam.p[2]);
    let (s, c) = cam.yaw.sin_cos();
    let a = (dx * c - dz * s).atan2(-dx * s - dz * c) - PI / 2.0;
    ov_arc(size.0 / 2.0, size.1 / 2.0, 95.0, a - 0.38, a + 0.38, 9.0, 0xff303000 | (k.clamp(0.0, 1.0) * 220.0) as u32);
}
