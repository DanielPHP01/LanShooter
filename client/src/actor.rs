//! Бойцы и оружие в руках: положение деталей и анимация. Сами модели лежат в models.rs.
use crate::gfx::{Gfx, Kind, Sprites};
use crate::m4::*;
use crate::models::{Models, Part};
use crate::sys::rnd;
use osobnyak_core::weapons::{Wpn, ALL_WPN};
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
    guns: Vec<Part>,
    pub charge: Part,
    pub nades: [Part; 2],
    vm_arms: [Vec<Part>; 2],
}
impl Kit {
    pub fn new(m: &Models) -> Kit {
        let gun = |w: &Wpn| m.get(&format!("wpn_{}", w.def().id));
        Kit {
            body: [0, 1].map(|t| ["leg", "torso", "head", "arms"].map(|p| m.get(&format!("t{t}_{p}")))),
            guns: ALL_WPN.iter().map(gun).collect(),
            charge: m.get("charge"),
            nades: [m.get("frag"), m.get("smoke")],
            vm_arms: [0, 1].map(|t| ALL_WPN.iter().map(|w| m.get(&format!("vm_t{t}_arms_w{}", arms_like(*w)))).collect()),
        }
    }
}
/// Чьи руки от первого лица подходят оружию: моделей рук четыре.
fn arms_like(w: Wpn) -> u8 {
    match w {
        Wpn::Shotgun => Wpn::Rifle as u8,
        Wpn::Poker => Wpn::Pistol as u8,
        _ => w as u8,
    }
}
/// Насколько ствол выступает вперёд: где рисовать вспышку.
fn muzzle_len(w: i32) -> f64 {
    [0.26, 0.48, 0.84, 0.96, 0.9, 0.3].get(w as usize).copied().unwrap_or(0.26)
}

