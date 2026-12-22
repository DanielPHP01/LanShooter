//! Боты: идут по маршрутам (налётчики) или держат точки (охрана), видят врага лучом, реагируют с задержкой,
//! целятся с ошибкой и стреляют очередями. Под конец раунда идут искать оставшихся врагов.
use crate::game::{Game, Phase, ROUND};
use crate::rng::Rng;
use osobnyak_core::movement::{key, Body, Cmd, DT};
use osobnyak_core::nav::Nav;
use osobnyak_core::weapons::Slot;
use osobnyak_core::{hypot2, hypot3};
use std::f64::consts::{PI, TAU};

pub const BOT_NAMES: [&str; 16] = [
    "Арслан", "Бакыт", "Нурлан", "Эрмек", "Тимур", "Азамат", "Данияр", "Кубат", "Мирлан", "Улан", "Айбек", "Санжар", "Эльдар",
    "Руслан", "Марат", "Чингиз",
];

type P3 = [f64; 3];
fn wrap(a: f64) -> f64 {
    let a = a % TAU;
    if a > PI { a - TAU } else if a < -PI { a + TAU } else { a }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Route,
    Hold,
    Search,
    Hunt,
    HuntLate,
}

pub struct Bot {
    seq: i32,
    skill: f64,
    yaw: f64,
    pitch: f64,
    path: Option<Vec<P3>>,
    pi: usize,
    goal: Option<P3>,
    repath_t: f64,
    /// id врага, которого видит.
    target: Option<i32>,
    react: f64,
    lost_t: f64,
    last_seen: Option<P3>,
    /// Услышал или почувствовал: куда смотреть и сколько ещё.
    alert: Option<(P3, f64)>,
    hurt_t: f64,
    stuck_t: f64,
    stuck_n: i32,
    last_pos: Option<P3>,
    unstick_t: f64,
    unstick_dir: f64,
    burst: f64,
    pause: f64,
    semi: bool,
    alt_prev: bool,
    aim_off: [f64; 2],
    aim_head: bool,
    strafe_t: f64,
    strafe_dir: f64,
    crouch_fight: bool,
    pub mode: Mode,
    route: usize,
    wp: usize,
    hold: Option<usize>,
    hold_until: f64,
    search_t: f64,
}

impl Bot {
    pub fn new(rng: &mut Rng) -> Bot {
        Bot {
            seq: 0, skill: rng.range(0.45, 0.9), yaw: 0.0, pitch: 0.0, path: None, pi: 0, goal: None, repath_t: 0.0, target: None,
            react: 0.0, lost_t: 0.0, last_seen: None, alert: None, hurt_t: 0.0, stuck_t: 0.0, stuck_n: 0, last_pos: None, unstick_t: 0.0,
            unstick_dir: 1.0, burst: 0.0, pause: 0.0, semi: false, alt_prev: false, aim_off: [0.0; 2], aim_head: false, strafe_t: 0.0,
            strafe_dir: 1.0, crouch_fight: false, mode: Mode::Route, route: 0, wp: 0, hold: None, hold_until: 0.0, search_t: 0.0,
        }
    }
    pub fn on_spawn(&mut self, g: &mut Game, me: usize) {
        let (seq, skill) = (self.seq, self.skill);
        *self = Bot { seq, skill, ..Bot::new(&mut g.rng) };
        self.yaw = g.players[me].sim.body.yaw;
        if g.players[me].team == 0 {
            self.route = g.rng.below(g.map.routes.len());
        } else {
            let taken: Vec<usize> = g.players.iter().filter(|p| p.team == 1).filter_map(|p| p.bot.as_ref()?.hold).collect();
            let free: Vec<usize> = (0..g.map.holds.len()).filter(|h| !taken.contains(h)).collect();
            self.hold = free.get(g.rng.below(free.len())).copied().or(Some(0));
            self.mode = Mode::Hold;
            self.hold_until = g.rng.range(20.0, 55.0);
        }
    }
    pub fn buy(&mut self, g: &mut Game, me: usize) {
        let money = |g: &Game| g.players[me].money;
        if g.players[me].sim.inv.p.is_none() {
            if money(g) >= 4850 && g.rng.chance(0.18) {
                g.buy(me, "sniper");
            } else if money(g) >= 3350 {
                g.buy(me, "rifle");
            } else if money(g) >= 1900 {
                g.buy(me, "smg");
            }
        }
        if g.players[me].armor < 100 && money(g) >= 650 && (g.round > 1 || g.rng.chance(0.5)) {
            g.buy(me, "armor");
        }
    }
    pub fn on_sound(&mut self, me: P3, at: P3) {
        if self.target.is_none() && Nav::flat(at, me) <= 30.0 {
            self.alert = Some((at, 2.5));
        }
    }
    pub fn on_hurt(&mut self, from: P3) {
        self.hurt_t = 1.5;
        if self.target.is_none() {
            self.alert = Some(([from[0], from[1] + 1.4, from[2]], 3.0));
        }
    }

