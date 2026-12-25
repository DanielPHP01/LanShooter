//! Боты. Налётчики маршрутами подходят к выбранному месту, закладывают заряд и стерегут его; охрана держит точки,
//! а после закладки идёт обезвреживать.
//!
//! Честность: бот знает о враге только то, что видел и слышал. Замечает не сразу, а тем дольше, чем враг дальше и чем
//! ближе к краю зрения; реагирует с задержкой, ведёт цель с отставанием, рука дрожит всегда, а не только в первый миг.
//! За стеной и в дыму целится туда, где видел врага последний раз, и не стреляет. Числа по сложности — в LEVELS.
use crate::game::{Charge, Game, Phase, DEFUSE_R, ROUND};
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
    /// Подход к месту по своему маршруту.
    Route,
    /// Идёт к месту закладки.
    Site,
    /// Стережёт место или заряд.
    Guard,
    /// Подбирает выпавший заряд.
    Fetch,
    /// Обезвреживает.
    Defuse,
    /// Держит точку обороны.
    Hold,
    /// Проверяет, где пропал враг.
    Search,
    /// Идёт прямо к врагам (разминка).
    Chase,
}

pub struct Bot {
    seq: i32,
    /// Личная меткость от 0 до 1; итог зависит ещё и от сложности.
    talent: f64,
    lv: &'static Level,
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
    /// Кого начал замечать и насколько (на единице — заметил).
    notice: Option<(i32, f64)>,
    /// Точка, которую ведёт прицелом: отстаёт от живой цели.
    track: P3,
    /// Сколько уже держит эту цель на прицеле.
    on_t: f64,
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
    alt_prev: bool,
    /// Ошибка руки сейчас и та, к которой она плывёт.
    err: [f64; 2],
    err_to: [f64; 2],
    err_t: f64,
    aim_head: bool,
    dodges: bool,
    strafe_t: f64,
    strafe_dir: f64,
    crouch_fight: bool,
    pub mode: Mode,
    route: usize,
    wp: usize,
    pub hold: Option<usize>,
    hold_until: f64,
    search_t: f64,
    guard_t: f64,
    look_yaw: f64,
    look_t: f64,
    /// Хочет бросить гранату в эту точку.
    toss: Option<P3>,
    /// Когда был зов напарника, который уже услышал.
    heard: f64,
}
/// Как часто свободный охранник откликается на зов.
const HELP: f64 = 0.4;

/// Чем отличаются лёгкие, обычные и сильные боты.
pub struct Level {
    /// Косинус половины поля зрения и дальность, м.
    fov: f64,
    range: f64,
    /// За сколько замечает врага прямо перед собой в 12 метрах, с.
    notice: f64,
    /// Сколько потом собирается с выстрелом, с.
    react: [f64; 2],
    /// Самый быстрый поворот, рад/с, и как резко доводит прицел, 1/с.
    turn: f64,
    pull: f64,
    /// Дрожание руки, рад.
    err: f64,
    /// Отставание от движущейся цели, с.
    lag: f64,
    /// Как часто целится в голову.
    head: f64,
    /// Какую долю отдачи гасит.
    comp: f64,
    burst: [f64; 2],
    pause: [f64; 2],
    /// Как часто уклоняется в перестрелке.
    dodge: f64,
    /// Как далеко слышит выстрелы, м, и как точно понимает, откуда, рад.
    hear: f64,
    deaf: f64,
    nade: f64,
}
pub static LEVELS: [Level; 3] = [
    Level { fov: 0.68, range: 42.0, notice: 0.5, react: [0.45, 0.8], turn: 3.0, pull: 5.0, err: 0.05, lag: 0.17, head: 0.0, comp: 0.1,
        burst: [0.15, 0.35], pause: [0.5, 1.0], dodge: 0.0, hear: 16.0, deaf: 0.5, nade: 0.08 },
    Level { fov: 0.55, range: 58.0, notice: 0.28, react: [0.3, 0.5], turn: 5.0, pull: 9.0, err: 0.027, lag: 0.1, head: 0.08, comp: 0.5,
        burst: [0.2, 0.45], pause: [0.3, 0.55], dodge: 0.4, hear: 24.0, deaf: 0.28, nade: 0.3 },
    Level { fov: 0.4, range: 75.0, notice: 0.13, react: [0.18, 0.32], turn: 8.5, pull: 15.0, err: 0.013, lag: 0.05, head: 0.25, comp: 0.85,
        burst: [0.25, 0.6], pause: [0.15, 0.32], dodge: 0.8, hear: 30.0, deaf: 0.12, nade: 0.6 },
];