#[derive(Default)]
pub struct Actor {
    pub id: i32,
    pub light: f64,
    pub step_t: f64,
    phase: f64,
    dead_t: f64,
    flash_t: f64,
    flash_rot: f64,
    crouch: f64,
}
impl Actor {
    pub fn new(id: i32) -> Actor {
        Actor { id, light: 1.0, ..Actor::default() }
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
    pub fn muzzle_at(&self, s: &Seen) -> [f64; 3] {
        let p = apply(&self.arms(s), [0.1, -0.02, -0.39 - muzzle_len(s.wpn)]);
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
        let (team, l) = (s.team.min(1), self.light);
        let [leg, torso, head, arms] = kit.body[team];
        // погибший падает ничком туда, куда смотрел
        let k = self.dead_t;
        let root = chain(&[trans(s.p[0], s.p[1] + 0.15 * k, s.p[2]), rot_y(s.yaw), rot_x(-PI / 2.0 * k)]);
        let ck = if s.alive { self.crouch } else { 0.0 };
        let sp = (s.speed / 4.5).min(1.0);
        let swing = if !s.alive { 0.12 } else if s.ground { self.phase.sin() * 0.65 * sp } else { 0.3 };
        for side in [-1.0, 1.0] {
            let m = chain(&[root, trans(0.11 * side, 0.85 - ck * 0.38, ck * 0.18), rot_x(-swing * side - ck * 0.9), scale(1.0, 1.0 - ck * 0.15, 1.0)]);
            g.part(leg, &m, l);
        }
        let upper = mul(&root, &trans(0.0, -ck * 0.5, 0.0));
        g.part(torso, &upper, l);
        if s.carry {
            // заряд на спине
            g.part(kit.charge, &chain(&[upper, trans(0.0, 1.2, 0.15), rot_x(PI / 2.0)]), l);
        }
        g.part(head, &chain(&[upper, trans(0.0, 1.46, 0.0), rot_x(s.pitch * 0.5)]), l);
        let hands = if s.alive { self.arms(s) } else { chain(&[upper, trans(0.0, 1.36, 0.0), rot_x(-0.4)]) };
        g.part(arms, &hands, l);
        if s.using {
            return;
        }
        if let Some(gun) = kit.guns.get(s.wpn as usize) {
            g.part(*gun, &mul(&hands, &trans(0.1, -0.04, -0.36)), l);
        }
    }
    pub fn shadow(&self, s: &Seen, floor: f64, sp: &mut Sprites) {
        let h = (s.p[1] - floor).max(0.0);
        if s.alive && h < 2.0 {
            let r = if s.crouch { 0.47 } else { 0.55 };
            sp.quad([s.p[0], floor + 0.012, s.p[2]], [r, 0.0, 0.0], [0.0, 0.0, r], [0.0, 0.0, 0.0, (0.75 * (1.0 - h / 2.0)) as f32], Kind::Shadow);
        }
    }
    pub fn flash(&self, s: &Seen, cam: &Camera, sp: &mut Sprites) {
        if self.flash_t > 0.0 {
            sp.billboard(cam, self.muzzle_at(s), 0.26, self.flash_rot, [1.0, 0.72, 0.35, 1.0], Kind::Star);
        }
    }
}

/// Оружие от первого лица.
#[derive(Default)]
pub struct ViewModel {
    kick: f64,
    bob: f64,
    sway: [f64; 2],
    switch_t: f64,
    flash_t: f64,
    flash_rot: f64,
    cur: Option<Wpn>,
    /// Взмах кочергой, от 1 до 0.
    swing: f64,
}
impl ViewModel {
    /// Рука ушла за гранатой: оружие на миг опускается.
    pub fn dip(&mut self) {
        self.switch_t = 0.45;
    }
    pub fn fire(&mut self, w: Wpn) {
        if w == Wpn::Poker {
            self.swing = 1.0;
            return;
        }
        self.kick = (self.kick + match w { Wpn::Sniper | Wpn::Shotgun => 1.4, Wpn::Pistol => 0.7, _ => 0.5 }).min(1.5);
        self.flash_t = 0.05;
        self.flash_rot = rnd(0.0, 3.0);
    }
    /// reload — доля перезарядки от 0 до 1; mouse — сдвиг мыши за кадр.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, g: &mut Gfx, kit: &Kit, sp: &mut Sprites, dt: f64, aspect: f64, w: Wpn, team: usize, moving: bool, reload: f64, mouse: [f64; 2], light: f64, show: bool) {
        if self.cur != Some(w) {
            self.cur = Some(w);
            self.switch_t = 0.35;
        }
        self.switch_t = (self.switch_t - dt).max(0.0);
        self.kick *= (-dt * 12.0).exp();
        self.bob += dt * if moving { 9.0 } else { 2.0 };
        let ba = if moving { 0.012 } else { 0.003 };
        let f = (dt * 8.0).min(1.0);
        self.sway[0] += (-mouse[0] * 0.0006 - self.sway[0]) * f;
        self.sway[1] += (mouse[1] * 0.0006 - self.sway[1]) * f;
        self.flash_t -= dt;
        self.swing = (self.swing - dt * 3.2).max(0.0);
        if !show {
            return;
        }
        let rk = (reload.clamp(0.0, 1.0) * PI).sin();
        let hack = (self.swing * PI).sin();
        let root = chain(&[
            trans(
                0.2 + self.bob.sin() * ba + self.sway[0] - hack * 0.12,
                -0.2 - self.bob.cos().abs() * ba - self.switch_t * 0.6 - rk * 0.12 + self.sway[1],
                -0.42 + self.kick * 0.05 - hack * 0.12,
            ),
            rot_x(self.kick * 0.07 - rk * 0.6 - hack * 0.9), rot_y(rk * 0.3 + hack * 0.35), rot_z(rk * 0.25),
        ]);
        let vp = persp(54.0, aspect, 0.01, 10.0);
        // оружие у камеры не темнеет в тёмной комнате; свет на нём — сверху слева
        g.models(&vp, Some([-0.4, 0.6, 0.6]));
        let l = light.max(0.92);
        g.part(kit.guns[w as usize], &root, l);
        g.part(kit.vm_arms[team.min(1)][w as usize], &root, l);
        if self.flash_t > 0.0 {
            let z = [-0.27, -0.5, -0.86, -1.05, -0.9].get(w as usize).copied().unwrap_or(-0.3);
            let p = apply(&root, [0.0, 0.0, z]);
            let cam = Camera { vp, ..Camera::new([0.0; 3], 0.0, 0.0, 54.0, aspect) };
            sp.billboard(&cam, [p[0], p[1], p[2]], 0.17, self.flash_rot, [1.0, 0.72, 0.35, 1.0], Kind::Star);
            g.sprites(&vp, sp, false);
        }
    }
}