    fn perceive(&mut self, g: &mut Game, me: usize) {
        let my = &g.players[me];
        let (b, team) = (my.sim.body, my.team);
        let eye = b.eye();
        let (fx, fz) = (-self.yaw.sin(), -self.yaw.cos());
        let mut best: Option<(f64, i32, P3)> = None;
        for q in g.players.iter().filter(|q| q.alive && q.team != team) {
            let qb = &q.sim.body;
            let (dx, dz) = (qb.x - b.x, qb.z - b.z);
            let d = hypot3(dx, dz, qb.y - b.y);
            if d > 75.0 || best.is_some_and(|(bd, ..)| d >= bd) {
                continue;
            }
            let wide = self.hurt_t > 0.0 || self.target == Some(q.sim.id) || d < 4.0;
            if !wide && (dx * fx + dz * fz) / hypot2(dx, dz).max(0.01) < 0.25 {
                continue;
            }
            let (head, chest) = if qb.c { (1.0, 0.7) } else { (1.55, 1.1) };
            if g.world.visible(eye, [qb.x, qb.y + head, qb.z]) || g.world.visible(eye, [qb.x, qb.y + chest, qb.z]) {
                best = Some((d, q.sim.id, q.pos()));
            }
        }
        if let Some((_, id, pos)) = best {
            if self.target != Some(id) {
                self.target = Some(id);
                self.react = g.rng.range(0.22, 0.4) + (1.0 - self.skill) * 0.3;
                let e = 0.09 * (1.2 - self.skill);
                self.aim_off = [g.rng.range(-e, e), g.rng.range(-e, e) * 0.6];
                self.aim_head = g.rng.chance(0.15 + 0.35 * self.skill);
                self.crouch_fight = g.rng.chance(0.3);
            }
            self.lost_t = 0.0;
            self.last_seen = Some(pos);
        } else if self.target.is_some() {
            self.lost_t += 0.1;
            if self.lost_t > 1.2 {
                self.target = None;
                if let Some(p) = self.last_seen {
                    self.set_goal(p);
                    self.mode = Mode::Search;
                    self.search_t = 6.0;
                }
            }
        }
    }

    fn set_goal(&mut self, p: P3) {
        self.goal = Some(p);
        self.path = None;
    }
    fn arrived(&self, b: &Body) -> bool {
        self.goal.is_none_or(|g| hypot2(g[0] - b.x, g[2] - b.z) < 1.2 && (g[1] - b.y).abs() < 1.5)
    }

    fn plan_goal(&mut self, g: &mut Game, me: usize) {
        let (b, team) = (g.players[me].sim.body, g.players[me].team);
        if g.phase == Phase::Live && g.phase_t < 50.0 {
            self.mode = Mode::HuntLate;
        }
        if self.mode == Mode::HuntLate {
            if self.goal.is_none() || self.repath_t <= 0.0 {
                let en: Vec<P3> = g.players.iter().filter(|q| q.alive && q.team != team).map(|q| q.pos()).collect();
                if !en.is_empty() {
                    self.set_goal(en[g.rng.below(en.len())]);
                }
                self.repath_t = 4.0;
            }
            return;
        }
        if self.mode == Mode::Search {
            if self.search_t > 0.0 && !self.arrived(&b) {
                return;
            }
            self.mode = if team == 0 { Mode::Route } else { Mode::Hunt };
            self.goal = None;
        }
        if self.mode == Mode::Route {
            let route = &g.map.routes[self.route];
            if self.goal.is_none() {
                self.set_goal(route[self.wp.min(route.len() - 1)]);
            } else if self.arrived(&b) {
                self.wp += 1;
                match route.get(self.wp) {
                    Some(&p) => self.set_goal(p),
                    None => {
                        self.mode = Mode::Hunt;
                        self.goal = None;
                    }
                }
            }
        }
        if self.mode == Mode::Hold {
            let elapsed = if g.phase == Phase::Live { ROUND - g.phase_t } else { 0.0 };
            if elapsed > self.hold_until {
                self.mode = Mode::Hunt;
                self.goal = None;
            } else if let (None, Some(h)) = (self.goal, self.hold) {
                self.set_goal(g.map.holds[h].p);
            }
        }
        if self.mode == Mode::Hunt && self.arrived(&b) {
            let pts: Vec<P3> = if team == 0 { g.map.holds.iter().map(|h| h.p).collect() } else { g.map.routes.iter().flatten().copied().collect() };
            self.set_goal(pts[g.rng.below(pts.len())]);
        }
    }

