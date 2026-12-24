//! Бойцы и оружие в руках: положение деталей и анимация. Сами модели лежат в models.rs.
use crate::gfx::{Gfx, Kind, Sprites};
use crate::m4::*;
use crate::guns::{self, Gun};
use crate::models::{Models, Part};
use crate::sys::rnd;
use osobnyak_core::mapgeom::Probe;
use osobnyak_core::weapons::Wpn;
use std::f64::consts::PI;

/// Чужой игрок в момент отрисовки.
#[derive(Clone, Copy, Default, Debug)]
pub struct Seen {
    pub id: i32,
    pub p: [f64; 3],
    pub yaw: f64,
    pub pitch: f64,
    pub alive: bool,
    pub crouch: bool,
    pub ground: bool,
    pub wpn: i32,
    pub team: usize,
    pub speed: f64,
    /// Несёт заряд; возится с ним.
    pub carry: bool,
    pub using: bool,
}

/// Номера деталей: имена ищем один раз при загрузке.
pub struct Kit {
    /// По командам: нога, корпус, голова, руки.
    body: [[Part; 4]; 2],
    guns: Vec<Gun>,
    pub charge: Part,
    pub nades: [Part; 2],
    /// Гильзы: обычная и от дробовика.
    pub casings: [Part; 2],
    /// Руки от первого лица по командам: правая, левая под цевьё, левая поверх правой.
    hands: [[Part; 3]; 2],
}
impl Kit {
    pub fn new(m: &mut Models) -> Kit {
        let guns = guns::build(m);
        guns::build_props(m);
        Kit {
            body: [0, 1].map(|t| ["leg", "torso", "head", "arms"].map(|p| m.get(&format!("t{t}_{p}")))),
            guns,
            charge: m.get("charge"),
            nades: [m.get("frag"), m.get("smoke")],
            casings: [m.get("casing"), m.get("shell")],
            hands: [0, 1].map(|t| ["right", "left", "cup"].map(|p| m.get(&format!("vm{t}_{p}")))),
        }
    }
}

#[derive(Default)]
pub struct Actor {
    pub id: i32,
    pub light: Probe,
    pub step_t: f64,
    phase: f64,
    dead_t: f64,
    flash_t: f64,
    flash_rot: f64,
    crouch: f64,
}
impl Actor {
    pub fn new(id: i32) -> Actor {
        Actor { id, ..Actor::default() }
    }
    pub fn muzzle(&mut self) {
        self.flash_t = 0.06;
        self.flash_rot = rnd(0.0, 3.0);
    }
    fn arms(&self, s: &Seen) -> M4 {
        let sp = (s.speed / 4.5).min(1.0);
        let sway = if s.ground { (self.phase * 2.0).sin() * 0.035 * sp } else { 0.0 };
        chain(&[trans(s.p[0], s.p[1] - self.crouch * 0.5, s.p[2]), rot_y(s.yaw), trans(0.0, 1.36, 0.0), rot_x(if s.using { -0.75 } else { s.pitch + sway })])
    }
    pub fn muzzle_at(&self, kit: &Kit, s: &Seen) -> [f64; 3] {
        let m = kit.guns.get(s.wpn as usize).map_or([0.0; 3], |g| g.look.muzzle);
        let p = apply(&self.arms(s), [0.1 + m[0], -0.04 + m[1], -0.38 + m[2]]);
        [p[0], p[1], p[2]]
    }