impl Bot {
    pub fn new(rng: &mut Rng) -> Bot {
        Bot {
            seq: 0, talent: rng.f(), lv: &LEVELS[0], yaw: 0.0, pitch: 0.0, path: None, pi: 0, goal: None, repath_t: 0.0, target: None,
            react: 0.0, lost_t: 0.0, last_seen: None, notice: None, track: [0.0; 3], on_t: 0.0, alert: None, hurt_t: 0.0, stuck_t: 0.0, stuck_n: 0, last_pos: None, unstick_t: 0.0,
            unstick_dir: 1.0, burst: 0.0, pause: 0.0, alt_prev: false, err: [0.0; 2], err_to: [0.0; 2], err_t: 0.0, aim_head: false, dodges: false, strafe_t: 0.0,
            strafe_dir: 1.0, crouch_fight: false, mode: Mode::Route, route: 0, wp: 0, hold: None, hold_until: 0.0, search_t: 0.0,
            guard_t: 0.0, look_yaw: 0.0, look_t: 0.0, toss: None, heard: 0.0,
        }
    }
    #[cfg(test)]
    pub fn face(&mut self, yaw: f64) {
        self.yaw = yaw;
    }
    pub fn on_spawn(&mut self, g: &mut Game, me: usize) {
        let (seq, talent) = (self.seq, self.talent);
        *self = Bot { seq, talent, lv: &LEVELS[g.diff], ..Bot::new(&mut g.rng) };
        self.yaw = g.players[me].sim.body.yaw;
        if g.players[me].team == 0 {
            self.route = if g.rng.chance(0.25) { g.rng.below(g.map.routes.len()) } else { g.push[g.rng.chance(0.4) as usize] };
        } else {
            self.take_hold(g, None);
            self.hold_until = g.rng.range(40.0, 85.0);
        }
    }
    /// Прежнее дело кончилось: налётчик снова идёт к месту, охранник встаёт на ближайший пост.
    fn back(&mut self, g: &mut Game, team: usize, here: P3) {
        if team == 1 {
            self.take_hold(g, Some(here));
        } else {
            (self.mode, self.goal) = (Mode::Site, None);
        }
    }
    /// Занимает свободный пост поближе к точке at, а без неё — у мест для заряда.
    fn take_hold(&mut self, g: &mut Game, at: Option<P3>) {
        let taken: Vec<usize> = g.players.iter().filter(|p| p.team == 1 && p.alive).filter_map(|p| p.bot.as_ref()?.hold).collect();
        let mut free: Vec<usize> = (0..g.map.holds.len()).filter(|h| !taken.contains(h) && Some(*h) != self.hold).collect();
        let near = |h: usize| {
            let p = g.map.holds[h].p;
            match at {
                Some(at) => Nav::flat(p, at) + (p[1] - at[1]).abs() * 2.0,
                None => g.map.sites.iter().map(|s| Nav::flat(p, [(s.zone.x0 + s.zone.x1) / 2.0, 0.0, (s.zone.z0 + s.zone.z1) / 2.0])).fold(99.0, f64::min),
            }
        };
        free.sort_by(|&a, &b| near(a).total_cmp(&near(b)));
        free.truncate(if at.is_some() { 3 } else { 5 });
        self.hold = free.get(g.rng.below(free.len())).copied().or(self.hold).or(Some(0));
        self.mode = Mode::Hold;
        self.goal = None;
    }
    pub fn buy(&mut self, g: &mut Game, me: usize) {
        let money = |g: &Game| g.players[me].money;
        if g.players[me].sim.inv.p.is_none() {
            if money(g) >= 4850 && g.rng.chance(0.18) {
                g.buy(me, "sniper");
            } else if money(g) >= 3350 {
                g.buy(me, "rifle");
            } else if money(g) >= 1900 {
                let w = if g.rng.chance(0.3) { "shotgun" } else { "smg" };
                g.buy(me, w);
            }
        }
        if g.players[me].armor < 100 && money(g) >= 650 && (g.round > 1 || g.rng.chance(0.5)) {
            g.buy(me, "armor");
        }
        if money(g) >= 400 && g.rng.chance(0.5) {
            g.buy(me, "kit");
        }
        if money(g) >= 300 && g.rng.chance(0.5) {
            g.buy(me, "frag");
        }
    }
    /// Насколько этот бот хуже (больше 1) или лучше среднего на своём уровне.
    fn clumsy(&self) -> f64 {
        1.25 - 0.5 * self.talent
    }
    /// Примерное место: направление с ошибкой, расстояние на глаз.
    fn vague(rng: &mut Rng, me: P3, at: P3, off: f64) -> P3 {
        let (s, c) = rng.range(-off, off).sin_cos();
        let k = rng.range(0.7, 1.3);
        let (dx, dz) = (at[0] - me[0], at[2] - me[2]);
        [me[0] + (dx * c - dz * s) * k, at[1], me[2] + (dx * s + dz * c) * k]
    }
    pub fn on_sound(&mut self, rng: &mut Rng, me: P3, at: P3) {
        if self.target.is_none() && Nav::flat(at, me) <= self.lv.hear {
            self.alert = Some((Self::vague(rng, me, at, self.lv.deaf), 2.5));
        }
    }
    pub fn on_hurt(&mut self, rng: &mut Rng, me: P3, from: P3) {
        self.hurt_t = 1.5;
        if self.target.is_none() {
            self.alert = Some((Self::vague(rng, me, [from[0], from[1] + 1.4, from[2]], self.lv.deaf * 0.8), 3.0));
        }
    }