    fn ensure_path(&mut self, g: &mut Game, b: &Body) {
        let Some(goal) = self.goal else {
            self.path = None;
            return;
        };
        if self.path.is_some() && self.repath_t > 0.0 {
            return;
        }
        let (a, t) = (g.nav.nearest([b.x, b.y, b.z]), g.nav.nearest(goal));
        self.path = g.nav.path(a, t);
        self.pi = 0;
        self.repath_t = if self.mode == Mode::HuntLate { 4.0 } else { 12.0 };
    }

    /// Можно ли идти к точке по прямой: два луча по бокам на двух высотах.
    fn can_walk_direct(g: &Game, b: &Body, pt: P3) -> bool {
        if (pt[1] - b.y).abs() > 0.3 {
            return false;
        }
        let (dx, dz) = (pt[0] - b.x, pt[2] - b.z);
        let l = hypot2(dx, dz);
        if l < 0.01 {
            return true;
        }
        let (px, pz) = (-dz / l * 0.34, dx / l * 0.34);
        [-1.0, 1.0].iter().all(|s| {
            [0.5, 1.4].iter().all(|h| g.world.visible([b.x + px * s, b.y + h, b.z + pz * s], [pt[0] + px * s, pt[1] + h, pt[2] + pz * s]))
        })
    }