    pub fn update(&mut self, s: &Seen, dt: f64) {
        self.flash_t -= dt;
        if !s.alive {
            self.dead_t = (self.dead_t + dt * 3.0).min(1.0);
            self.flash_t = 0.0;
            return;
        }
        self.dead_t = 0.0;
        self.crouch += (s.crouch as i32 as f64 - self.crouch) * (dt * 12.0).min(1.0);
        self.phase += dt * (3.0 + s.speed * 1.6);
    }
    pub fn draw(&self, g: &mut Gfx, kit: &Kit, s: &Seen) {
        g.probe(&self.light);
        let [leg, torso, head, arms] = kit.body[s.team.min(1)];
        // погибший падает ничком туда, куда смотрел
        let k = self.dead_t;
        let root = chain(&[trans(s.p[0], s.p[1] + 0.15 * k, s.p[2]), rot_y(s.yaw), rot_x(-PI / 2.0 * k)]);
        let ck = if s.alive { self.crouch } else { 0.0 };
        let sp = (s.speed / 4.5).min(1.0);
        let swing = if !s.alive { 0.12 } else if s.ground { self.phase.sin() * 0.65 * sp } else { 0.3 };
        for side in [-1.0, 1.0] {
            let m = chain(&[root, trans(0.11 * side, 0.85 - ck * 0.38, ck * 0.18), rot_x(-swing * side - ck * 0.9), scale(1.0, 1.0 - ck * 0.15, 1.0)]);
            g.part(leg, &m);
        }
        let upper = mul(&root, &trans(0.0, -ck * 0.5, 0.0));
        g.part(torso, &upper);
        if s.carry {
            // заряд на спине
            g.part(kit.charge, &chain(&[upper, trans(0.0, 1.2, 0.15), rot_x(PI / 2.0)]));
        }
        g.part(head, &chain(&[upper, trans(0.0, 1.46, 0.0), rot_x(s.pitch * 0.5)]));
        let hands = if s.alive { self.arms(s) } else { chain(&[upper, trans(0.0, 1.36, 0.0), rot_x(-0.4)]) };
        g.part(arms, &hands);
        if s.using {
            return;
        }
        if let Some(gun) = kit.guns.get(s.wpn as usize) {
            g.part(gun.whole, &mul(&hands, &trans(0.1, -0.04, -0.36)));
        }
    }
    /// Пятно под ногами, а на солнце ещё и вытянутая тень: ноги, корпус и голова по отдельности.
    pub fn shadow(&self, s: &Seen, floor: f64, sun: [f64; 3], level: bool, sp: &mut Sprites) {
        let h = (s.p[1] - floor).max(0.0);
        if !s.alive || h > 2.0 {
            return;
        }
        let k = 1.0 - h / 2.0;
        let r = if s.crouch { 0.42 } else { 0.46 };
        sp.quad([s.p[0], floor + 0.012, s.p[2]], [r, 0.0, 0.0], [0.0, 0.0, r], [0.0, 0.0, 0.0, (0.6 * k) as f32], Kind::Shadow);
        let lit = self.light.sun[0].min(1.0) as f64;
        if lit < 0.2 || !level {
            return;
        }
        let l = (sun[0] * sun[0] + sun[2] * sun[2]).sqrt();
        let (dx, dz, slope) = (-sun[0] / l, -sun[2] / l, l / sun[1]);
        let tall = if s.crouch { 0.66 } else { 1.0 };
        // высота центра, половина длины тени, половина ширины
        for (y, a, b) in [(0.42, 0.42, 0.2), (1.12, 0.42, 0.3), (1.6, 0.17, 0.15)] {
            let c = (y * tall + h) * slope;
            let a = a * tall * slope + b * 0.6;
            sp.quad([s.p[0] + dx * c, floor + 0.013, s.p[2] + dz * c], [dx * a, 0.0, dz * a], [-dz * b, 0.0, dx * b], [0.0, 0.0, 0.0, (0.85 * k * lit) as f32], Kind::Shadow);
        }
    }
    pub fn flash(&self, kit: &Kit, s: &Seen, cam: &Camera, sp: &mut Sprites) {
        if self.flash_t > 0.0 {
            sp.billboard(cam, self.muzzle_at(kit, s), 0.26, self.flash_rot, [1.0, 0.72, 0.35, 1.0], Kind::Star);
        }
    }
}

/// Плавный переход от 0 к 1 между a и b.
fn ease(a: f64, b: f64, t: f64) -> f64 {
    let k = ((t - a) / (b - a)).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}
/// Поднялось между a и b, опустилось между c и d.
fn hump(t: f64, a: f64, b: f64, c: f64, d: f64) -> f64 {
    ease(a, b, t) * (1.0 - ease(c, d, t))
}
/// Положение по ключевым кадрам.
fn track(t: f64, keys: &[(f64, [f64; 3])]) -> [f64; 3] {
    let i = keys.iter().position(|k| k.0 > t).unwrap_or(keys.len());
    if i == 0 || i == keys.len() {
        return keys[i.min(keys.len() - 1)].1;
    }
    let (a, b) = (keys[i - 1], keys[i]);
    let k = ease(a.0, b.0, t);
    std::array::from_fn(|j| a.1[j] + (b.1[j] - a.1[j]) * k)
}
fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k] + b[k])
}

/// Что сейчас с оружием в руках.
pub struct Holding<'a> {
    pub w: Wpn,
    pub team: usize,
    pub mag: i32,
    /// Доля перезарядки; None — не перезаряжается.
    pub reload: Option<f64>,
    /// Скорость шага от 0 до 1 и вертикальная скорость.
    pub walk: f64,
    pub vy: f64,
    pub mouse: [f64; 2],
    pub light: &'a Probe,
    pub show: bool,
}