    /// Что бот видит у врага прямо сейчас: голову и грудь.
    pub fn sight(g: &Game, eye: P3, q: &Body) -> [Option<P3>; 2] {
        let (head, chest) = if q.c { (1.0, 0.7) } else { (1.6, 1.15) };
        [head, chest].map(|h| {
            let p = [q.x, q.y + h, q.z];
            (g.world.visible(eye, p) && !g.smoked(eye, p)).then_some(p)
        })
    }

    /// Ищет врагов глазами, раз в 0,1 с.
    fn perceive(&mut self, g: &mut Game, me: usize) {
        const STEP: f64 = 0.1;
        let my = &g.players[me];
        let (b, team) = (my.sim.body, my.team);
        let eye = b.eye();
        let (fx, fz) = (-self.yaw.sin(), -self.yaw.cos());
        let mut best: Option<(f64, i32, f64, P3)> = None;
        for q in g.players.iter().filter(|q| q.alive && q.team != team) {
            let qb = &q.sim.body;
            let (dx, dz) = (qb.x - b.x, qb.z - b.z);
            let d = hypot3(dx, dz, qb.y - b.y);
            let front = (dx * fx + dz * fz) / hypot2(dx, dz).max(0.01);
            // вплотную чувствует и сбоку, но не спиной
            let edge = if d < 2.5 { self.lv.fov - 0.5 } else { self.lv.fov };
            if d > self.lv.range || front < edge || best.is_some_and(|(bd, ..)| d >= bd) {
                continue;
            }
            let seen = Self::sight(g, eye, qb);
            if let Some(p) = seen[1].or(seen[0]) {
                // дальний, сидящий, неподвижный и у края зрения заметен хуже
                let mut slow = (d / 12.0).clamp(0.4, 3.5) * (1.0 + 2.0 * (1.0 - front));
                if qb.c || qb.speed() < 0.5 {
                    slow *= 1.4;
                }
                if seen[1].is_none() {
                    slow *= 1.5;
                }
                if self.mode == Mode::Hold && self.arrived(&b) {
                    // ждёт врага именно здесь
                    slow *= 0.35;
                }
                if self.hurt_t > 0.0 || self.alert.is_some_and(|a| a.1 > 0.0) {
                    slow *= 0.6;
                }
                best = Some((d, q.sim.id, slow, p));
            }
        }
        let Some((_, id, slow, p)) = best else {
            self.notice = self.notice.map(|(i, k)| (i, k - STEP / 1.5)).filter(|n| n.1 > 0.0);
            return;
        };
        if self.target == Some(id) {
            return;
        }
        let k = self.notice.map_or(0.0, |(i, k)| if i == id { k } else { k * 0.5 }) + STEP / (self.lv.notice * slow * self.clumsy());
        self.notice = Some((id, k));
        // на текущую цель смотрит, пока та на виду; другого врага берёт, когда заметит
        if k >= 1.0 && (self.target.is_none() || self.lost_t > 0.2) {
            self.target = Some(id);
            let ready = if self.mode == Mode::Hold && self.arrived(&b) { 0.55 } else { 1.0 };
            self.react = g.rng.range(self.lv.react[0], self.lv.react[1]) * self.clumsy() * ready;
            (self.on_t, self.lost_t, self.err_t, self.burst) = (0.0, 0.0, 0.0, 0.0);
            self.track = p;
            self.aim_head = g.rng.chance(self.lv.head);
            self.dodges = g.rng.chance(self.lv.dodge);
            self.crouch_fight = g.rng.chance(0.3);
            self.notice = None;
            if team == 1 && g.call.is_none_or(|c| g.time - c.1 > 5.0) {
                g.call = Some((p, g.time));
                self.heard = g.time;
            }
        }
    }
    /// Враг пропал из виду: налётчик идёт проверить место, где его видел, охранник до закладки ждёт на посту.
    fn lose(&mut self, g: &mut Game, me: usize) {
        self.target = None;
        if let Some(p) = self.last_seen {
            let my = &g.players[me];
            if my.sim.inv.frag > 0 && (7.0..20.0).contains(&Nav::flat(p, my.pos())) && g.rng.chance(self.lv.nade) {
                self.toss = Some(p);
            }
            if my.team == 1 && g.phase == Phase::Live {
                // спешить некуда: держит на прицеле место, где враг пропал
                self.alert = Some(([p[0], p[1] + 1.3, p[2]], 4.0));
                if self.mode == Mode::Search {
                    let here = g.players[me].pos();
                    self.back(g, 1, here);
                }
                return;
            }
            self.set_goal(p);
            self.mode = Mode::Search;
            self.search_t = 6.0;
        }
    }

