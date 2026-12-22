//! Авторитетная логика матча: игроки, боты, раунды, экономика, попадания с откатом позиций.
//! Клиент присылает только нажатия и углы; где он стоит и сколько у него патронов, решает сервер.
use crate::bots::{Bot, BOT_NAMES};
use crate::net::Out;
use crate::rng::Rng;
use osobnyak_core::json::{quote, Json};
use osobnyak_core::map::{mansion, Map, Spawn};
use osobnyak_core::movement::{sim_cmd, Body, Cmd, Sim, DT};
use osobnyak_core::nav::Nav;
use osobnyak_core::weapons::{Ammo, Fire, Inventory, Slot, Wpn, AMMO_PRICE, ARMOR_PRICE};
use osobnyak_core::world::{ray_box, World};
use osobnyak_core::{hypot2, r2, r3, round_half_up};
use std::collections::VecDeque;
use std::fmt::Write;
use std::time::Instant;

pub const TEAM_NAMES: [&str; 2] = ["Налётчики", "Охрана"];
pub const TEAM_SIZE: usize = 5;
const FREEZE: f64 = 5.0;
pub const ROUND: f64 = 115.0;
const END: f64 = 6.0;
const OVER: f64 = 10.0;
const BUY_TIME: f64 = 25.0;
const WIN_ROUNDS: i32 = 8;
const START_MONEY: i32 = 800;
const MAX_MONEY: i32 = 10000;
const WIN_REWARD: i32 = 3000;
const LOSS_BASE: i32 = 1400;
const LOSS_STEP: i32 = 500;
const LOSS_MAX: i32 = 2900;
/// Дальность пули, м.
const MAX_SHOT: f64 = 160.0;
/// Насколько далеко в прошлое откатываем цели, мс.
const REWIND_MS: f64 = 350.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Waiting,
    Freeze,
    Live,
    End,
    Over,
}
impl Phase {
    fn name(self) -> &'static str {
        match self {
            Phase::Waiting => "waiting",
            Phase::Freeze => "freeze",
            Phase::Live => "live",
            Phase::End => "end",
            Phase::Over => "over",
        }
    }
}

#[derive(Clone, Copy)]
struct Past {
    t: f64,
    p: [f64; 3],
    c: bool,
}

pub struct Player {
    pub sim: Sim,
    pub name: String,
    pub team: usize,
    pub is_bot: bool,
    /// Мозг бота. На время хода вынимается, поэтому «бот ли это» смотрим по is_bot.
    pub bot: Option<Box<Bot>>,
    out: Option<Out>,
    pub alive: bool,
    pub hp: i32,
    pub armor: i32,
    pub money: i32,
    pub kills: i32,
    pub deaths: i32,
    ping: i32,
    cmds: VecDeque<Cmd>,
    /// Сколько команд игрок вправе исполнить сейчас: лишние команды не ускоряют бег.
    credit: f64,
    last_queued: i32,
    last_seq: i32,
    hist: VecDeque<Past>,
    god: bool,
}
impl Player {
    pub fn pos(&self) -> [f64; 3] {
        [self.sim.body.x, self.sim.body.y, self.sim.body.z]
    }
    fn send(&self, s: &str) {
        if let Some(o) = &self.out {
            o.text(s);
        }
    }
    /// Где игрок был в момент t (мс): точка ног и присед.
    fn pos_at(&self, t: f64) -> ([f64; 3], bool) {
        let now = (self.pos(), self.sim.body.c);
        let h = &self.hist;
        match h.back() {
            None => return now,
            Some(l) if t >= l.t => return now,
            _ => {}
        }
        for i in (1..h.len()).rev() {
            let (a, b) = (h[i - 1], h[i]);
            if a.t <= t {
                let f = (t - a.t) / (b.t - a.t).max(1.0);
                return (std::array::from_fn(|k| a.p[k] + (b.p[k] - a.p[k]) * f), if f < 0.5 { a.c } else { b.c });
            }
        }
        (h[0].p, h[0].c)
    }
}

pub struct Game {
    pub map: Map,
    pub world: World,
    pub nav: Nav,
    pub rng: Rng,
    /// Порядок входа важен: по нему раздаются места появления.
    pub players: Vec<Player>,
    next_id: i32,
    pub phase: Phase,
    pub phase_t: f64,
    pub round: i32,
    pub score: [i32; 2],
    loss_streak: [i32; 2],
    time: f64,
    pub tick_n: u64,
    /// События для следующего снимка, готовыми кусками JSON.
    ev: Vec<String>,
    bot_name: usize,
    roster_dirty: bool,
    roster_t: f64,
    ping_t: f64,
    epoch: Instant,
    dev: bool,
    pub quiet: bool,
    pub shots: u64,
}