/// Оружие от первого лица.
#[derive(Default)]
pub struct ViewModel {
    kick: f64,
    bob: f64,
    walk: f64,
    lift: f64,
    sway: [f64; 2],
    switch_t: f64,
    flash_t: f64,
    flash_rot: f64,
    cur: Option<Wpn>,
    /// Сколько прошло с последнего выстрела: по нему ходят затвор и цевьё.
    since: f64,
    /// Наклон оружия при перезарядке.
    tilt: f64,
    /// Где сейчас левая рука.
    hand: [f64; 3],
    /// Взмах кочергой, от 1 до 0.
    swing: f64,
}
impl ViewModel {
    /// Рука ушла за гранатой: оружие на миг опускается.
    pub fn dip(&mut self) {
        self.switch_t = 0.45;
    }
    pub fn fire(&mut self, w: Wpn) {
        self.since = 0.0;
        if w == Wpn::Poker {
            self.swing = 1.0;
            return;
        }
        self.kick = (self.kick + match w { Wpn::Sniper | Wpn::Shotgun => 1.5, Wpn::Pistol => 0.8, _ => 0.5 }).min(1.6);
        self.flash_t = 0.045;
        self.flash_rot = rnd(0.0, 3.0);
    }

    pub fn draw(&mut self, g: &mut Gfx, kit: &Kit, sp: &mut Sprites, dt: f64, cam: &Camera, h: &Holding) {
        let gun = kit.guns[h.w as usize];
        let look = gun.look;
        if self.cur != Some(h.w) {
            self.cur = Some(h.w);
            self.switch_t = 0.42;
            self.since = 9.0;
            self.hand = look.hold;
        }
        let near = |rate: f64| 1.0 - (-dt * rate).exp();
        self.switch_t = (self.switch_t - dt).max(0.0);
        self.since += dt;
        self.kick *= (-dt * 13.0).exp();
        self.walk += (h.walk - self.walk) * near(9.0);
        self.lift += (h.vy.clamp(-6.0, 6.0) - self.lift) * near(12.0);
        self.bob += dt * (1.6 + 8.6 * self.walk);
        self.sway[0] += (-h.mouse[0] * 0.0007 - self.sway[0]) * near(9.0);
        self.sway[1] += (h.mouse[1] * 0.0007 - self.sway[1]) * near(9.0);
        self.flash_t -= dt;
        self.swing = (self.swing - dt * 3.2).max(0.0);
        let (u, t) = (h.reload.unwrap_or(0.0), self.since);
        let shells = h.w == Wpn::Shotgun;
        // винтовку с ручным затвором чуть поднимают, чтобы дослать патрон
        let bolt = if h.w == Wpn::Sniper { 0.6 * hump(t, 0.24, 0.42, 0.88, 1.1) } else { 0.0 };
        let tilt = h.reload.map_or(bolt, |u| if shells { 0.75 } else { 1.0 - ease(0.84, 1.0, u) });
        self.tilt += (tilt - self.tilt) * near(11.0);

        // затвор, цевьё, магазин
        let mut back = match h.w {
            Wpn::Pistol if h.mag == 0 => 1.0 - ease(0.87, 0.9, u),
            Wpn::Pistol => hump(t, 0.0, 0.025, 0.03, 0.1),
            Wpn::Smg | Wpn::Rifle => hump(t, 0.0, 0.02, 0.025, 0.07),
            Wpn::Sniper => hump(t, 0.5, 0.68, 0.76, 0.95),
            Wpn::Shotgun => hump(t, 0.2, 0.34, 0.4, 0.58),
            Wpn::Poker => 0.0,
        };
        let mut turn = if h.w == Wpn::Sniper { hump(t, 0.36, 0.5, 0.95, 1.08) } else { 0.0 };
        let mut mag = [0.0; 3];
        let mut hand = look.hold;
        let mut shell = None;
        if let Some(u) = h.reload {
            let low = [-0.05, -0.27, 0.07];
            if shells {
                // по одному патрону: рука ныряет вниз и толкает следующий в окно
                hand = add(look.mag, track(u, &[(0.0, low), (0.5, [0.0, -0.035, 0.03]), (0.72, [0.0, -0.012, -0.03]), (0.8, [0.0, -0.03, 0.0]), (1.0, low)]));
                shell = (u < 0.74).then_some(add(hand, [0.0, 0.022, -0.012]));
            } else {
                mag = track(u, &[(0.2, [0.0; 3]), (0.4, low), (0.46, low), (0.64, [0.0; 3])]);
                let on = add(look.mag, mag);
                let rack = if h.w == Wpn::Sniper { look.hold } else { look.rack };
                hand = match u {
                    u if u < 0.14 => look.mag,
                    u if u < 0.7 => on,
                    u if u < 0.92 => add(rack, [0.0, 0.0, look.travel * hump(u, 0.8, 0.86, 0.88, 0.91)]),
                    _ => look.hold,
                };
                if h.w == Wpn::Sniper {
                    (turn, back) = (hump(u, 0.7, 0.76, 0.92, 0.97), hump(u, 0.76, 0.82, 0.85, 0.92));
                } else if h.w != Wpn::Pistol || h.mag > 0 {
                    back = hump(u, 0.8, 0.86, 0.88, 0.91);
                }
            }
        } else if shells {
            hand = add(hand, [0.0, 0.0, back * look.travel]);
        }
        let k = near(if h.reload.is_some() { 17.0 } else { 26.0 });
        self.hand = std::array::from_fn(|i| self.hand[i] + (hand[i] - self.hand[i]) * k);
        if !h.show {
            return;
        }

        let (hack, up) = ((self.swing * PI).sin(), ease(0.0, 0.42, self.switch_t));
        let step = 0.0025 + 0.0095 * self.walk;
        let root = chain(&[
            trans(
                look.at[0] + self.bob.sin() * step + self.sway[0] - hack * 0.12 - self.tilt * 0.02,
                look.at[1] - (self.bob * 2.0).cos() * step * 0.55 - up * 0.2 + self.sway[1] - self.lift * 0.0035 + self.tilt * 0.062,
                look.at[2] + self.kick * 0.034 - hack * 0.12 - self.tilt * 0.05,
            ),
            rot_x(self.kick * 0.055 - up * 0.75 - hack * 0.9 + self.tilt * 0.26 - self.lift * 0.006),
            rot_y(0.03 + hack * 0.35 + self.tilt * 0.2 + self.sway[0] * 1.5),
            rot_z(-self.sway[0] * 2.0 - self.tilt * 0.5),
        ]);
        let vp = persp(54.0, cam.aspect, 0.01, 10.0);
        g.models_view(&vp, cam);
        g.probe(h.light);
        let put = |p: [f64; 3]| mul(&root, &trans(p[0], p[1], p[2]));
        g.part(gun.body, &root);
        let slide = if turn > 0.0 {
            // рукоятка поворачивается вокруг оси затвора
            chain(&[root, trans(0.0, 0.032, back * look.travel), rot_z(turn * 0.95), trans(0.0, -0.032, 0.0)])
        } else {
            put([0.0, 0.0, back * look.travel])
        };
        g.part(gun.slide, &slide);
        g.part(gun.mag, &put(mag));
        let [right, left, cup] = kit.hands[h.team.min(1)];
        // правая рука бросает рукоять, чтобы дёрнуть затвор
        let reach = if h.w == Wpn::Sniper { turn } else { 0.0 };
        g.part(right, &put([0.034 * reach, 0.05 * reach, 0.045 * reach + back * reach * look.travel]));
        if let Some(p) = shell {
            g.part(kit.casings[1], &put(p));
        }
        let at = self.hand;
        let home = (0..3).map(|i| (at[i] - look.hold[i]).abs()).sum::<f64>() < 0.03;
        match h.w {
            Wpn::Poker => {}
            Wpn::Pistol if home => g.part(cup, &put(at)),
            _ => g.part(left, &put(at)),
        }
        if self.flash_t > 0.0 && h.w != Wpn::Poker {
            let p = apply(&root, look.muzzle);
            let view = Camera { vp, ..Camera::new([0.0; 3], 0.0, 0.0, 54.0, cam.aspect) };
            let size = if h.w == Wpn::Pistol || h.w == Wpn::Smg { 0.1 } else { 0.17 };
            sp.billboard(&view, [p[0], p[1], p[2] - 0.03], size, self.flash_rot, [1.0, 0.72, 0.35, 1.0], Kind::Star);
            g.sprites(&vp, sp, false);
        }
    }
    /// Окно выброса и дуло в мире: отсюда летят гильзы и светит вспышка.
    pub fn spot(&self, kit: &Kit, w: Wpn, cam: &Camera, muzzle: bool) -> [f64; 3] {
        let look = kit.guns[w as usize].look;
        let p = add(look.at, if muzzle { look.muzzle } else { look.eject });
        std::array::from_fn(|k| cam.p[k] + cam.right[k] * p[0] + cam.up[k] * p[1] - cam.fwd[k] * p[2])
    }
}
