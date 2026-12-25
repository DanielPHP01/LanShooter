//! Авторитетная логика матча: игроки, боты, раунды, экономика, попадания с откатом позиций.
//! Клиент присылает только нажатия и углы; где он стоит и сколько у него патронов, решает сервер.
use crate::bots::{Bot, BOT_NAMES};
use crate::rng::Rng;
use crate::room::{Host, Out};
use osobnyak_core::json::{quote, Json};
use osobnyak_core::map::{mansion, Map, Spawn};
use osobnyak_core::movement::{key, sim_cmd, Body, Cmd, Sim, DT};
use osobnyak_core::nav::Nav;
use osobnyak_core::weapons::*;
use osobnyak_core::world::{ray_box, World};
use osobnyak_core::{hypot2, hypot3, r2, r3, round_half_up};
use std::collections::VecDeque;
use std::fmt::Write;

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
/// После этого раунда команды меняются сторонами.
const HALF: i32 = 7;
/// Сколько тикает заряд, закладка и обезвреживание (с набором и без), с.
pub const FUSE: f64 = 38.0;
const PLANT: f64 = 3.0;
const DEFUSE: f64 = 8.0;
const DEFUSE_KIT: f64 = 4.0;
pub const DEFUSE_R: f64 = 1.9;
/// Сколько держится дым и какого он радиуса.
const SMOKE_T: f64 = 14.0;
const SMOKE_R: f64 = 2.7;
/// Коды в ленте убийств для того, что не оружие в руках.
const BY_FRAG: i32 = 6;
const BY_CHARGE: i32 = 7;
/// Дальность пули, м.
const MAX_SHOT: f64 = 160.0;
/// Насколько далеко в прошлое откатываем цели, мс.
const REWIND_MS: f64 = 350.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    /// Живых игроков нет.
    Waiting,
    /// Соперников нет: свободная стрельба с возрождением.
    Warm,
    Freeze,
    Live,
    /// Заряд заложен и тикает.
    Planted,
    End,
    Over,
}
impl Phase {
    fn name(self) -> &'static str {
        match self {
            Phase::Waiting => "waiting",
            Phase::Warm => "warm",
            Phase::Freeze => "freeze",
            Phase::Live => "live",
            Phase::Planted => "planted",
            Phase::End => "end",
            Phase::Over => "over",
        }
    }
}

type P3 = [f64; 3];