    fn set_goal(&mut self, p: P3) {
        self.goal = Some(p);
        self.path = None;
    }
    fn arrived(&self, b: &Body) -> bool {
        self.goal.is_none_or(|g| hypot2(g[0] - b.x, g[2] - b.z) < 1.2 && (g[1] - b.y).abs() < 1.5)
    }

    /// Ближе всех ли бот к точке среди живых ботов своей команды.
    fn nearest(g: &Game, me: usize, at: P3) -> bool {
        let team = g.players[me].team;
        let d = |i: usize| Nav::flat(g.players[i].pos(), at) + (g.players[i].pos()[1] - at[1]).abs() * 3.0;
        let mine = d(me);
        !(0..g.players.len()).any(|i| {
            let p = &g.players[i];
            i != me && p.is_bot && p.alive && p.team == team && (d(i), i) < (mine, me)
        })
    }
    /// Точка на расстоянии от lo до hi от заданной, откуда её видно.
    fn spot_near(g: &mut Game, at: P3, lo: f64, hi: f64) -> P3 {
        for _ in 0..12 {
            let (a, r) = (g.rng.range(0.0, TAU), g.rng.range(lo, hi));
            let (s, c) = a.sin_cos();
            if let Some(n) = g.nav.nearest([at[0] + s * r, at[1], at[2] + c * r]) {
                let p = g.nav.at(n);
                let sees = g.world.visible([p[0], p[1] + 1.5, p[2]], [at[0], at[1] + 0.6, at[2]]);
                if sees && (p[1] - at[1]).abs() < 1.0 && Nav::flat(p, at) < hi + 1.0 {
                    return p;
                }
            }
        }
        at
    }
    fn site_spot(g: &mut Game) -> P3 {
        let z = &g.map.sites[g.plan].zone;
        let mid = [(z.x0 + z.x1) / 2.0, 0.0, (z.z0 + z.z1) / 2.0];
        for _ in 0..12 {
            let p = [g.rng.range(z.x0, z.x1), 0.0, g.rng.range(z.z0, z.z1)];
            if let Some(q) = g.nav.nearest(p).map(|n| g.nav.at(n)).filter(|q| g.map.site_at(*q) == Some(g.plan) && q[1] < 0.3) {
                return q;
            }
        }
        mid
    }