    pub fn think(&mut self, g: &mut Game, me: usize) -> Cmd {
        let (id, team, b) = (g.players[me].sim.id, g.players[me].team, g.players[me].sim.body);
        let heavy = (g.tick_n + id as u64) % 6 == 0;
        let moving_phase = g.phase != Phase::Freeze;
        self.repath_t -= DT;
        self.hurt_t -= DT;
        self.search_t -= DT;
        if heavy && moving_phase {
            self.perceive(g, me);
        }
        let mut k = 0;
        let inv = g.players[me].sim.inv.clone();
        let (ammo, def) = (inv.ammo(), inv.def());

        // оружие
        let prim = inv.p.map_or(0, |a| a.mag + a.res);
        if inv.cur != Slot::P && prim > 0 {
            k |= key::W1;
        } else if inv.cur == Slot::P && prim == 0 {
            k |= key::W2;
        }
        // цель могла погибнуть с прошлого такта
        let target = self.target.and_then(|t| g.players.iter().find(|q| q.sim.id == t && q.alive)).map(|q| q.sim.body);
        if target.is_none() {
            self.target = None;
        }
        if let Some(a) = ammo.filter(|a| a.res > 0) {
            if a.mag == 0 || (target.is_none() && heavy && (a.mag as f64) < def.mag as f64 * 0.5) {
                k |= key::RELOAD;
            }
        }

        let mut look: Option<P3> = None;
        let mut move_to: Option<P3> = None;
        if moving_phase {
            self.plan_goal(g, me);
        }

        if let Some(tb) = target {
            let aim = match (self.aim_head, tb.c) {
                (true, true) => 1.02,
                (true, false) => 1.6,
                (false, true) => 0.75,
                (false, false) => 1.2,
            };
            look = Some([tb.x, tb.y + aim, tb.z]);
            self.react -= DT;
            let decay = (-2.2 * DT * (0.5 + self.skill)).exp();
            self.aim_off = self.aim_off.map(|v| v * decay);
            let dist = hypot2(tb.x - b.x, tb.z - b.z);
            // уклонение
            self.strafe_t -= DT;
            if self.strafe_t <= 0.0 {
                self.strafe_t = g.rng.range(0.4, 1.1);
                self.strafe_dir = g.rng.sign();
            }
            let scope = def.scoped.is_some();
            if !scope && dist > 4.0 && self.skill > 0.55 {
                k |= if self.strafe_dir > 0.0 { key::R } else { key::L };
            }
            if self.crouch_fight && dist > 12.0 && !scope {
                k |= key::CROUCH;
            }
            if dist < 3.0 {
                k |= key::B;
            }
        } else if let Some((at, t)) = self.alert.filter(|a| a.1 > 0.0) {
            self.alert = Some((at, t - DT));
            look = Some(at);
            if self.mode == Mode::Hold && t < 0.5 && g.rng.chance(0.02) {
                self.mode = Mode::Search;
                self.search_t = 6.0;
                self.set_goal([at[0], at[1] - 1.4, at[2]]);
            }
        }

        let holding = self.mode == Mode::Hold && self.arrived(&b);
        if target.is_none() && moving_phase && !holding {
            self.ensure_path(g, &b);
            if let Some(path) = &self.path {
                while path.get(self.pi).is_some_and(|n| hypot2(n[0] - b.x, n[2] - b.z) < 0.45 && (n[1] - b.y).abs() < 0.8) {
                    self.pi += 1;
                }
                if heavy && self.pi < path.len() {
                    // срезаем углы там, где ровно и ничего не мешает
                    for j in (self.pi + 1..=(self.pi + 6).min(path.len() - 1)).rev() {
                        if path[self.pi..=j].iter().all(|q| (q[1] - b.y).abs() <= 0.3) && Self::can_walk_direct(g, &b, path[j]) {
                            self.pi = j;
                            break;
                        }
                    }
                }
                move_to = path.get(self.pi).copied();
                if move_to.is_none() {
                    self.path = None;
                }
            }
        }
        if let (true, None, Some(h)) = (holding, look, self.hold) {
            let l = g.map.holds[h].look;
            look = Some([l[0], l[1] + 1.4, l[2]]);
        }

        // поворот
        let (mut want_yaw, mut want_pitch) = (self.yaw, 0.0);
        if let Some(l) = look {
            want_yaw = (-(l[0] - b.x)).atan2(-(l[2] - b.z)) + self.aim_off[0];
            want_pitch = (l[1] - b.eye()[1]).atan2(hypot2(l[0] - b.x, l[2] - b.z)) + self.aim_off[1];
        } else if let Some(m) = move_to {
            want_yaw = (-(m[0] - b.x)).atan2(-(m[2] - b.z));
        }
        let turn = if target.is_some() { 9.0 } else { 5.0 } * (0.6 + self.skill * 0.6) * DT;
        self.yaw = wrap(self.yaw + wrap(want_yaw - self.yaw).clamp(-turn, turn));
        self.pitch += (want_pitch - self.pitch).clamp(-turn, turn);

        // стрельба
        if let Some(tb) = target.filter(|_| self.react <= 0.0 && g.phase == Phase::Live) {
            let err = wrap(want_yaw - self.aim_off[0] - self.yaw).abs() + (want_pitch - self.aim_off[1] - self.pitch).abs();
            let dist = hypot2(tb.x - b.x, tb.z - b.z);
            let scope = def.scoped.is_some();
            let tol = if scope { 0.02 } else { (0.6 / dist.max(1.0)).max(0.04) };
            if scope && !inv.sc && dist > 7.0 && inv.cd <= 0.0 {
                if !self.alt_prev {
                    k |= key::ALT;
                }
            } else if err < tol + hypot2(self.aim_off[0], self.aim_off[1]) {
                if def.auto {
                    if self.burst > 0.0 {
                        k |= key::FIRE;
                        self.burst -= DT;
                    } else {
                        self.pause -= DT;
                        if self.pause <= 0.0 {
                            let far = dist > 22.0;
                            self.burst = if far { g.rng.range(0.12, 0.25) } else { g.rng.range(0.35, 0.7) };
                            self.pause = if far { g.rng.range(0.25, 0.45) } else { g.rng.range(0.15, 0.3) };
                        }
                    }
                } else {
                    self.semi = !self.semi;
                    if self.semi && inv.cd <= 0.0 {
                        k |= key::FIRE;
                    }
                }
            }
        }
        self.alt_prev = k & key::ALT != 0;

        // движение к точке
        if let Some(m) = move_to {
            let (dx, dz) = (m[0] - b.x, m[2] - b.z);
            let l = hypot2(dx, dz).max(1e-6);
            let (s, c) = self.yaw.sin_cos();
            let (f, r) = ((-dx * s - dz * c) / l, (dx * c - dz * s) / l);
            if f.abs() > 0.38 {
                k |= if f > 0.0 { key::F } else { key::B };
            }
            if r.abs() > 0.38 {
                k |= if r > 0.0 { key::R } else { key::L };
            }
            if team == 1 && self.alert.is_some_and(|a| a.1 > 0.0) {
                k |= key::WALK;
            }
        }
        // застревание
        if move_to.is_some() || k & (key::F | key::B | key::L | key::R) != 0 {
            self.stuck_t += DT;
            if self.stuck_t > 1.0 {
                self.stuck_t = 0.0;
                let here = [b.x, b.y, b.z];
                let moved = self.last_pos.replace(here).map_or(9.0, |l| Nav::flat(l, here));
                if moved < 0.35 && move_to.is_some() {
                    self.stuck_n += 1;
                    self.unstick_t = 0.5;
                    self.unstick_dir = g.rng.sign();
                    if self.stuck_n >= 3 {
                        (self.path, self.goal, self.repath_t, self.stuck_n) = (None, None, 0.0, 0);
                        self.wp += (self.mode == Mode::Route) as usize;
                    }
                } else {
                    self.stuck_n = 0;
                }
            }
        }
        if self.unstick_t > 0.0 {
            self.unstick_t -= DT;
            k |= key::JUMP | if self.unstick_dir > 0.0 { key::R } else { key::L };
        }

        self.seq += 1;
        Cmd { seq: self.seq, k, yaw: self.yaw, pitch: self.pitch, rt: 0.0 }
    }
}