impl Game {
    pub fn new(rng: Rng, dev: bool, quiet: bool) -> Game {
        let map = mansion();
        let world = World::new(&map.boxes);
        let t0 = Instant::now();
        let seeds: Vec<Spawn> = map.spawns.iter().flatten().copied().collect();
        let nav = Nav::new(&world, &map.bounds, &seeds);
        let mut g = Game {
            map, world, nav, rng, players: Vec::new(), next_id: 1, phase: Phase::Waiting, phase_t: 0.0, round: 0, score: [0; 2],
            loss_streak: [0; 2], time: 0.0, tick_n: 0, ev: Vec::new(), bot_name: 0, roster_dirty: true, roster_t: 0.0, ping_t: 0.0,
            epoch: Instant::now(), dev, quiet, shots: 0,
        };
        g.log(&format!("навигация: {} узлов за {} мс", g.nav.nodes.len(), t0.elapsed().as_millis()));
        for team in 0..2 {
            for _ in 0..TEAM_SIZE {
                g.add_bot(team);
            }
        }
        g
    }

    pub fn log(&self, s: &str) {
        if !self.quiet {
            crate::log(s);
        }
    }
    fn now_ms(&self) -> f64 {
        round_half_up(self.time * 1000.0)
    }
    pub fn idx(&self, id: i32) -> Option<usize> {
        self.players.iter().position(|p| p.sim.id == id)
    }
    fn count(&self, team: usize, f: impl Fn(&Player) -> bool) -> usize {
        self.players.iter().filter(|p| p.team == team && f(p)).count()
    }
    fn humans(&self, team: usize) -> usize {
        self.count(team, |p| !p.is_bot)
    }

    pub fn is_full(&self) -> bool {
        self.humans(0) >= TEAM_SIZE && self.humans(1) >= TEAM_SIZE
    }