/// Где заряд налётчиков.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Charge {
    None,
    Carried(i32),
    Dropped(P3),
    Planted { p: P3, site: usize, left: f64 },
}
struct Nade {
    id: i32,
    smoke: bool,
    p: P3,
    v: P3,
    left: f64,
    owner: i32,
    team: usize,
}
struct Cloud {
    p: P3,
    left: f64,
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
    /// Кнопки последней исполненной команды.
    keys: u32,
    /// Доля закладки или обезвреживания от 0 до 1.
    pub using: f64,
    round_dmg: i32,
    respawn: f64,
    /// Когда можно снова писать в чат и бросать гранату (время матча).
    chat_at: f64,
    throw_at: f64,
}
impl Player {
    pub fn pos(&self) -> [f64; 3] {
        [self.sim.body.x, self.sim.body.y, self.sim.body.z]
    }
    fn send(&self, s: &str) {
        if let Some(o) = &self.out {
            (o.send)(s);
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
    pub time: f64,
    pub tick_n: u64,
    /// События для следующего снимка, готовыми кусками JSON.
    ev: Vec<String>,
    pub charge: Charge,
    /// Куда налётчики-боты несут заряд в этом раунде.
    pub plan: usize,
    /// Два маршрута этого раунда: идти группой безопаснее, чем пятью дорогами поодиночке.
    pub push: [usize; 2],
    /// Где охранник-бот только что заметил налётчика и когда: напарники слышат это по рации.
    pub call: Option<(P3, f64)>,
    nades: Vec<Nade>,
    clouds: Vec<Cloud>,
    /// Настройки ведущего: бойцов на сторону, есть ли боты и их сложность 0–2.
    size: usize,
    bots: bool,
    pub diff: usize,
    bot_name: usize,
    roster_dirty: bool,
    roster_t: f64,
    ping_t: f64,
    dev: bool,
    host: Host,
    pub shots: u64,
}

impl Game {
    pub fn new(rng: Rng, dev: bool, host: Host) -> Game {
        let map = mansion();
        let world = World::new(&map.boxes);
        let t0 = (host.now)();
        let seeds: Vec<Spawn> = map.spawns.iter().flatten().copied().collect();
        let nav = Nav::new(&world, &map.bounds, &seeds);
        let mut g = Game {
            map, world, nav, rng, players: Vec::new(), next_id: 1, phase: Phase::Waiting, phase_t: 0.0, round: 0, score: [0; 2],
            loss_streak: [0; 2], time: 0.0, tick_n: 0, ev: Vec::new(), charge: Charge::None, plan: 0, push: [0; 2], call: None,
            nades: vec![], clouds: vec![], size: TEAM_SIZE, bots: true, diff: 1, bot_name: 0, roster_dirty: true, roster_t: 0.0, ping_t: 0.0,
            dev, host, shots: 0,
        };
        g.log(&format!("навигация: {} узлов за {} мс", g.nav.nodes.len(), ((g.host.now)() - t0).round()));
        g.fit();
        g
    }

    pub fn log(&self, s: &str) {
        (self.host.log)(s);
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
            cmds: VecDeque::new(), credit: 0.0, last_queued: 0, last_seq: 0, hist: VecDeque::new(),
            god: false, keys: 0, using: 0.0, round_dmg: 0, respawn: 0.0, chat_at: 0.0, throw_at: 0.0,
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

    /// Подгоняет число ботов под настройки и решает, идёт ли матч: нужны обе стороны и хотя бы один живой игрок.
    fn fit(&mut self) {
        for team in 0..2 {
            let want = if self.bots { self.size.saturating_sub(self.humans(team)) } else { 0 };
            while self.count(team, |p| p.is_bot) > want {
                self.remove_bot(team);
            }
            while self.count(team, |p| p.is_bot) < want {
                let i = self.add_bot(team);
                self.enter(i);
            }
        }
        let side = |t: usize| self.players.iter().any(|p| p.team == t);
        if self.players.iter().all(|p| p.is_bot) {
            if self.phase != Phase::Waiting {
                self.log("игроков нет — ожидание");
            }
            self.phase = Phase::Waiting;
            self.clear_field();
        } else if !(side(0) && side(1)) {
            if self.phase != Phase::Warm {
                self.phase = Phase::Warm;
                self.clear_field();
                for i in 0..self.players.len() {
                    self.enter(i);
                }
            }
        } else if matches!(self.phase, Phase::Waiting | Phase::Warm) {
            self.start_match();
        }
        self.roster_dirty = true;
    }
    fn clear_field(&mut self) {
        self.charge = Charge::None;
        self.nades.clear();
        self.clouds.clear();
    }
    /// Ставит вошедшего на базу, если раунд ещё не начался.
    fn enter(&mut self, i: usize) {
        if matches!(self.phase, Phase::Freeze | Phase::Warm) && !self.players[i].alive {
            let s = self.free_spawn(self.players[i].team);
            self.spawn(i, s);
            self.with_bot(i, |b, g| b.buy(g, i));
        }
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
        (p.keys, p.using) = (0, 0.0);
        if self.phase == Phase::Warm {
            p.money = MAX_MONEY;
        }
        let inv = &mut p.sim.inv;
        (inv.cd, inv.rl, inv.sc, inv.sa, inv.punch, inv.streak) = (0.0, 0.0, false, 0.0, [0.0; 2], 0.0);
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
        let money = if self.count(team, |_| true) >= self.size { self.remove_bot(team) } else { None };
        let i = self.new_player(name.clone(), team, Some(out));
        self.players[i].money = money.unwrap_or(START_MONEY).max(START_MONEY);
        let id = self.players[i].sim.id;
        self.players[i].send(&format!("{{\"t\":\"w\",\"id\":{id},\"team\":{team}}}"));
        self.fit();
        let i = self.idx(id)?;
        self.enter(i);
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
        let p = self.players.remove(i);
        self.drop_charge(p.sim.id, p.pos());
        Some(p.money)
    }

    pub fn leave(&mut self, id: i32) {
        let Some(i) = self.idx(id) else { return };
        let p = self.players.remove(i);
        self.log(&format!("- {}", p.name));
        self.say(&format!("{} вышел", p.name));
        self.drop_charge(id, p.pos());
        self.fit();
    }

    fn change_team(&mut self, id: i32, team: i32) {
        let (Some(i), Ok(team)) = (self.idx(id), usize::try_from(team)) else { return };
        let old = self.players[i].team;
        if team > 1 || team == old || self.humans(team) >= TEAM_SIZE {
            return;
        }
        let pos = self.players[i].pos();
        self.drop_charge(id, pos);
        let p = &mut self.players[i];
        p.deaths += (p.alive && matches!(self.phase, Phase::Live | Phase::Planted)) as i32;
        (p.alive, p.team, p.sim.inv, p.armor) = (false, team, Inventory::default(), 0);
        let name = p.name.clone();
        self.fit();
        if let Some(i) = self.idx(id) {
            self.enter(i);
        }
        self.say(&format!("{name} перешёл в команду «{}»", TEAM_NAMES[team]));
    }

    /// Ведущий: тот, кто играет на самом сервере, иначе вошедший раньше всех.
    fn admin(&self) -> i32 {
        let humans = || self.players.iter().filter(|p| !p.is_bot);
        let local = humans().find(|p| p.out.as_ref().is_some_and(|o| o.ip.parse::<std::net::IpAddr>().is_ok_and(|a| a.is_loopback())));
        local.or(humans().next()).map_or(0, |p| p.sim.id)
    }
    /// То же до входа самого первого игрока: иначе боты вышли бы на раунд и тут же пропали.
    pub fn prefer_first(&mut self, m: &Json) {
        if self.players.iter().all(|p| p.is_bot) {
            if let Some(b) = m.get("bots").opt_num() {
                self.bots = b != 0.0;
            }
        }
    }
    /// Ведущий выбрал в меню игру с ботами или без них. Остальных вошедших об этом не спрашиваем.
    pub fn prefer(&mut self, id: i32, m: &Json) {
        if self.admin() == id && m.get("bots").opt_num().is_some_and(|b| (b != 0.0) != self.bots) {
            self.host_settings(m);
        }
    }
    fn host_settings(&mut self, m: &Json) {
        if let Some(b) = m.get("bots").opt_num() {
            self.bots = b != 0.0;
            self.fit();
        }
        if let Some(n) = m.get("size").opt_num() {
            self.size = n.clamp(0.0, TEAM_SIZE as f64) as usize;
            self.fit();
        }
        if let Some(d) = m.get("diff").opt_num() {
            self.diff = d.clamp(0.0, 2.0) as usize;
        }
        if m.get("restart").truthy() && !matches!(self.phase, Phase::Waiting | Phase::Warm) {
            self.say("Ведущий начал матч заново");
            self.start_match();
        }
        self.roster_dirty = true;
    }

    pub fn on_message(&mut self, id: i32, m: &Json) {
        let Some(i) = self.idx(id) else { return };
        let ms = (self.host.now)().floor();
        let admin = self.admin() == id;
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
            "host" if admin => self.host_settings(m),
            "say" => {
                let text: String = m.get("m").str().chars().filter(|c| !c.is_control()).take(120).collect();
                if self.time >= p.chat_at && !text.trim().is_empty() {
                    p.chat_at = self.time + 0.7;
                    self.ev.push(format!("{{\"e\":\"say\",\"id\":{id},\"m\":{}}}", quote(text.trim())));
                }
            }
            "dev" if self.dev && p.alive => {
                // только для проверок (--dev): поставить игрока в точку, сделать неуязвимым
                if let Some(x) = m.get("x").opt_num() {
                    let yaw = p.sim.body.yaw;
                    p.sim.body = Body::new(x, m.get("y").num(), m.get("z").num(), yaw);
                }
                p.god = m.get("god").truthy();
                if m.get("charge").truthy() {
                    self.charge = Charge::Carried(id);
                }
                if m.get("skip").truthy() {
                    self.phase_t = 0.0;
                }
                if let Some(w) = Wpn::from_id(m.get("w").str()) {
                    if w == Wpn::Pistol { p.sim.inv.cur = Slot::S } else if w == Wpn::Poker { p.sim.inv.cur = Slot::K } else { p.sim.inv.give_primary(w) }
                }
                if m.get("rich").truthy() {
                    p.money = MAX_MONEY;
                    p.sim.inv.frag = MAX_FRAG;
                    p.sim.inv.smoke = MAX_SMOKE;
                }
            }
            _ => {}
        }
    }

    // ---------- покупки ----------
    pub fn can_buy(&self, i: usize) -> bool {
        let p = &self.players[i];
        let elapsed = match self.phase {
            Phase::Warm => return p.alive,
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
            ("frag", _) if p.money >= FRAG_PRICE && inv.frag < MAX_FRAG => {
                p.money -= FRAG_PRICE;
                inv.frag += 1;
            }
            ("smoke", _) if p.money >= SMOKE_PRICE && inv.smoke < MAX_SMOKE => {
                p.money -= SMOKE_PRICE;
                inv.smoke += 1;
            }
            ("kit", _) if p.team == 1 && p.money >= KIT_PRICE && !inv.kit => {
                p.money -= KIT_PRICE;
                inv.kit = true;
            }
            (_, Some(w)) if w.def().price > 0 => {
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
        let swap = self.round == HALF + 1;
        if swap {
            // стороны закреплены за номерами команд, поэтому меняются сами игроки и счёт
            for p in &mut self.players {
                (p.team, p.money, p.alive) = (1 - p.team, START_MONEY, false);
            }
            self.score.swap(0, 1);
            self.loss_streak = [0; 2];
            self.log("смена сторон");
        }
        (self.phase, self.phase_t) = (Phase::Freeze, FREEZE);
        self.clear_field();
        self.plan = self.rng.below(2);
        self.call = None;
        // посты прошлого раунда никого больше не держат
        self.players.iter_mut().filter_map(|p| p.bot.as_mut()).for_each(|b| b.hold = None);
        self.push = [0; 2].map(|_| self.rng.below(self.map.routes.len()));
        for team in 0..2 {
            let mut spots = self.map.spawns[team].clone();
            self.rng.shuffle(&mut spots);
            let list: Vec<usize> = (0..self.players.len()).filter(|&i| self.players[i].team == team).collect();
            for (n, i) in list.into_iter().enumerate() {
                let p = &mut self.players[i];
                p.round_dmg = 0;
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
        let raiders: Vec<i32> = self.players.iter().filter(|p| p.team == 0).map(|p| p.sim.id).collect();
        if !raiders.is_empty() {
            self.charge = Charge::Carried(raiders[self.rng.below(raiders.len())]);
        }
        self.ev.push(format!("{{\"e\":\"round\",\"n\":{},\"swap\":{}}}", self.round, swap as u8));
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
        let best = self.players.iter().filter(|p| Some(p.team) == winner && p.round_dmg > 0).max_by_key(|p| p.round_dmg);
        let mvp = best.map_or(String::new(), |p| format!(",\"mvp\":{},\"md\":{}", quote(&p.name), p.round_dmg));
        self.ev.push(format!("{{\"e\":\"end\",\"w\":{w},\"reason\":{},\"sc\":[{a},{b}]{mvp}}}", quote(reason)));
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
        match self.phase {
            Phase::Waiting => return,
            Phase::Warm => {
                for i in 0..self.players.len() {
                    if !self.players[i].alive && self.time > self.players[i].respawn {
                        self.enter(i);
                    }
                }
                return;
            }
            _ => {}
        }
        self.phase_t -= DT;
        let done = self.phase_t <= 0.0;
        let alive = [0, 1].map(|t| self.count(t, |p| p.alive) > 0);
        match self.phase {
            Phase::Freeze if done => {
                (self.phase, self.phase_t) = (Phase::Live, ROUND);
                self.ev.push("{\"e\":\"go\"}".into());
            }
            Phase::Live => match alive {
                [false, false] => self.end_round(None, "никого не осталось"),
                [false, true] => self.end_round(Some(1), "налётчики уничтожены"),
                [true, false] => self.end_round(Some(0), "охрана уничтожена"),
                _ if done => self.end_round(Some(1), "время вышло"),
                _ => {}
            },
            // после закладки налётчикам уже не обязательно выживать
            Phase::Planted if !alive[1] => self.end_round(Some(0), "охрана уничтожена"),
            Phase::End if done => self.start_round(),
            Phase::Over if done => self.start_match(),
            _ => {}
        }
    }

    // ---------- заряд ----------
    fn drop_charge(&mut self, id: i32, at: P3) {
        if self.charge == Charge::Carried(id) {
            let y = self.world.floor_at(at[0], at[2], at[1] + 0.5);
            self.charge = Charge::Dropped([at[0], if y.is_finite() { y } else { at[1] }, at[2]]);
        }
    }
    /// Может ли игрок сейчас закладывать или обезвреживать, и сколько это займёт.
    fn use_time(&self, i: usize) -> Option<f64> {
        let p = &self.players[i];
        if !p.alive || !p.sim.body.g || p.sim.body.speed() > 1.2 {
            return None;
        }
        match self.charge {
            Charge::Carried(id) if self.phase == Phase::Live && id == p.sim.id => self.map.site_at(p.pos()).map(|_| PLANT),
            Charge::Planted { p: c, .. } if self.phase == Phase::Planted && p.team == 1 => {
                let a = p.pos();
                let near = hypot3(a[0] - c[0], a[1] - c[1], a[2] - c[2]) < DEFUSE_R;
                near.then_some(if p.sim.inv.kit { DEFUSE_KIT } else { DEFUSE })
            }
            _ => None,
        }
    }
    fn update_charge(&mut self) {
        if let Charge::Dropped(c) = self.charge {
            let near = |p: &&Player| p.alive && p.team == 0 && hypot3(p.pos()[0] - c[0], p.pos()[1] - c[1], p.pos()[2] - c[2]) < 1.5;
            if let Some(p) = self.players.iter().find(near) {
                self.charge = Charge::Carried(p.sim.id);
                self.ev.push(format!("{{\"e\":\"took\",\"id\":{}}}", p.sim.id));
            }
        }
        for i in 0..self.players.len() {
            let time = self.use_time(i).filter(|_| self.players[i].keys & key::USE != 0);
            let p = &mut self.players[i];
            let Some(time) = time else {
                p.using = 0.0;
                continue;
            };
            let begin = p.using == 0.0;
            p.using += DT / time;
            if p.using < 1.0 {
                if begin {
                    // возню с зарядом слышно вблизи
                    let (team, at) = (p.team, p.pos());
                    self.ev.push(format!("{{\"e\":\"use\",\"p\":{}}}", v2(at)));
                    for q in self.players.iter_mut().filter(|q| q.alive && q.team != team && hypot3(q.pos()[0] - at[0], q.pos()[1] - at[1], q.pos()[2] - at[2]) < 16.0) {
                        let me = q.pos();
                        if let Some(b) = &mut q.bot {
                            b.on_sound(&mut self.rng, me, [at[0], at[1] + 1.0, at[2]]);
                        }
                    }
                }
                continue;
            }
            p.using = 0.0;
            p.money = MAX_MONEY.min(p.money + 300);
            let (id, at) = (p.sim.id, p.pos());
            if let Charge::Carried(_) = self.charge {
                let site = self.map.site_at(at).unwrap_or(0);
                self.charge = Charge::Planted { p: at, site, left: FUSE };
                (self.phase, self.phase_t) = (Phase::Planted, FUSE);
                self.ev.push(format!("{{\"e\":\"plant\",\"id\":{id},\"s\":{site},\"p\":{}}}", v2(at)));
                self.log(&format!("заряд заложен {}", self.map.sites[site].at));
            } else {
                self.charge = Charge::None;
                self.ev.push(format!("{{\"e\":\"defuse\",\"id\":{id}}}"));
                self.end_round(Some(1), "заряд обезврежен");
            }
        }
        if let Charge::Planted { p, left, .. } = &mut self.charge {
            *left -= DT;
            if *left <= 0.0 {
                let at = [p[0], p[1] + 0.3, p[2]];
                self.charge = Charge::None;
                if self.phase == Phase::Planted {
                    self.end_round(Some(0), "заряд взорван");
                }
                self.blast(at, 22.0, 240.0, None, BY_CHARGE);
            }
        }
    }

    // ---------- гранаты и дым ----------
    fn throw(&mut self, i: usize, smoke: bool) {
        let p = &mut self.players[i];
        let inv = &mut p.sim.inv;
        let n = if smoke { &mut inv.smoke } else { &mut inv.frag };
        if *n <= 0 || p.sim.frozen || self.time < p.throw_at {
            return;
        }
        *n -= 1;
        p.throw_at = self.time + 0.8;
        let b = &p.sim.body;
        let d = aim_dir(b.yaw, b.pitch);
        let v = [d[0] * 15.0 + b.vx * 0.5, d[1] * 15.0 + 2.2, d[2] * 15.0 + b.vz * 0.5];
        let (owner, team, eye) = (p.sim.id, p.team, b.eye());
        let id = self.next_id;
        self.next_id += 1;
        self.nades.push(Nade { id, smoke, p: eye, v, left: if smoke { 1.6 } else { 1.8 }, owner, team });
        self.ev.push(format!("{{\"e\":\"throw\",\"id\":{owner}}}"));
    }
    fn update_nades(&mut self) {
        /// Полуразмер гранаты: на столько не долетает до стены.
        const R: f64 = 0.08;
        for n in &mut self.nades {
            n.left -= DT;
            n.v[1] -= 14.0 * DT;
            let mut part = 1.0;
            for _ in 0..3 {
                let len = hypot3(n.v[0], n.v[1], n.v[2]) * DT * part;
                if len < 1e-6 {
                    break;
                }
                let d = n.v.map(|v| v * DT * part / len);
                let hit = self.world.raycast(n.p, d, len + R);
                let go = hit.map_or(len, |h| (h.t - R).max(0.0));
                for k in 0..3 {
                    n.p[k] += d[k] * go;
                }
                let Some(h) = hit else { break };
                let into = (0..3).map(|k| n.v[k] * h.n[k]).sum::<f64>();
                for k in 0..3 {
                    n.v[k] = (n.v[k] - 1.42 * into * h.n[k]) * 0.8;
                }
                if h.n[1] > 0.5 && n.v[1].abs() < 0.7 {
                    n.v[1] = 0.0;
                }
                part *= 1.0 - (go / len).min(1.0);
            }
        }
        self.clouds.iter_mut().for_each(|c| c.left -= DT);
        self.clouds.retain(|c| c.left > 0.0);
        while let Some(i) = self.nades.iter().position(|n| n.left <= 0.0) {
            let n = self.nades.remove(i);
            if n.smoke {
                self.clouds.push(Cloud { p: n.p, left: SMOKE_T });
                self.ev.push(format!("{{\"e\":\"puff\",\"p\":{}}}", v2(n.p)));
            } else {
                self.blast(n.p, 7.0, 120.0, Some((n.owner, n.team)), BY_FRAG);
            }
        }
    }
    /// Взрыв. От своей гранаты команда не страдает, но сам бросивший — да.
    fn blast(&mut self, c: P3, r: f64, dmg: f64, from: Option<(i32, usize)>, code: i32) {
        self.ev.push(format!("{{\"e\":\"boom\",\"p\":{},\"r\":{r}}}", v2(c)));
        for j in 0..self.players.len() {
            let q = &self.players[j];
            if !q.alive || from.is_some_and(|(id, team)| q.team == team && q.sim.id != id) {
                continue;
            }
            let b = q.pos();
            let l = hypot3(b[0] - c[0], b[1] + 0.9 - c[1], b[2] - c[2]);
            // за стеной не достаёт; заряд сносит и через стены, но слабее
            let open = [0.3, 1.0, 1.6].iter().any(|h| self.world.visible([c[0], c[1] + 0.15, c[2]], [b[0], b[1] + h, b[2]]));
            let k = if open { 1.0 } else if code == BY_CHARGE { 0.6 } else { 0.0 };
            if l < r && k > 0.0 {
                self.hurt(j, from.map(|f| f.0), dmg * (1.0 - l / r) * k, 0.0, 0.6, code, false, c);
            }
        }
    }
    /// Закрывает ли дым отрезок a–b.
    pub fn smoked(&self, a: P3, b: P3) -> bool {
        self.clouds.iter().filter(|c| c.left < SMOKE_T - 0.6 && c.left > 1.0).any(|c| {
            let m = [c.p[0], c.p[1] + 1.2, c.p[2]];
            let d: P3 = std::array::from_fn(|k| b[k] - a[k]);
            let l2 = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).max(1e-9);
            let t = ((0..3).map(|k| (m[k] - a[k]) * d[k]).sum::<f64>() / l2).clamp(0.0, 1.0);
            hypot3(a[0] + d[0] * t - m[0], a[1] + d[1] * t - m[1], a[2] + d[2] * t - m[2]) < SMOKE_R
        })
    }

    // ---------- стрельба ----------
    fn fire(&mut self, i: usize, cmd: &Cmd, shot: Fire) {
        self.shots += 1;
        let def = shot.wpn.def();
        let melee = def.reach > 0.0;
        let p = &self.players[i];
        let (o, id, team) = (p.sim.body.eye(), p.sim.id, p.team);
        let now = self.now_ms();
        let rt = if p.is_bot || cmd.rt == 0.0 { now } else { cmd.rt.clamp(now - REWIND_MS, now) };
        // где стояли враги в тот момент, который стрелок видел на экране
        let targets: Vec<(usize, P3, bool)> = self.players.iter().enumerate().filter(|(j, q)| *j != i && q.alive && q.team != team).map(|(j, q)| {
            let (f, c) = q.pos_at(rt);
            (j, f, c)
        }).collect();
        // урон по каждому задетому: в корпус и голову, в ноги, была ли голова
        let mut got: Vec<(usize, f64, f64, bool)> = Vec::new();
        let mut ends = String::new();
        for d in &shot.dirs {
            let d = *d;
            let max = if melee { def.reach } else { MAX_SHOT };
            let wall = self.world.raycast(o, d, max);
            let mut best = wall.map_or(max, |h| h.t);
            let mut hit: Option<(usize, Zone)> = None;
            for &(j, f, c) in &targets {
                let top = f[1] + if c { 1.2 } else { 1.8 };
                let hip = f[1] + if c { 0.45 } else { 0.85 };
                // кочергой попасть легче, чем пулей
                let fat = if melee { 0.2 } else { 0.0 };
                for (zone, r, lo, hi) in [(Zone::Head, 0.17, top - 0.34, top), (Zone::Body, 0.3, hip, top - 0.34), (Zone::Legs, 0.26, f[1], hip)] {
                    let r = r + fat;
                    if let Some(t) = ray_box(o, d, [f[0] - r, lo, f[2] - r], [f[0] + r, hi, f[2] + r], best) {
                        if t < best {
                            best = t;
                            hit = Some((j, zone));
                        }
                    }
                }
            }
            let e = v2(std::array::from_fn(|k| o[k] + d[k] * best));
            let _ = match (hit, wall) {
                (None, Some(h)) => write!(ends, ",[{},{},{},{}]", &e[1..e.len() - 1], h.n[0] + 0.0, h.n[1] + 0.0, h.n[2] + 0.0),
                _ => write!(ends, ",{e}"),
            };
            if let Some((j, zone)) = hit {
                let mut dmg = def.dmg * def.range.powf(best / 10.0);
                dmg *= match zone {
                    Zone::Head => def.head,
                    Zone::Body => 1.0,
                    Zone::Legs => def.legs,
                };
                let yaw = self.players[j].sim.body.yaw;
                if melee && -yaw.sin() * d[0] - yaw.cos() * d[2] > 0.5 {
                    dmg *= 2.4; // в спину
                }
                let n = got.iter().position(|g| g.0 == j).unwrap_or_else(|| {
                    got.push((j, 0.0, 0.0, false));
                    got.len() - 1
                });
                let g = &mut got[n];
                if zone == Zone::Legs { g.2 += dmg } else { g.1 += dmg }
                g.3 |= zone == Zone::Head;
            }
        }
        self.ev.push(format!("{{\"e\":\"shot\",\"id\":{id},\"w\":{},\"o\":{},\"x\":[{}]}}", shot.wpn as u8, v2(o), &ends[1..]));
        if !melee {
            for q in self.players.iter_mut().filter(|q| q.alive && q.team != team) {
                let at = q.pos();
                if let Some(b) = &mut q.bot {
                    b.on_sound(&mut self.rng, at, o);
                }
            }
        }
        let from = self.players[i].pos();
        for (j, body, legs, head) in got {
            self.hurt(j, Some(id), body, legs, def.pen, shot.wpn as i32, head, from);
        }
    }

    /// Урон игроку. body — в защищённые бронёй места, bare — мимо неё; pen — какая доля проходит сквозь броню.
    #[allow(clippy::too_many_arguments)]
    fn hurt(&mut self, victim: usize, by: Option<i32>, body: f64, bare: f64, pen: f64, code: i32, head: bool, from: P3) {
        let q = &mut self.players[victim];
        let mut dmg = body;
        if q.armor > 0 {
            let mut hp = body * pen;
            let mut ar = (body - hp) * 0.5;
            if ar > q.armor as f64 {
                hp += (ar - q.armor as f64) * 2.0;
                ar = q.armor as f64;
            }
            q.armor = round_half_up(q.armor as f64 - ar).max(0.0) as i32;
            dmg = hp;
        }
        // попадание сбивает с шага
        q.sim.body.vx *= 0.55;
        q.sim.body.vz *= 0.55;
        let d = if q.god { 0 } else { round_half_up(dmg + bare).max(1.0) as i32 };
        let taken = d.min(q.hp);
        q.hp -= d;
        let (vid, dead) = (q.sim.id, q.hp <= 0);
        let aid = by.unwrap_or(0);
        self.ev.push(format!("{{\"e\":\"hit\",\"v\":{vid},\"a\":{aid},\"d\":{d},\"z\":{},\"ax\":{},\"az\":{}}}", head as u8, r2(from[0]), r2(from[2])));
        let me = q.pos();
        if let Some(b) = &mut q.bot {
            b.on_hurt(&mut self.rng, me, from);
        }
        if let Some(a) = by.filter(|&a| a != vid).and_then(|a| self.idx(a)) {
            self.players[a].round_dmg += taken;
        }
        if dead {
            self.kill(victim, by, code, head);
        }
    }
    fn kill(&mut self, victim: usize, by: Option<i32>, code: i32, hs: bool) {
        let q = &mut self.players[victim];
        (q.hp, q.alive, q.armor, q.using) = (0, false, 0, 0.0);
        q.deaths += 1;
        q.respawn = self.time + 2.0;
        q.sim.inv = Inventory::default();
        let (vid, vname, vteam, at) = (q.sim.id, q.name.clone(), q.team, q.pos());
        self.drop_charge(vid, at);
        let killer = by.and_then(|a| self.idx(a)).filter(|&a| self.players[a].team != vteam);
        if let Some(a) = killer {
            let a = &mut self.players[a];
            a.kills += 1;
            a.money = MAX_MONEY.min(a.money + Wpn::from_code(code).map_or(300, |w| w.def().reward));
        }
        self.ev.push(format!("{{\"e\":\"kill\",\"k\":{},\"v\":{vid},\"w\":{code},\"hs\":{}}}", by.unwrap_or(0), hs as u8));
        if self.dev {
            let name = killer.map_or("—".to_string(), |a| self.players[a].name.clone());
            self.log(&format!("  {name} → {vname} (код {code}{})", if hs { ", в голову" } else { "" }));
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
        self.update_nades();
        self.update_charge();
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
            let msg = format!("{{\"t\":\"p\",\"s\":{}}}", (self.host.now)().floor());
            self.players.iter().for_each(|p| p.send(&msg));
        }
        if self.roster_dirty || self.roster_t > 1.0 {
            self.send_roster();
        }
    }
    fn step(&mut self, i: usize, cmd: &Cmd) {
        let p = &mut self.players[i];
        let pressed = cmd.k & !p.keys;
        p.keys = cmd.k;
        for (bit, smoke) in [(key::FRAG, false), (key::SMOKE, true)] {
            if pressed & bit != 0 {
                self.throw(i, smoke);
            }
        }
        if let Some(shot) = sim_cmd(&self.world, &mut self.players[i].sim, cmd) {
            self.fire(i, cmd, shot);
        }
    }

    fn send_roster(&mut self) {
        (self.roster_dirty, self.roster_t) = (false, 0.0);
        let l: Vec<String> = self.players.iter().map(|p| {
            format!("[{},{},{},{},{},{},{},{},{}]", p.sim.id, quote(&p.name), p.team, p.is_bot as u8, p.kills, p.deaths, p.ping, p.alive as u8, p.money)
        }).collect();
        let msg = format!("{{\"t\":\"r\",\"l\":[{}],\"tn\":[{},{}],\"ad\":{},\"size\":{},\"diff\":{},\"bots\":{}}}",
            l.join(","), quote(TEAM_NAMES[0]), quote(TEAM_NAMES[1]), self.admin(), self.size, self.diff, self.bots as u8);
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
            let flags = p.alive as u8 | (b.c as u8) << 1 | (b.g as u8) << 2 | (inv.sc as u8) << 3 | ((inv.rl > 0.0) as u8) << 4
                | ((p.using > 0.0) as u8) << 5 | ((self.charge == Charge::Carried(p.sim.id)) as u8) << 6;
            let _ = write!(
                s, "{}[{},{},{},{},{},{},{flags},{},{}]", if n > 0 { "," } else { "" },
                p.sim.id, r2(b.x), r3(b.y), r2(b.z), r3(b.yaw), r3(b.pitch), inv.wpn() as u8, p.team
            );
        }
        // заряд: [где он, у кого, x, y, z, место, сколько осталось]
        let (state, who, at, site, left) = match self.charge {
            Charge::None => (0, 0, [0.0; 3], 0, 0.0),
            Charge::Carried(id) => (1, id, [0.0; 3], 0, 0.0),
            Charge::Dropped(p) => (2, 0, p, 0, 0.0),
            Charge::Planted { p, site, left } => (3, 0, p, site, left),
        };
        let nades: Vec<String> = self.nades.iter().map(|n| format!("[{},{},{},{},{}]", n.id, n.smoke as u8, r2(n.p[0]), r2(n.p[1]), r2(n.p[2]))).collect();
        let clouds: Vec<String> = self.clouds.iter().map(|c| format!("[{},{},{},{}]", r2(c.p[0]), r2(c.p[1]), r2(c.p[2]), r2(c.left))).collect();
        let _ = write!(
            s, "],\"ch\":[{state},{who},{},{},{},{site},{}],\"nd\":[{}],\"sm\":[{}],\"ev\":[{}],\"me\":", r2(at[0]), r2(at[1]), r2(at[2]), r2(left),
            nades.join(","), clouds.join(","), ev.join(",")
        );
        for (i, p) in self.players.iter().enumerate().filter(|(_, p)| !p.is_bot) {
            let b = &p.sim.body;
            let me = format!(
                "{{\"q\":{},\"b\":[{},{},{},{},{},{},{},{},{},{}],\"i\":{},\"hp\":{},\"ar\":{},\"m\":{},\"al\":{},\"fz\":{},\"bz\":{},\"u\":{},\"cu\":{}}}}}",
                p.last_seq, b.x, b.y, b.z, b.vx, b.vy, b.vz, b.g as u8, b.c as u8, b.jh as u8, b.tired, pack_inv(&p.sim.inv),
                p.hp, p.armor, p.money, p.alive as u8, p.sim.frozen as u8, self.can_buy(i) as u8, r3(p.using),
                self.use_time(i).is_some() as u8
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
    let cur = match inv.cur {
        Slot::P => "p",
        Slot::S => "s",
        Slot::K => "k",
    };
    format!(
        "[\"{cur}\",{},{},{:.4},{:.4},{:.5},{},{},{},{},{},{},{:.4},{:.4},{:.3},{}]",
        am(&inv.p), am(&inv.s), inv.cd, inv.rl, inv.sa, inv.sc as u8, inv.fh as u8, inv.ah as u8, inv.frag, inv.smoke, inv.kit as u8,
        inv.punch[0], inv.punch[1], inv.streak, inv.right as u8
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    fn sink() -> (Out, std::sync::mpsc::Receiver<String>) {
        let (tx, rx) = std::sync::mpsc::channel();
        (Out { send: Box::new(move |s| drop(tx.send(s.into()))), ip: "тест".into() }, rx)
    }
    fn game(seed: u64) -> (Game, i32, std::sync::mpsc::Receiver<String>) {
        let mut g = Game::new(Rng::new(seed), false, Host { log: |_| {}, now: || 0.0 });
        let (out, rx) = sink();
        let id = g.join(out, "Тест", 0).unwrap();
        (g, id, rx)
    }

    /// Играет матчи ботами и считает, чем кончались раунды; последняя строка — всего убийств.
    fn play(seeds: std::ops::Range<u64>, diff: usize) -> std::collections::BTreeMap<String, i32> {
        let mut n = std::collections::BTreeMap::new();
        for seed in seeds {
            let (mut g, id, rx) = game(seed * 7919);
            g.diff = diff;
            // место живого игрока занимает бот, чтобы никто не стоял столбом
            let me = g.idx(id).unwrap();
            let mut brain = Bot::new(&mut g.rng);
            brain.on_spawn(&mut g, me);
            g.players[me].bot = Some(Box::new(brain));
            for _ in 0..60 * 60 * 40 {
                g.tick();
                if let Some(me) = g.idx(id).filter(|&i| g.players[i].alive && g.phase != Phase::Freeze) {
                    if let Some(cmd) = g.with_bot(me, |b, g| b.think(g, me)) {
                        g.step(me, &cmd);
                    }
                }
                for m in rx.try_iter() {
                    if let Some(r) = m.split("\"reason\":\"").nth(1).and_then(|r| r.split('"').next()) {
                        *n.entry(r.to_string()).or_insert(0) += 1;
                    }
                    *n.entry("убийств".into()).or_insert(0) += m.matches("\"e\":\"kill\"").count() as i32;
                }
                for p in g.players.iter().filter(|p| p.alive) {
                    let b = &p.sim.body;
                    assert!(b.x.is_finite() && b.y > -1.0 && b.y < 12.0 && b.x.abs() < 37.0 && b.z.abs() < 49.0, "{} улетел: {b:?}", p.name);
                }
                if g.phase == Phase::Over {
                    break;
                }
            }
            assert_eq!(g.phase, Phase::Over, "матч не закончился");
        }
        n
    }

    #[test]
    fn bots_play_whole_matches() {
        let n = play(1..3, 1);
        let kills = n["убийств"];
        let rounds: i32 = n.values().sum::<i32>() - kills;
        assert!(rounds >= 16 && kills > rounds * 4, "боты почти не воюют: {n:?}");
        assert!(["заряд взорван", "заряд обезврежен"].iter().any(|r| n.contains_key(*r)), "боты не трогают заряд: {n:?}");
    }
    /// Баланс сторон на большой выборке: cargo test --release balance -- --ignored --nocapture
    #[test]
    #[ignore]
    fn balance() {
        for diff in 0..3 {
            balance_of(diff);
        }
    }
    fn balance_of(diff: usize) {
        let t: Vec<_> = (0..8).map(|k| std::thread::spawn(move || play(k * 8 + 1..k * 8 + 9, diff))).collect();
        let mut n = std::collections::BTreeMap::new();
        for (k, v) in t.into_iter().flat_map(|t| t.join().unwrap()) {
            *n.entry(k).or_insert(0) += v;
        }
        let kills = n["убийств"];
        let rounds: i32 = n.values().sum::<i32>() - kills;
        let raid: i32 = ["заряд взорван", "охрана уничтожена"].iter().filter_map(|r| n.get(*r)).sum();
        println!("сложность {diff}: раундов {rounds}, убийств на раунд {:.2}, налётчики выигрывают {} %, {n:?}", kills as f64 / rounds as f64, 100 * raid / rounds);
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
        assert!(run < osobnyak_core::movement::RUN_SPEED * 1.35, "за секунду пробежал {run} м");
    }

    /// Прокручивает время до нужной фазы.
    fn until(g: &mut Game, rx: &std::sync::mpsc::Receiver<String>, phase: Phase) {
        for _ in 0..60 * 300 {
            if g.phase == phase {
                return;
            }
            g.tick();
            rx.try_iter().for_each(drop);
        }
        panic!("фаза {phase:?} не наступила, сейчас {:?}", g.phase);
    }
    /// Живой игрок против пустой охраны с одним безоружным соперником в дальнем углу.
    fn duel(seed: u64) -> (Game, [i32; 2], [std::sync::mpsc::Receiver<String>; 2]) {
        let (mut g, a, ra) = game(seed);
        let (o, rb) = sink();
        let b = g.join(o, "Сторож", 1).unwrap();
        g.size = 1;
        g.fit();
        g.start_match();
        while g.phase != Phase::Live {
            g.tick();
            ra.try_iter().chain(rb.try_iter()).for_each(drop);
        }
        (g, [a, b], [ra, rb])
    }
    fn put(g: &mut Game, id: i32, p: P3, keys: u32) {
        let i = g.idx(id).unwrap();
        let q = &mut g.players[i];
        q.sim.body = Body::new(p[0], p[1], p[2], 0.0);
        let seq = q.last_queued + 1;
        g.on_message(id, &Json::parse(&format!("{{\"t\":\"c\",\"c\":[[{seq},{keys},0,0,0]]}}")).unwrap());
    }

    /// Бот против мишени: стоит, бегает поперёк или выглядывает на полсекунды раз в две.
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Dummy {
        Stand,
        Strafe,
        Peek,
    }
    /// Среднее время до первого попадания и до убийства (не больше 12 с) и доля попаданий.
    fn range_test(diff: usize, dist: f64, kind: Dummy, post: bool) -> [f64; 3] {
        const N: u64 = 24;
        let (mut first, mut dead, mut shots, mut hits) = (0.0, 0.0, 0, 0);
        for seed in 0..N {
            let (mut g, [a, b], _rx) = duel(100 + seed);
            (g.diff, g.phase_t) = (diff, 100.0);
            let (i, j) = (g.idx(a).unwrap(), g.idx(b).unwrap());
            let mut brain = Bot::new(&mut g.rng);
            brain.on_spawn(&mut g, j);
            if post {
                // стрелок стоит на своём посту и смотрит туда, откуда выйдет враг
                let h = brain.hold.unwrap();
                (g.map.holds[h].p, g.map.holds[h].look) = ([-29.0, 0.0, -45.0], [-29.0, 0.0, -45.0 + dist]);
            }
            g.players[j].bot = Some(Box::new(brain));
            g.players[j].sim.inv.give_primary(Wpn::Rifle);
            let (mut hit_t, mut kill_t, mut hp) = (12.0, 12.0, 100);
            for n in 0..720 {
                let t = n as f64 * DT;
                // мишень и стрелок стоят в переулке, прямая видимость сквозь ворота
                let x = match kind {
                    Dummy::Stand => -29.0,
                    Dummy::Strafe => -29.0 + (t * 4.5 / 1.4 * 1.57).sin() * 1.4,
                    Dummy::Peek => -28.5,
                };
                // спрятавшийся стоит за домом
                let hidden = kind == Dummy::Peek && t % 2.0 >= 0.5;
                let old = g.players[i].sim.body.x;
                g.players[i].sim.body = Body { vx: (x - old) / DT, c: false, ..Body::new(x, 0.0, if hidden { 35.0 } else { -45.0 + dist }, 0.0) };
                (g.players[i].hp, g.players[i].armor) = (100, 0);
                let q = &mut g.players[j].sim;
                (q.body.x, q.body.y, q.body.z, q.body.vx, q.body.vz) = (-29.0, 0.0, -45.0, 0.0, 0.0);
                if n == 0 {
                    g.with_bot(j, |b, _| b.face(PI));
                }
                g.phase = Phase::Live;
                g.tick_n += 1;
                g.players[i].hist.clear();
                let cmd = g.with_bot(j, |b, g| b.think(g, j)).unwrap();
                if cmd.k & key::FIRE != 0 {
                    let sees = Bot::sight(&g, g.players[j].sim.body.eye(), &g.players[i].sim.body);
                    assert!(sees[0].or(sees[1]).is_some(), "стреляет сквозь стену: сложность {diff}, {dist} м, {kind:?}, такт {n}");
                }
                let was = g.shots;
                g.step(j, &cmd);
                g.nades.clear();
                shots += g.shots - was;
                let d = 100 - g.players[i].hp;
                if d > 0 {
                    hits += 1;
                    hp -= d;
                    hit_t = t.min(hit_t);
                    if hp <= 0 {
                        kill_t = t;
                        break;
                    }
                }
                g.players[i].alive = true;
            }
            first += hit_t / N as f64;
            dead += kill_t / N as f64;
        }
        [first, dead, 100.0 * hits as f64 / (shots as f64).max(1.0)]
    }
    #[test]
    fn bots_are_fair() {
        println!("сложность, метры, мишень: первое попадание, убийство, точность");
        let cases: Vec<(Dummy, f64)> = [Dummy::Stand, Dummy::Strafe, Dummy::Peek].into_iter().flat_map(|k| [10.0, 20.0, 35.0].map(|d| (k, d))).collect();
        let all: Vec<Vec<[f64; 3]>> = std::thread::scope(|s| {
            let t: Vec<_> = cases.iter().map(|&(kind, dist)| s.spawn(move || (0..3).map(|d| range_test(d, dist, kind, false)).collect())).collect();
            t.into_iter().map(|t| t.join().unwrap()).collect()
        });
        for (&(kind, dist), r) in cases.iter().zip(&all) {
            for (d, r) in r.iter().enumerate() {
                println!("{d} {dist:>4} {kind:?}: {:.2} с, {:.2} с, {:.0} %", r[0], r[1], r[2]);
            }
            assert!(r[0][1] >= r[1][1] && r[1][1] >= r[2][1], "сложность перепутана");
            assert!(kind == Dummy::Peek || r[2][1] < 6.0, "сильный бот не попадает: {:?}", r[2]);
            assert!(r[0][0] > 1.0 && r[1][0] > 0.6 && r[2][0] > 0.35, "реагирует быстрее человека");
            if kind == Dummy::Peek {
                assert!(r[0][1] > 6.0, "лёгкий бот успевает убить выглянувшего");
            }
        }
    }

    /// Охранник на посту встречает врага быстрее, но лёгкий и тут оставляет время ответить.
    #[test]
    fn guards_on_post_are_fair() {
        let cases: Vec<(Dummy, f64)> = [Dummy::Stand, Dummy::Strafe, Dummy::Peek].into_iter().flat_map(|k| [10.0, 20.0].map(|d| (k, d))).collect();
        std::thread::scope(|s| {
            for &(kind, dist) in &cases {
                s.spawn(move || {
                    for d in 0..3 {
                        let r = range_test(d, dist, kind, true);
                        println!("пост {d} {dist:>4} {kind:?}: {:.2} с, {:.2} с, {:.0} %", r[0], r[1], r[2]);
                        assert!(r[0] > [1.0, 0.45, 0.35][d], "на посту реагирует быстрее человека");
                        assert!(r[1] > [2.0, 0.9, 0.6][d], "на посту убивает раньше, чем успеешь ответить");
                    }
                });
            }
        });
    }

    #[test]
    fn plant_defuse_and_blast() {
        let (mut g, [a, b], _rx) = duel(11);
        g.charge = Charge::Carried(a);
        let (spot, far) = ([-10.0, 0.0, 15.0], [0.0, 0.0, 35.0]);
        put(&mut g, b, far, 0);
        // вне места заложить нельзя
        put(&mut g, a, [0.0, 0.0, -30.0], key::USE);
        (0..240).for_each(|_| g.tick());
        assert_eq!(g.charge, Charge::Carried(a));
        put(&mut g, a, spot, key::USE);
        (0..170).for_each(|_| g.tick());
        assert_eq!(g.phase, Phase::Live, "закладка заняла меньше трёх секунд");
        (0..15).for_each(|_| g.tick());
        assert!(g.phase == Phase::Planted && matches!(g.charge, Charge::Planted { site: 1, .. }));
        // охрана обезвреживает за восемь секунд
        put(&mut g, a, [0.0, 0.0, -42.0], 0);
        put(&mut g, b, [spot[0] + 1.0, 0.0, spot[2]], key::USE);
        (0..475).for_each(|_| g.tick());
        assert_eq!(g.phase, Phase::Planted);
        (0..10).for_each(|_| g.tick());
        assert!(g.phase == Phase::End && g.score == [0, 1] && g.charge == Charge::None);

        // второй раунд: никто не мешает, заряд взрывается и убивает того, кто рядом
        while g.phase != Phase::Live {
            g.tick();
        }
        g.charge = Charge::Carried(a);
        put(&mut g, b, far, 0);
        put(&mut g, a, spot, key::USE);
        (0..185).for_each(|_| g.tick());
        assert_eq!(g.phase, Phase::Planted);
        (0..60 * 39).for_each(|_| g.tick());
        assert!(g.phase == Phase::End && g.score == [1, 1]);
        assert!(!g.players[g.idx(a).unwrap()].alive, "стоял на заряде и выжил");
        assert!(g.players[g.idx(b).unwrap()].alive, "взрыв достал через полкарты");
    }

    #[test]
    fn dropped_charge_is_picked_up() {
        let (mut g, [a, b], _rx) = duel(12);
        g.charge = Charge::Carried(a);
        put(&mut g, a, [0.0, 0.0, -30.0], 0);
        g.tick();
        let i = g.idx(a).unwrap();
        g.kill(i, Some(b), 0, false);
        assert!(matches!(g.charge, Charge::Dropped(p) if p[2] < -29.0 && p[1].abs() < 0.1), "{:?}", g.charge);
        g.players[i].alive = true;
        g.phase = Phase::Live;
        g.tick();
        assert_eq!(g.charge, Charge::Carried(a));
    }

    #[test]
    fn grenades_and_smoke() {
        let (mut g, [a, b], _rx) = duel(13);
        put(&mut g, a, [0.0, 0.0, -32.0], 0);
        g.tick();
        let (i, j) = (g.idx(a).unwrap(), g.idx(b).unwrap());
        g.players[i].sim.inv.frag = 1;
        g.players[i].sim.inv.smoke = 1;
        // дым закрывает обзор и рассеивается
        put(&mut g, a, [0.0, 0.0, -32.0], key::SMOKE);
        (0..160).for_each(|_| g.tick());
        assert_eq!((g.clouds.len(), g.players[i].sim.inv.smoke), (1, 0));
        let c = g.clouds[0].p;
        assert!(c[1] >= 0.0 && c[1] < 1.0, "шашка не на земле: {c:?}");
        assert!(g.smoked([c[0] - 6.0, 1.6, c[2]], [c[0] + 6.0, 1.6, c[2]]) && !g.smoked([c[0] - 6.0, 1.6, c[2] + 9.0], [c[0] + 6.0, 1.6, c[2] + 9.0]));
        (0..60 * 15).for_each(|_| g.tick());
        assert!(g.clouds.is_empty());
        // граната ранит врага рядом, но не того, кто за стеной
        g.phase = Phase::Live;
        g.phase_t = 60.0;
        for (at, hurt) in [([3.0, 0.0, -30.0], true), ([3.0, 0.0, -37.5], false)] {
            put(&mut g, b, at, 0);
            g.players[j].hp = 100;
            g.players[j].armor = 0;
            g.tick();
            g.blast([5.0, 0.1, -31.0], 7.0, 120.0, Some((a, 0)), BY_FRAG);
            assert_eq!(g.players[j].hp < 100, hurt, "{at:?}: {}", g.players[j].hp);
        }
    }

    #[test]
    fn sides_swap_and_host_settings() {
        let (mut g, id, rx) = game(21);
        until(&mut g, &rx, Phase::Live);
        (g.round, g.score) = (HALF, [5, 2]);
        g.end_round(Some(0), "проверка");
        until(&mut g, &rx, Phase::Freeze);
        assert_eq!((g.score, g.players[g.idx(id).unwrap()].team), ([2, 6], 1));
        assert_eq!([0, 1].map(|t| g.count(t, |_| true)), [5, 5]);
        // без ботов соперника нет: разминка с возрождением, потом матч заново
        g.on_message(id, &Json::parse(r#"{"t":"host","size":0,"diff":9}"#).unwrap());
        assert_eq!((g.phase, g.players.len(), g.diff), (Phase::Warm, 1, 2));
        let i = g.idx(id).unwrap();
        g.kill(i, None, BY_CHARGE, false);
        (0..130).for_each(|_| g.tick());
        assert!(g.players[i].alive);
        g.on_message(id, &Json::parse(r#"{"t":"host","size":3}"#).unwrap());
        assert_eq!((g.phase, g.players.len(), g.round), (Phase::Freeze, 6, 1));
        // то же переключателем: число бойцов при этом не теряется
        g.on_message(id, &Json::parse(r#"{"t":"host","bots":0}"#).unwrap());
        assert_eq!((g.phase, g.players.len(), g.size), (Phase::Warm, 1, 3));
        g.on_message(id, &Json::parse(r#"{"t":"host","bots":1}"#).unwrap());
        assert_eq!((g.phase, g.players.len(), g.round), (Phase::Freeze, 6, 1));
        g.leave(id);
        assert_eq!((g.phase, g.players.len()), (Phase::Waiting, 6));
    }

    #[test]
    fn humans_play_without_bots() {
        let (mut g, a, _rx) = game(5);
        let off = Json::parse(r#"{"bots":0}"#).unwrap();
        g.prefer(a, &off);
        assert_eq!((g.phase, g.players.len()), (Phase::Warm, 1));
        // второй живой игрок попадает к соперникам, и начинается настоящий матч один на один
        let (o, _rb) = sink();
        let b = g.join(o, "Второй", -1).unwrap();
        assert_eq!((g.phase, g.players.len()), (Phase::Freeze, 2));
        assert_ne!(g.players[0].team, g.players[1].team);
        // выбор не ведущего ничего не меняет
        g.prefer(b, &Json::parse(r#"{"bots":1}"#).unwrap());
        assert_eq!(g.players.len(), 2);
        // раунд играется до конца: закладывать есть кому, и убитый соперник означает победу
        (0..60 * 6).for_each(|_| g.tick());
        assert_eq!(g.phase, Phase::Live);
        assert!(matches!(g.charge, Charge::Carried(_)));
        let i = g.idx(b).unwrap();
        g.kill(i, None, BY_FRAG, false);
        (0..60).for_each(|_| g.tick());
        assert_eq!((g.phase, g.score.iter().sum::<i32>()), (Phase::End, 1));
        g.leave(b);
        assert_eq!((g.phase, g.players.len()), (Phase::Warm, 1));
    }

    #[test]
    fn eleventh_human_is_refused() {
        let (mut g, _, _rx) = game(3);
        let mut keep = Vec::new();
        for n in 1..10 {
            let (o, r) = sink();
            keep.push(r);
            assert!(g.join(o, &format!("Игрок{n}"), -1).is_some());
        }
        assert!(g.is_full() && g.players.len() == 10);
        assert!(g.join(sink().0, "Лишний", 0).is_none());
    }
}