    fn plan_goal(&mut self, g: &mut Game, me: usize) {
        let (b, team, id) = (g.players[me].sim.body, g.players[me].team, g.players[me].sim.id);
        if g.phase == Phase::Warm {
            self.mode = Mode::Chase;
            if self.goal.is_none() || self.repath_t <= 0.0 {
                let en: Vec<P3> = g.players.iter().filter(|q| q.alive && q.team != team).map(|q| q.pos()).collect();
                if !en.is_empty() {
                    self.set_goal(en[g.rng.below(en.len())]);
                }
                self.repath_t = 4.0;
            }
            return;
        }
        let carrier = g.charge == Charge::Carried(id);
        // заряд важнее прежних дел
        match g.charge {
            Charge::Dropped(p) if team == 0 && Self::nearest(g, me, p) => {
                if self.mode != Mode::Fetch {
                    self.mode = Mode::Fetch;
                    self.set_goal(p);
                }
                return;
            }
            Charge::Planted { p, .. } => {
                if team == 1 && Self::nearest(g, me, p) {
                    if self.mode != Mode::Defuse {
                        self.mode = Mode::Defuse;
                        self.set_goal(p);
                    }
                    return;
                }
                if !matches!(self.mode, Mode::Guard | Mode::Search) {
                    self.guard_t = g.rng.range(8.0, 16.0);
                    self.mode = Mode::Guard;
                    let spot = Self::spot_near(g, p, 2.0, 7.0);
                    self.set_goal(spot);
                }
            }
            _ if matches!(self.mode, Mode::Fetch | Mode::Defuse) => self.back(g, team, b.eye()),
            _ => {}
        }
        if self.mode == Mode::Search {
            if self.search_t > 0.0 && !self.arrived(&b) {
                return;
            }
            self.back(g, team, b.eye());
        }
        if self.mode == Mode::Route {
            let route = &g.map.routes[self.route];
            // две первые точки маршрута — подход, дальше к месту; если времени мало, сразу к месту
            if self.wp >= 2 || (g.phase == Phase::Live && g.phase_t < 45.0) {
                self.mode = Mode::Site;
                self.goal = None;
            } else if self.goal.is_none() {
                self.set_goal(route[self.wp]);
            } else if self.arrived(&b) {
                self.wp += 1;
                self.goal = None;
            }
        }
        if self.mode == Mode::Site {
            if self.goal.is_none() {
                let spot = Self::site_spot(g);
                self.set_goal(spot);
            } else if !carrier && self.arrived(&b) {
                self.mode = Mode::Guard;
                self.guard_t = g.rng.range(4.0, 9.0);
            }
        }
        if self.mode == Mode::Guard {
            if carrier {
                self.mode = Mode::Site;
                self.goal = None;
                return;
            }
            self.guard_t -= DT;
            if self.guard_t <= 0.0 && self.arrived(&b) {
                self.guard_t = g.rng.range(6.0, 12.0);
                let spot = match g.charge {
                    Charge::Planted { p, .. } => Self::spot_near(g, p, 2.0, 7.0),
                    _ => Self::site_spot(g),
                };
                self.set_goal(spot);
            }
        }
        if self.mode == Mode::Hold {
            let elapsed = if g.phase == Phase::Live { ROUND - g.phase_t } else { 0.0 };
            let call = g.call.filter(|c| c.1 > self.heard && g.time - c.1 < 3.0);
            if let Some((at, t)) = call {
                // напарник увидел врага: кто свободен, занимает пост поближе к тому месту
                self.heard = t;
                let far = Nav::flat(at, [b.x, b.y, b.z]);
                if (12.0..45.0).contains(&far) && g.rng.chance(HELP) {
                    self.take_hold(g, Some(at));
                }
            } else if elapsed > self.hold_until {
                // пост надоел: меняет его, но по дому наугад не бродит
                self.hold_until = elapsed + g.rng.range(25.0, 50.0);
                self.take_hold(g, None);
            } else if let (None, Some(h)) = (self.goal, self.hold) {
                self.set_goal(g.map.holds[h].p);
            }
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
        self.repath_t = if self.mode == Mode::Chase { 4.0 } else { 12.0 };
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
        let fighting = matches!(g.phase, Phase::Live | Phase::Planted | Phase::Warm);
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
        // видна ли цель в этот самый миг: без этого не стреляет и не знает, куда она пошла
        let sight = target.map_or([None; 2], |tb| Self::sight(g, b.eye(), &tb));
        let spotted = sight[0].or(sight[1]).is_some();
        if target.is_some() && !spotted {
            self.lost_t += DT;
            if self.lost_t > 1.2 {
                self.lose(g, me);
            }
        }
        let target = target.filter(|_| self.target.is_some());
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
        // дошёл до дела: закладывает или обезвреживает, если рядом нет врага
        let here = [b.x, b.y, b.z];
        let working = target.is_none() && match g.charge {
            Charge::Carried(c) => c == id && self.mode == Mode::Site && g.phase == Phase::Live && self.arrived(&b) && g.map.site_at(here).is_some(),
            Charge::Planted { p, .. } => {
                self.mode == Mode::Defuse && g.phase == Phase::Planted && hypot3(p[0] - b.x, p[1] - b.y, p[2] - b.z) < DEFUSE_R - 0.25
            }
            _ => false,
        };
        if working {
            k |= key::USE | key::CROUCH;
            self.alert = None;
        }
        if target.is_some() || !fighting {
            self.toss = None;
        }

        if let Some(tb) = target {
            if spotted {
                let at = if self.aim_head { sight[0].or(sight[1]) } else { sight[1].or(sight[0]) }.unwrap_or(self.track);
                if self.lost_t > 0.25 {
                    // враг спрятался и вышел снова: опять нужно время
                    self.react = g.rng.range(self.lv.react[0], self.lv.react[1]) * 0.75 * self.clumsy();
                    self.on_t = 0.0;
                }
                (self.lost_t, self.last_seen) = (0.0, Some([tb.x, tb.y, tb.z]));
                let f = 1.0 - (-DT / self.lv.lag).exp();
                self.track = std::array::from_fn(|k| self.track[k] + (at[k] - self.track[k]) * f);
                self.react -= DT;
                self.on_t += DT;
            }
            look = Some(self.track);
            // рука плывёт от одной ошибки к другой; первые мгновения промахивается сильнее
            self.err_t -= DT;
            if self.err_t <= 0.0 {
                self.err_t = g.rng.range(0.35, 0.8);
                let e = self.lv.err * self.clumsy() * (1.0 + 1.3 * (-self.on_t / 0.7).exp());
                let (s, c) = g.rng.range(0.0, TAU).sin_cos();
                let r = e * g.rng.range(0.25, 1.4);
                self.err_to = [c * r, s * r * 0.7];
            }
            let f = 1.0 - (-DT * 6.0).exp();
            self.err = std::array::from_fn(|k| self.err[k] + (self.err_to[k] - self.err[k]) * f);
            let dist = hypot2(tb.x - b.x, tb.z - b.z);
            // уклонение: бежит в паузе между очередями, стреляет стоя
            self.strafe_t -= DT;
            if self.strafe_t <= 0.0 {
                self.strafe_t = g.rng.range(0.4, 1.1);
                self.strafe_dir = g.rng.sign();
            }
            let scope = def.scoped.is_some();
            if self.dodges && !scope && dist > 4.0 && self.burst <= 0.0 && self.pause > 0.12 {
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
            if self.mode == Mode::Hold && t < 0.5 && g.rng.chance(0.001) {
                self.mode = Mode::Search;
                self.search_t = 6.0;
                self.set_goal([at[0], at[1] - 1.4, at[2]]);
            }
        }

        let holding = working || self.toss.is_some() || (matches!(self.mode, Mode::Hold | Mode::Guard) && self.arrived(&b));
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
        if holding && look.is_none() && !working {
            if let (Mode::Hold, Some(h)) = (self.mode, self.hold) {
                let l = g.map.holds[h].look;
                look = Some([l[0], l[1] + 1.4, l[2]]);
            } else {
                // осматривается: чаще туда, где дальше видно
                self.look_t -= DT;
                if self.look_t <= 0.0 {
                    self.look_t = g.rng.range(0.8, 2.0);
                    let mut best = 0.0;
                    // заложенный заряд не упускает из виду
                    if let Charge::Planted { p, .. } = g.charge {
                        if g.rng.chance(0.6) {
                            (best, self.look_yaw) = (99.0, (-(p[0] - b.x)).atan2(-(p[2] - b.z)));
                        }
                    }
                    for _ in 0..6 {
                        let a = g.rng.range(-PI, PI);
                        let far = g.world.raycast(b.eye(), [-a.sin(), 0.0, -a.cos()], 40.0).map_or(40.0, |h| h.t) * g.rng.range(0.6, 1.0);
                        if far > best {
                            (best, self.look_yaw) = (far, a);
                        }
                    }
                }
                look = Some([b.x - self.look_yaw.sin() * 10.0, b.eye()[1], b.z - self.look_yaw.cos() * 10.0]);
            }
        }

        // поворот
        let (mut want_yaw, mut want_pitch) = (self.yaw, 0.0);
        if let Some(l) = look {
            want_yaw = (-(l[0] - b.x)).atan2(-(l[2] - b.z)) + self.err[0];
            want_pitch = (l[1] - b.eye()[1]).atan2(hypot2(l[0] - b.x, l[2] - b.z)) + self.err[1];
        } else if let Some(m) = move_to {
            want_yaw = (-(m[0] - b.x)).atan2(-(m[2] - b.z));
        }
        if let Some(p) = self.toss {
            // навесом: при скорости 15 м/с и тяжести 14 м/с² такой угол доносит гранату до точки
            let d = Nav::flat(p, here);
            want_yaw = (-(p[0] - b.x)).atan2(-(p[2] - b.z));
            want_pitch = 0.5 * (14.0 * d / 225.0).min(1.0).asin() - 0.12;
            if wrap(want_yaw - self.yaw).abs() < 0.05 && (want_pitch - self.pitch).abs() < 0.05 {
                k |= key::FRAG;
                self.toss = None;
            }
        }
        if target.is_some() {
            // гасит отдачу мышью, насколько умеет
            want_yaw += inv.punch[1].to_radians() * self.lv.comp;
            want_pitch -= inv.punch[0].to_radians() * self.lv.comp;
        }
        let (top, pull) = if target.is_some() { (self.lv.turn, self.lv.pull) } else { (4.5, 10.0) };
        let turn = |d: f64| (d * (pull * DT).min(1.0)).clamp(-top * DT, top * DT);
        self.yaw = wrap(self.yaw + turn(wrap(want_yaw - self.yaw)));
        self.pitch += turn(want_pitch - self.pitch);

        // стрельба
        if let Some(tb) = target.filter(|_| spotted && self.react <= 0.0 && fighting) {
            let err = wrap(want_yaw - self.yaw).abs() + (want_pitch - self.pitch).abs();
            let dist = hypot2(tb.x - b.x, tb.z - b.z);
            let scope = def.scoped.is_some();
            let tol = if scope { 0.012 } else { (0.6 / dist.max(1.0)).max(0.04) };
            if scope && !inv.sc && dist > 7.0 && inv.cd <= 0.0 {
                if !self.alt_prev {
                    k |= key::ALT;
                }
            } else if err < tol && (def.pellets == 1 || dist < 20.0) {
                if def.auto {
                    if self.burst > 0.0 {
                        k |= key::FIRE;
                        self.burst -= DT;
                    } else {
                        self.pause -= DT;
                        if self.pause <= 0.0 {
                            // далеко стреляет короче
                            let far = if dist > 20.0 { 0.55 } else { 1.0 };
                            self.burst = g.rng.range(self.lv.burst[0], self.lv.burst[1]) * far;
                            self.pause = g.rng.range(self.lv.pause[0], self.lv.pause[1]);
                        }
                    }
                } else if self.pause > 0.0 {
                    self.pause -= DT;
                } else if inv.cd <= 0.0 && !inv.fh {
                    k |= key::FIRE;
                    self.pause = g.rng.range(self.lv.pause[0], self.lv.pause[1]) * 0.6;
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
                let moved = self.last_pos.replace(here).map_or(9.0, |l| Nav::flat(l, here));
                if moved < 0.35 && move_to.is_some() {
                    self.stuck_n += 1;
                    self.unstick_t = 0.5;
                    self.unstick_dir = g.rng.sign();
                    if self.stuck_n >= 3 {
                        (self.path, self.goal, self.repath_t, self.stuck_n) = (None, None, 0.0, 0);
                        self.wp += (self.mode == Mode::Route) as usize;
                        self.guard_t = 0.0;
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