    fn new_player(&mut self, name: String, team: usize, out: Option<Out>) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        let is_bot = out.is_none();
        self.players.push(Player {
            sim: Sim { id, body: Body::new(0.0, -50.0, 0.0, 0.0), inv: Inventory::default(), frozen: true },
            name, team, is_bot, bot: None, out, alive: false, hp: 0, armor: 0, money: START_MONEY, kills: 0, deaths: 0, ping: 0,
            cmds: VecDeque::new(), credit: 0.0, last_queued: 0, last_seq: 0, hist: VecDeque::new(), god: false,
        });
        self.roster_dirty = true;
        self.players.len() - 1
    }
    fn add_bot(&mut self, team: usize) -> usize {
        let name = format!("БОТ {}", BOT_NAMES[self.bot_name % BOT_NAMES.len()]);
        self.bot_name += 1;
        let i = self.new_player(name, team, None);
        self.players[i].bot = Some(Box::new(Bot::new(&mut self.rng)));
        i
    }

    fn free_spawn(&mut self, team: usize) -> Spawn {
        let list = &self.map.spawns[team];
        let busy = |s: &Spawn| self.players.iter().any(|p| p.team == team && p.alive && hypot2(p.sim.body.x - s.x, p.sim.body.z - s.z) < 1.2);
        match list.iter().find(|s| !busy(s)) {
            Some(s) => *s,
            None => list[self.rng.below(list.len())],
        }
    }
    fn spawn(&mut self, i: usize, s: Spawn) {
        let p = &mut self.players[i];
        p.sim.body = Body::new(s.x, s.y, s.z, s.yaw);
        p.alive = true;
        p.hp = 100;
        p.hist.clear();
        let inv = &mut p.sim.inv;
        (inv.cd, inv.rl, inv.sc, inv.sa) = (0.0, 0.0, false, 0.0);
        self.with_bot(i, |b, g| b.on_spawn(g, i));
    }
    /// Даёт боту ход: мозг вынимается, поэтому он может свободно читать и менять игру.
    fn with_bot<R>(&mut self, i: usize, f: impl FnOnce(&mut Bot, &mut Game) -> R) -> Option<R> {
        let mut b = self.players[i].bot.take()?;
        let r = f(&mut b, self);
        self.players[i].bot = Some(b);
        Some(r)
    }

    // ---------- подключения ----------
    /// team: 0, 1 или что угодно другое — «куда меньше людей». None — живых игроков уже десять.
    pub fn join(&mut self, out: Out, name: &str, team: i32) -> Option<i32> {
        let clean: String = name.chars().filter(|c| !c.is_control() && !matches!(c, '<' | '>')).take(16).collect();
        let name = if clean.trim().is_empty() { "Игрок".to_string() } else { clean.trim().to_string() };
        let mut team = match team {
            0 | 1 => team as usize,
            _ => (self.humans(0) > self.humans(1)) as usize,
        };
        if self.humans(team) >= TEAM_SIZE {
            team = 1 - team;
        }
        if self.humans(team) >= TEAM_SIZE {
            return None;
        }
        self.log(&format!("+ {name} ({}) → {}", out.ip, TEAM_NAMES[team]));
        let i = self.new_player(name.clone(), team, Some(out));
        let id = self.players[i].sim.id;
        if let Some(money) = self.remove_bot(team) {
            let me = self.idx(id)?;
            self.players[me].money = money.max(START_MONEY);
        }
        let i = self.idx(id)?;
        self.players[i].send(&format!("{{\"t\":\"w\",\"id\":{id},\"team\":{team}}}"));
        match self.phase {
            Phase::Waiting => self.start_match(),
            Phase::Freeze => {
                let s = self.free_spawn(team);
                self.spawn(i, s);
            }
            _ => {}
        }
        self.say(&format!("{name} вошёл за команду «{}»", TEAM_NAMES[team]));
        Some(id)
    }
    fn say(&mut self, text: &str) {
        self.ev.push(format!("{{\"e\":\"msg\",\"text\":{}}}", quote(text)));
    }
    /// Убирает одного бота (сначала погибшего) и возвращает его деньги.
    fn remove_bot(&mut self, team: usize) -> Option<i32> {
        let pick = |alive: bool| self.players.iter().position(|p| p.team == team && p.is_bot && p.alive == alive);
        let i = pick(false).or_else(|| pick(true))?;
        self.roster_dirty = true;
        Some(self.players.remove(i).money)
    }

    pub fn leave(&mut self, id: i32) {
        let Some(i) = self.idx(id) else { return };
        let p = self.players.remove(i);
        self.log(&format!("- {}", p.name));
        self.say(&format!("{} вышел", p.name));
        let b = self.add_bot(p.team);
        self.players[b].money = p.money;
        if self.phase == Phase::Freeze {
            let s = self.free_spawn(p.team);
            self.spawn(b, s);
        }
        if self.players.iter().all(|p| p.is_bot) {
            self.phase = Phase::Waiting;
            self.log("игроков нет — ожидание");
        }
    }

    fn change_team(&mut self, id: i32, team: i32) {
        let (Some(i), Ok(team)) = (self.idx(id), usize::try_from(team)) else { return };
        let old = self.players[i].team;
        if team > 1 || team == old || self.humans(team) >= TEAM_SIZE {
            return;
        }
        let p = &mut self.players[i];
        if p.alive && self.phase == Phase::Live {
            p.deaths += 1;
        }
        p.alive = false;
        self.remove_bot(team);
        let Some(i) = self.idx(id) else { return };
        self.players[i].team = team;
        let name = self.players[i].name.clone();
        let b = self.add_bot(old);
        if self.phase == Phase::Freeze {
            let s = self.free_spawn(team);
            self.spawn(i, s);
            let s = self.free_spawn(old);
            self.spawn(b, s);
        }
        self.say(&format!("{name} перешёл в команду «{}»", TEAM_NAMES[team]));
        self.roster_dirty = true;
    }

    pub fn on_message(&mut self, id: i32, m: &Json) {
        let Some(i) = self.idx(id) else { return };
        let ms = self.epoch.elapsed().as_millis() as f64;
        let p = &mut self.players[i];
        match m.get("t").str() {
            "c" => {
                for c in m.get("c").arr().iter().filter(|c| c.arr().len() >= 5) {
                    let yaw = c.at(2).num();
                    let cmd = Cmd {
                        seq: c.at(0).int(), k: c.at(1).int() as u32, yaw: if yaw.abs() < 1e5 { yaw } else { 0.0 },
                        pitch: c.at(3).num().clamp(-1.55, 1.55), rt: c.at(4).num(),
                    };
                    if cmd.seq > p.last_queued {
                        p.last_queued = cmd.seq;
                        p.cmds.push_back(cmd);
                    }
                }
                while p.cmds.len() > 40 {
                    p.cmds.pop_front();
                }
            }
            "b" => {
                self.buy(i, m.get("i").str());
            }
            "p" => p.ping = (ms - m.get("s").num()).clamp(0.0, 999.0) as i32,
            "team" => self.change_team(id, m.get("team").int()),
            "dev" if self.dev && p.alive => {
                // только для проверок (--dev): поставить игрока в точку, сделать неуязвимым
                if let Some(x) = m.get("x").opt_num() {
                    let yaw = p.sim.body.yaw;
                    p.sim.body = Body::new(x, m.get("y").num(), m.get("z").num(), yaw);
                }
                p.god = m.get("god").truthy();
            }
            _ => {}
        }
    }

    // ---------- покупки ----------
    pub fn can_buy(&self, i: usize) -> bool {
        let p = &self.players[i];
        let elapsed = match self.phase {
            Phase::Freeze => 0.0,
            Phase::Live => ROUND - self.phase_t + FREEZE,
            _ => return false,
        };
        p.alive && elapsed <= BUY_TIME && self.map.buy_zones[p.team].has(p.sim.body.x, p.sim.body.z)
    }
    pub fn buy(&mut self, i: usize, item: &str) -> bool {
        if !self.can_buy(i) {
            return false;
        }
        let p = &mut self.players[i];
        let inv = &mut p.sim.inv;
        match (item, Wpn::from_id(item)) {
            ("armor", _) => {
                if p.money < ARMOR_PRICE || p.armor >= 100 {
                    return false;
                }
                p.money -= ARMOR_PRICE;
                p.armor = 100;
            }
            ("ammo", _) => {
                if p.money < AMMO_PRICE {
                    return false;
                }
                p.money -= AMMO_PRICE;
                for a in [&mut inv.p, &mut inv.s].into_iter().flatten() {
                    a.res = a.id.def().res;
                }
            }
            (_, Some(w)) if w != Wpn::Pistol => {
                let price = w.def().price;
                if p.money < price || inv.p.is_some_and(|a| a.id == w) {
                    return false;
                }
                p.money -= price;
                inv.give_primary(w);
            }
            _ => return false,
        }
        self.roster_dirty = true;
        true
    }

    // ---------- раунды ----------
    fn start_match(&mut self) {
        (self.score, self.loss_streak, self.round) = ([0; 2], [0; 2], 0);
        for p in &mut self.players {
            (p.money, p.kills, p.deaths, p.armor, p.alive) = (START_MONEY, 0, 0, 0, false);
            p.sim.inv = Inventory::default();
        }
        self.log("новый матч");
        self.start_round();
    }
    fn start_round(&mut self) {
        self.round += 1;
        (self.phase, self.phase_t) = (Phase::Freeze, FREEZE);
        for team in 0..2 {
            let mut spots = self.map.spawns[team].clone();
            self.rng.shuffle(&mut spots);
            let list: Vec<usize> = (0..self.players.len()).filter(|&i| self.players[i].team == team).collect();
            for (n, i) in list.into_iter().enumerate() {
                let p = &mut self.players[i];
                if !p.alive {
                    p.sim.inv = Inventory::default();
                    p.armor = 0;
                } else {
                    // выжившим возвращаем хотя бы половину запаса
                    for a in [&mut p.sim.inv.p, &mut p.sim.inv.s].into_iter().flatten() {
                        a.res = a.res.max(a.id.def().res / 2);
                    }
                }
                self.spawn(i, spots[n % spots.len()]);
                self.with_bot(i, |b, g| b.buy(g, i));
            }
        }
        self.ev.push(format!("{{\"e\":\"round\",\"n\":{}}}", self.round));
        self.log(&format!("раунд {}, счёт {}:{}", self.round, self.score[0], self.score[1]));
        self.roster_dirty = true;
    }
    /// winner: None — ничья.
    fn end_round(&mut self, winner: Option<usize>, reason: &str) {
        (self.phase, self.phase_t) = (Phase::End, END);
        if let Some(w) = winner {
            let l = 1 - w;
            self.score[w] += 1;
            let loss = LOSS_MAX.min(LOSS_BASE + LOSS_STEP * self.loss_streak[l]);
            for p in &mut self.players {
                p.money = MAX_MONEY.min(p.money + if p.team == w { WIN_REWARD } else { loss });
            }
            self.loss_streak[l] += 1;
            self.loss_streak[w] = 0;
        }
        let [a, b] = self.score;
        let w = winner.map_or(-1, |w| w as i32);
        self.ev.push(format!("{{\"e\":\"end\",\"w\":{w},\"reason\":{},\"sc\":[{a},{b}]}}", quote(reason)));
        let who = winner.map_or("ничья".into(), |w| format!("победа {}", TEAM_NAMES[w]));
        self.log(&format!("раунд {}: {who} ({reason}), счёт {a}:{b}", self.round));
        if let Some(w) = winner.filter(|&w| self.score[w] >= WIN_ROUNDS) {
            (self.phase, self.phase_t) = (Phase::Over, OVER);
            self.ev.push(format!("{{\"e\":\"over\",\"w\":{w},\"sc\":[{a},{b}]}}"));
            self.log(&format!("матч окончен: победили {}", TEAM_NAMES[w]));
        }
        self.roster_dirty = true;
    }
    fn update_phase(&mut self) {
        if self.phase == Phase::Waiting {
            return;
        }
        self.phase_t -= DT;
        let done = self.phase_t <= 0.0;
        match self.phase {
            Phase::Freeze if done => {
                (self.phase, self.phase_t) = (Phase::Live, ROUND);
                self.ev.push("{\"e\":\"go\"}".into());
            }
            Phase::Live => match (self.count(0, |p| p.alive) > 0, self.count(1, |p| p.alive) > 0) {
                (false, false) => self.end_round(None, "всех убили"),
                (false, true) => self.end_round(Some(1), "налётчики уничтожены"),
                (true, false) => self.end_round(Some(0), "охрана уничтожена"),
                _ if done => self.end_round(Some(1), "время вышло"),
                _ => {}
            },
            Phase::End if done => self.start_round(),
            Phase::Over if done => self.start_match(),
            _ => {}
        }
    }

    // ---------- стрельба ----------
    fn fire(&mut self, i: usize, cmd: &Cmd, shot: Fire) {
        self.shots += 1;
        let p = &self.players[i];
        let (o, d, id, team) = (p.sim.body.eye(), shot.dir, p.sim.id, p.team);
        let wall = self.world.raycast(o, d, MAX_SHOT);
        let mut best = wall.map_or(MAX_SHOT, |h| h.t);
        let mut hit: Option<(usize, Zone)> = None;
        let now = self.now_ms();
        let rt = if p.is_bot || cmd.rt == 0.0 { now } else { cmd.rt.clamp(now - REWIND_MS, now) };
        for (j, q) in self.players.iter().enumerate() {
            if j == i || !q.alive || q.team == team {
                continue;
            }
            let (f, c) = q.pos_at(rt);
            let top = f[1] + if c { 1.2 } else { 1.8 };
            let hip = f[1] + if c { 0.45 } else { 0.85 };
            for (zone, r, lo, hi) in [(Zone::Head, 0.17, top - 0.34, top), (Zone::Body, 0.3, hip, top - 0.34), (Zone::Legs, 0.26, f[1], hip)] {
                if let Some(t) = ray_box(o, d, [f[0] - r, lo, f[2] - r], [f[0] + r, hi, f[2] + r], best) {
                    if t < best {
                        best = t;
                        hit = Some((j, zone));
                    }
                }
            }
        }
        let e: [f64; 3] = std::array::from_fn(|k| o[k] + d[k] * best);
        let mut ev = format!("{{\"e\":\"shot\",\"id\":{id},\"w\":{},\"o\":{},\"x\":{},\"hp\":{}", shot.wpn as u8, v2(o), v2(e), hit.is_some() as u8);
        if let (None, Some(h)) = (hit, wall) {
            let _ = write!(ev, ",\"n\":[{},{},{}]", h.n[0] + 0.0, h.n[1] + 0.0, h.n[2] + 0.0);
        }
        ev.push('}');
        self.ev.push(ev);
        for q in self.players.iter_mut().filter(|q| q.alive && q.team != team) {
            let at = q.pos();
            if let Some(b) = &mut q.bot {
                b.on_sound(at, o);
            }
        }
        if let Some((j, zone)) = hit {
            self.damage(j, i, shot.wpn, zone, best);
        }
    }

    fn damage(&mut self, victim: usize, attacker: usize, w: Wpn, zone: Zone, dist: f64) {
        let def = w.def();
        let (apos, aid) = (self.players[attacker].pos(), self.players[attacker].sim.id);
        let mul = match zone {
            Zone::Head => def.head,
            Zone::Body => 1.0,
            Zone::Legs => def.legs,
        };
        let mut dmg = def.dmg * mul * def.range.powf(dist / 10.0);
        let q = &mut self.players[victim];
        if q.armor > 0 && zone != Zone::Legs {
            let mut hp = dmg * def.pen;
            let mut ar = (dmg - hp) * 0.5;
            if ar > q.armor as f64 {
                hp += (ar - q.armor as f64) * 2.0;
                ar = q.armor as f64;
            }
            q.armor = round_half_up(q.armor as f64 - ar).max(0.0) as i32;
            dmg = hp;
        }
        let d = if q.god { 0 } else { round_half_up(dmg).max(1.0) as i32 };
        q.hp -= d;
        let hs = zone == Zone::Head;
        self.ev.push(format!("{{\"e\":\"hit\",\"v\":{},\"a\":{aid},\"d\":{d},\"z\":{},\"ax\":{},\"az\":{}}}", q.sim.id, hs as u8, r2(apos[0]), r2(apos[2])));
        if let Some(b) = &mut q.bot {
            b.on_hurt(apos);
        }
        if q.hp <= 0 {
            self.kill(victim, attacker, w, hs);
        }
    }
    fn kill(&mut self, victim: usize, attacker: usize, w: Wpn, hs: bool) {
        let q = &mut self.players[victim];
        (q.hp, q.alive, q.armor) = (0, false, 0);
        q.deaths += 1;
        q.sim.inv = Inventory::default();
        let (vid, vname, vteam) = (q.sim.id, q.name.clone(), q.team);
        let a = &mut self.players[attacker];
        if a.team != vteam {
            a.kills += 1;
            a.money = MAX_MONEY.min(a.money + w.def().reward);
        }
        let (aid, aname) = (a.sim.id, a.name.clone());
        self.ev.push(format!("{{\"e\":\"kill\",\"k\":{aid},\"v\":{vid},\"w\":{},\"hs\":{}}}", w as u8, hs as u8));
        if self.dev {
            self.log(&format!("  {aname} → {vname} ({}{})", w.def().id, if hs { ", в голову" } else { "" }));
        }
        self.roster_dirty = true;
    }

    // ---------- такт ----------
    pub fn tick(&mut self) {
        self.time += DT;
        self.tick_n += 1;
        self.update_phase();
        let frozen = matches!(self.phase, Phase::Freeze | Phase::Waiting);
        for i in 0..self.players.len() {
            self.players[i].sim.frozen = frozen;
            if self.players[i].is_bot {
                if self.phase != Phase::Waiting && self.players[i].alive {
                    if let Some(cmd) = self.with_bot(i, |b, g| b.think(g, i)) {
                        self.step(i, &cmd);
                    }
                }
                continue;
            }
            // Запас до 15 команд сглаживает рывки сети; 1,05 за такт прощает расхождение часов.
            let p = &mut self.players[i];
            p.credit = (p.credit + 1.05).min(15.0);
            for _ in 0..4 {
                let p = &mut self.players[i];
                if p.credit < 1.0 {
                    break;
                }
                let Some(cmd) = p.cmds.pop_front() else { break };
                p.credit -= 1.0;
                p.last_seq = cmd.seq;
                if p.alive {
                    self.step(i, &cmd);
                }
            }
        }
        let now = self.now_ms();
        for p in self.players.iter_mut().filter(|p| p.alive) {
            p.hist.push_back(Past { t: now, p: p.pos(), c: p.sim.body.c });
            if p.hist.len() > 40 {
                p.hist.pop_front();
            }
        }
        if self.tick_n % 2 == 0 {
            self.broadcast();
        }
        self.roster_t += DT;
        self.ping_t += DT;
        if self.ping_t > 1.0 {
            self.ping_t = 0.0;
            let msg = format!("{{\"t\":\"p\",\"s\":{}}}", self.epoch.elapsed().as_millis());
            self.players.iter().for_each(|p| p.send(&msg));
        }
        if self.roster_dirty || self.roster_t > 1.0 {
            self.send_roster();
        }
    }
    fn step(&mut self, i: usize, cmd: &Cmd) {
        if let Some(shot) = sim_cmd(&self.world, &mut self.players[i].sim, cmd) {
            self.fire(i, cmd, shot);
        }
    }

    fn send_roster(&mut self) {
        (self.roster_dirty, self.roster_t) = (false, 0.0);
        let l: Vec<String> = self.players.iter().map(|p| {
            format!("[{},{},{},{},{},{},{},{},{}]", p.sim.id, quote(&p.name), p.team, p.is_bot as u8, p.kills, p.deaths, p.ping, p.alive as u8, p.money)
        }).collect();
        let msg = format!("{{\"t\":\"r\",\"l\":[{}],\"tn\":[{},{}]}}", l.join(","), quote(TEAM_NAMES[0]), quote(TEAM_NAMES[1]));
        self.players.iter().for_each(|p| p.send(&msg));
    }

    fn broadcast(&mut self) {
        let ev = std::mem::take(&mut self.ev);
        if self.players.iter().all(|p| p.is_bot) {
            return;
        }
        let mut s = format!(
            "{{\"t\":\"s\",\"st\":{},\"ph\":\"{}\",\"pt\":{},\"rn\":{},\"sc\":[{},{}],\"pl\":[",
            self.now_ms(), self.phase.name(), (round_half_up(self.phase_t * 10.0) / 10.0).max(0.0), self.round, self.score[0], self.score[1]
        );
        for (n, p) in self.players.iter().enumerate() {
            let (b, inv) = (&p.sim.body, &p.sim.inv);
            let flags = p.alive as u8 | (b.c as u8) << 1 | (b.g as u8) << 2 | (inv.sc as u8) << 3 | ((inv.rl > 0.0) as u8) << 4;
            let _ = write!(
                s, "{}[{},{},{},{},{},{},{flags},{},{}]", if n > 0 { "," } else { "" },
                p.sim.id, r2(b.x), r3(b.y), r2(b.z), r3(b.yaw), r3(b.pitch), inv.wpn() as u8, p.team
            );
        }
        let _ = write!(s, "],\"ev\":[{}],\"me\":", ev.join(","));
        for (i, p) in self.players.iter().enumerate().filter(|(_, p)| !p.is_bot) {
            let b = &p.sim.body;
            let me = format!(
                "{{\"q\":{},\"b\":[{},{},{},{},{},{},{},{},{}],\"i\":{},\"hp\":{},\"ar\":{},\"m\":{},\"al\":{},\"fz\":{},\"bz\":{}}}}}",
                p.last_seq, b.x, b.y, b.z, b.vx, b.vy, b.vz, b.g as u8, b.c as u8, b.jh as u8, pack_inv(&p.sim.inv),
                p.hp, p.armor, p.money, p.alive as u8, p.sim.frozen as u8, self.can_buy(i) as u8
            );
            p.send(&format!("{s}{me}"));
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Zone {
    Head,
    Body,
    Legs,
}

fn v2(v: [f64; 3]) -> String {
    format!("[{},{},{}]", r2(v[0]), r2(v[1]), r2(v[2]))
}
fn pack_inv(inv: &Inventory) -> String {
    let am = |a: &Option<Ammo>| a.map_or("0".into(), |a| format!("[\"{}\",{},{}]", a.id.def().id, a.mag, a.res));
    let cur = if inv.cur == Slot::P { "p" } else { "s" };
    format!(
        "[\"{cur}\",{},{},{:.4},{:.4},{:.5},{},{},{}]",
        am(&inv.p), am(&inv.s), inv.cd, inv.rl, inv.sa, inv.sc as u8, inv.fh as u8, inv.ah as u8
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(seed: u64) -> (Game, i32, std::sync::mpsc::Receiver<Vec<u8>>) {
        let mut g = Game::new(Rng::new(seed), false, true);
        let (out, rx) = Out::sink();
        let id = g.join(out, "Тест", 0).unwrap();
        (g, id, rx)
    }

    /// Играет матчи ботами и собирает итоги: раунды, убийства, победы команд, причины концов раунда.
    fn play(seeds: std::ops::RangeInclusive<u64>) -> (i32, i32, [i32; 2]) {
        let (mut ends, mut kills, mut wins) = (0, 0, [0; 2]);
        for seed in seeds {
            let (mut g, _, rx) = game(seed * 7919);
            let mut last = g.phase;
            for _ in 0..60 * 60 * 35 {
                g.tick();
                rx.try_iter().for_each(drop);
                ends += (g.phase != last && matches!(g.phase, Phase::End | Phase::Over)) as i32;
                last = g.phase;
                for p in g.players.iter().filter(|p| p.alive) {
                    let b = &p.sim.body;
                    assert!(b.x.is_finite() && b.y > -1.0 && b.y < 12.0 && b.x.abs() < 37.0 && b.z.abs() < 49.0, "{} улетел: {b:?}", p.name);
                }
                if g.phase == Phase::Over {
                    break;
                }
            }
            assert_eq!(g.phase, Phase::Over, "матч не закончился");
            kills += g.players.iter().map(|p| p.kills).sum::<i32>();
            wins = [wins[0] + g.score[0], wins[1] + g.score[1]];
        }
        (ends, kills, wins)
    }

    #[test]
    fn bots_play_whole_matches() {
        let (ends, kills, _) = play(1..=2);
        assert!(kills > ends * 4, "боты почти не воюют: {kills} убийств за {ends} раундов");
    }
    /// Баланс сторон на большой выборке: cargo test --release balance -- --ignored --nocapture
    #[test]
    #[ignore]
    fn balance() {
        let t: Vec<_> = (0..8).map(|n| std::thread::spawn(move || play(n * 10 + 1..=n * 10 + 10))).collect();
        let (mut e, mut k, mut w) = (0, 0, [0; 2]);
        for (e1, k1, w1) in t.into_iter().map(|t| t.join().unwrap()) {
            (e, k, w) = (e + e1, k + k1, [w[0] + w1[0], w[1] + w1[1]]);
        }
        println!("раундов {e}, убийств на раунд {:.2}, налётчики выигрывают {:.0} %", k as f64 / e as f64, 100.0 * w[0] as f64 / (w[0] + w[1]) as f64);
    }

    #[test]
    fn garbage_from_client_is_harmless() {
        let (mut g, id, _rx) = game(5);
        for s in [
            "{}", "[]", "1", r#"{"t":"c"}"#, r#"{"t":"c","c":[1,[],[1,2],["a","b","c","d","e"],[1,-1,1e300,1e300,-1e300]]}"#,
            r#"{"t":"b","i":["x"]}"#, r#"{"t":"b","i":"pistol"}"#, r#"{"t":"team","team":77}"#, r#"{"t":"team","team":-5}"#, r#"{"t":"p","s":"x"}"#,
            r#"{"t":"dev","x":1e9,"god":1}"#,
        ] {
            g.on_message(id, &Json::parse(s).unwrap());
            g.tick();
        }
        for _ in 0..600 {
            g.tick();
        }
        let p = &g.players[g.idx(id).unwrap()];
        assert!(p.sim.body.x.abs() < 40.0 && !p.god && p.sim.body.yaw.is_finite());
    }

    #[test]
    fn extra_commands_do_not_speed_up() {
        let (mut g, id, rx) = game(9);
        while g.phase != Phase::Live {
            g.tick();
            rx.try_iter().for_each(drop);
        }
        let z0 = g.players[g.idx(id).unwrap()].sim.body.z;
        let mut seq = 0;
        // пять команд за такт вместо одной
        for _ in 0..60 {
            let c: Vec<String> = (0..5).map(|_| { seq += 1; format!("[{seq},1,3.14159,0,0]") }).collect();
            g.on_message(id, &Json::parse(&format!("{{\"t\":\"c\",\"c\":[{}]}}", c.join(","))).unwrap());
            g.tick();
            rx.try_iter().for_each(drop);
        }
        let run = (g.players[g.idx(id).unwrap()].sim.body.z - z0).abs();
        assert!(run < 5.2 * 1.35, "за секунду пробежал {run} м");
    }

    #[test]
    fn eleventh_human_is_refused() {
        let (mut g, _, _rx) = game(3);
        let mut keep = Vec::new();
        for n in 1..10 {
            let (o, r) = Out::sink();
            keep.push(r);
            assert!(g.join(o, &format!("Игрок{n}"), -1).is_some());
        }
        assert!(g.is_full() && g.players.len() == 10);
        assert!(g.join(Out::sink().0, "Лишний", 0).is_none());
    }
}
