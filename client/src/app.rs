//! Клиент целиком: сеть, предсказание своего движения, сглаживание чужих игроков, ввод и сборка кадра.
use crate::actor::{Actor, Kit, Seen, ViewModel};
use crate::audio::Sfx;
use crate::fx::Fx;
use crate::gfx::{Gfx, Sprites};
use crate::hud::{buy_list, esc, Hud, Row, View};
use crate::m4::Camera;
use crate::models::Models;
use crate::sys::*;
use osobnyak_core::json::{quote, Json};
use osobnyak_core::map::{mansion, Map};
use osobnyak_core::mapgeom::{bake_colors, build_geometry, read_bake, Lighter, CELL};
use osobnyak_core::movement::{key, sim_cmd, Body, Cmd, Sim, DT};
use osobnyak_core::weapons::{current_spread, Ammo, Fire, Inventory, Slot, Wpn};
use osobnyak_core::world::World;
use osobnyak_core::{hypot2, hypot3, round_half_up};
use std::collections::VecDeque;
use std::f64::consts::{PI, TAU};
use std::fmt::Write;

type P3 = [f64; 3];
/// Чужих игроков показываем с этой задержкой, мс: между двумя снимками, без рывков.
const INTERP: f64 = 100.0;
const FOV: f64 = 72.0;
const FOV_SCOPE: f64 = 20.0;

struct Settings {
    name: String,
    team: i32,
    quality: String,
    sens: f64,
    vol: f64,
}
impl Settings {
    fn scale(&self) -> f64 {
        match self.quality.as_str() {
            "low" => 0.5,
            "med" => 0.75,
            _ => 1.0,
        }
    }
    fn save(&self) {
        save(&format!(
            "{{\"name\":{},\"team\":{},\"quality\":{},\"sens\":{},\"vol\":{}}}",
            quote(&self.name), self.team, quote(&self.quality), self.sens, self.vol
        ));
    }
}

#[derive(Clone, Copy)]
struct Snap1 {
    id: i32,
    p: P3,
    yaw: f64,
    pitch: f64,
    flags: i32,
    wpn: i32,
    team: usize,
}
struct Snap {
    t: f64,
    pl: Vec<Snap1>,
}

pub struct App {
    map: Map,
    world: World,
    light: Lighter,
    kit: Kit,
    gfx: Gfx,
    fx: Fx,
    sfx: Sfx,
    hud: Hud,
    vm: ViewModel,
    sprites: Sprites,
    set: Settings,
    test: bool,
    size: (f64, f64),
    scale: f64,

    // состояние с сервера
    pub playing: bool,
    my_id: i32,
    team: usize,
    me: Sim,
    alive: bool,
    hp: i32,
    armor: i32,
    money: i32,
    can_buy: bool,
    phase: String,
    phase_t: f64,
    phase_at: f64,
    round: i32,
    score: [i32; 2],
    roster: Vec<Row>,
    team_names: [String; 2],
    snaps: VecDeque<Snap>,
    /// Время сервера минус местное, мс.
    offset: Option<f64>,

    // предсказание
    pending: Vec<Cmd>,
    seq: i32,
    acc: f64,
    prev: P3,
    smooth: P3,
    eye: f64,

    // ввод
    yaw: f64,
    pitch: f64,
    keys: Vec<String>,
    mouse: [bool; 3],
    impulse: u32,
    locked: bool,
    debug_keys: u32,
    mouse_d: [f64; 2],

    // кадр
    seen: Vec<Seen>,
    actors: Vec<Actor>,
    spec: i32,
    last: f64,
    light_t: f64,
    my_light: f64,
    step_t: f64,
    was_reload: bool,
    click_t: f64,
    fps: (f64, u32),
    load_ms: f64,
    verts: usize,
}

/// Файлы, которые мост загружает до старта.
#[derive(Default)]
pub struct Files {
    pub bake: Vec<u8>,
    pub actors: Vec<u8>,
    pub weapons: Vec<u8>,
}

fn wrap(a: f64) -> f64 {
    let a = a % TAU;
    if a > PI { a - TAU } else if a < -PI { a + TAU } else { a }
}

impl App {
    pub fn new(files: Files, cfg: &Json) -> App {
        let t0 = now();
        let map = mansion();
        let world = World::new(&map.boxes);
        let geom = build_geometry(&map, &world, CELL);
        // свет считает сервер; если его файл не подошёл, считаем сами — дольше, но играть можно
        let colors = read_bake(&map, &geom, &files.bake).unwrap_or_else(|| bake_colors(&map, &world, &geom, 1));
        let mut models = Models::default();
        for (name, f) in [("actors", &files.actors), ("weapons", &files.weapons)] {
            if models.load_glb(f).is_none() {
                log(&format!("{name}.glb не читается"));
            }
        }
        let gfx = Gfx::new(&map, &geom, &colors, &models);
        let (params, saved) = (cfg.get("params"), cfg.get("saved"));
        let text = |j: &Json, or: &str| if j.str().is_empty() { or.to_string() } else { j.str().to_string() };
        let name = text(params.get("name"), &text(saved.get("name"), &format!("Игрок{}", rnd(100.0, 999.0) as i32)));
        let set = Settings {
            name,
            team: params.get("team").str().parse().ok().or(saved.get("team").opt_num().map(|t| t as i32)).unwrap_or(-1),
            quality: text(saved.get("quality"), "auto"),
            sens: saved.get("sens").opt_num().unwrap_or(1.0).clamp(0.2, 4.0),
            vol: saved.get("vol").opt_num().unwrap_or(0.6).clamp(0.0, 1.0),
        };
        let light = Lighter::new(&map);
        let mut app = App {
            kit: Kit::new(&models), gfx, light, world, map, fx: Fx::default(), sfx: Sfx::default(), hud: Hud::default(), vm: ViewModel::default(),
            sprites: Sprites::default(), scale: set.scale(), set, test: !matches!(params.get("test"), Json::Null), size: (1.0, 1.0), playing: false, my_id: 0, team: 0,
            me: Sim { id: 0, body: Body::new(0.0, 0.0, -42.0, PI), inv: Inventory::default(), frozen: true }, alive: false, hp: 100, armor: 0,
            money: 800, can_buy: false, phase: "waiting".into(), phase_t: 0.0, phase_at: 0.0, round: 0, score: [0; 2], roster: vec![],
            team_names: ["Налётчики".into(), "Охрана".into()], snaps: VecDeque::new(), offset: None, pending: vec![], seq: 0, acc: 0.0,
            prev: [0.0; 3], smooth: [0.0; 3], eye: 1.62, yaw: PI, pitch: 0.0, keys: vec![], mouse: [false; 3], impulse: 0, locked: false,
            debug_keys: 0, mouse_d: [0.0; 2], seen: vec![], actors: vec![], spec: 0, last: now(), light_t: 0.0, my_light: 1.0, step_t: 0.0,
            was_reload: false, click_t: 0.0, fps: (0.0, 0), load_ms: 0.0, verts: geom.verts,
        };
        app.load_ms = now() - t0;
        app.menu(cfg.get("info"));
        if !matches!(params.get("auto"), Json::Null) {
            app.play();
        }
        app
    }

    // ---------- меню и настройки ----------
    fn menu(&mut self, info: &Json) {
        ui_value("inName", &self.set.name);
        for id in ["inQuality", "inQuality2"] {
            ui_value(id, &self.set.quality);
        }
        ui_value("inSens", &self.set.sens.to_string());
        ui_value("inVol", &self.set.vol.to_string());
        self.show_settings();
        let urls: Vec<&str> = info.get("urls").arr().iter().map(|u| u.str()).collect();
        if !urls.is_empty() {
            let list: String = urls.iter().map(|u| format!("<b>{}</b>", esc(u))).collect();
            ui_html("lan", &format!("Друзьям в той же сети открыть в браузере: {list}"));
        }
    }
    fn show_settings(&mut self) {
        for (id, t) in [("team0", 0), ("teamA", -1), ("team1", 1)] {
            self.hud.class(id, "sel", self.set.team == t);
        }
        self.hud.text("sensVal", &format!("{:.2}", self.set.sens));
    }
    /// Кнопки и поля страницы: «команда:значение» или «поле=значение».
    pub fn ui(&mut self, ev: &str) {
        if let Some((k, v)) = ev.split_once('=') {
            match k {
                "name" => self.set.name = v.trim().chars().take(16).collect(),
                "quality" => {
                    self.set.quality = v.into();
                    self.scale = self.set.scale();
                    ui_value("inQuality", v);
                    ui_value("inQuality2", v);
                }
                "sens" => self.set.sens = v.parse().unwrap_or(1.0f64).clamp(0.2, 4.0),
                "vol" => {
                    self.set.vol = v.parse().unwrap_or(0.6f64).clamp(0.0, 1.0);
                    au_volume(self.set.vol);
                }
                _ => {}
            }
            self.show_settings();
            self.set.save();
            return;
        }
        let (cmd, arg) = ev.split_once(':').unwrap_or((ev, ""));
        match cmd {
            "team" => {
                self.set.team = arg.parse().unwrap_or(-1);
                self.show_settings();
            }
            "play" => self.play(),
            "resume" => self.lock(),
            "join" => {
                net_send(&format!("{{\"t\":\"team\",\"team\":{}}}", if arg == "0" { 0 } else { 1 }));
                self.lock();
            }
            "buy" => self.buy(arg),
            "canvas" if self.playing && !self.locked => self.lock(),
            _ => {}
        }
    }
    fn play(&mut self) {
        self.set.save();
        au_init(self.set.vol);
        self.hud.text("menuMsg", "Подключение…");
        net_connect();
        self.lock();
    }
    fn lock(&mut self) {
        if self.test {
            self.hud.class("pause", "hidden", true);
        }
        mouse_lock(true);
    }
    pub fn lock_changed(&mut self, on: bool) {
        self.locked = on;
        if self.playing {
            self.hud.class("pause", "hidden", on || self.test);
        }
        if !on {
            self.release();
        }
    }
    pub fn release(&mut self) {
        self.keys.clear();
        self.mouse = [false; 3];
    }
    fn active(&self) -> bool {
        self.playing && (self.locked || self.test)
    }

    // ---------- ввод ----------
    /// true — клавиша наша, браузеру её не отдавать.
    pub fn key(&mut self, code: &str, down: bool, repeat: bool) -> bool {
        if !down {
            self.keys.retain(|k| k != code);
            return false;
        }
        if !self.playing || (!self.active() && code != "Tab") {
            return false;
        }
        if !repeat {
            match code {
                "KeyB" => self.toggle_buy(),
                "Digit1" | "Digit2" | "Digit3" | "Digit4" | "Digit5" if self.hud.buy_open => {
                    let n = code.as_bytes()[5] - b'1';
                    if let Some(i) = buy_list().get(n as usize) {
                        self.buy(i.id);
                    }
                }
                "Digit1" => self.impulse |= key::W1,
                "Digit2" => self.impulse |= key::W2,
                "KeyQ" => self.switch(),
                _ => {}
            }
            if !self.keys.iter().any(|k| k == code) {
                self.keys.push(code.into());
            }
        }
        bit(code) != 0 || matches!(code, "Tab" | "KeyB" | "KeyQ" | "Digit1" | "Digit2" | "Digit3" | "Digit4" | "Digit5")
    }
    fn switch(&mut self) {
        self.impulse |= if self.me.inv.cur == Slot::P { key::W2 } else { key::W1 };
    }
    pub fn wheel(&mut self) {
        if self.active() {
            self.switch();
        }
    }
    pub fn mouse_move(&mut self, dx: f64, dy: f64) {
        // некоторые браузеры при захвате мыши присылают один огромный скачок
        if !self.active() || dx.abs() > 400.0 || dy.abs() > 400.0 {
            return;
        }
        let k = 0.0022 * self.set.sens * if self.me.inv.sc { 0.3 } else { 1.0 };
        self.yaw -= dx * k;
        self.pitch = (self.pitch - dy * k).clamp(-1.5, 1.5);
        self.mouse_d[0] += dx;
        self.mouse_d[1] += dy;
    }
    pub fn mouse_button(&mut self, b: usize, down: bool) {
        if b > 2 || (down && !self.active()) {
            return;
        }
        self.mouse[b] = down;
        if down && b == 0 && !self.alive {
            self.next_spec();
        }
    }
    fn toggle_buy(&mut self) {
        if !self.hud.buy_open && !(self.can_buy && self.alive) {
            self.hud.note("Покупать можно только в начале раунда на своей базе");
            return;
        }
        let on = !self.hud.buy_open;
        self.hud.toggle_buy(on, self.money);
    }
    fn buy(&mut self, item: &str) {
        net_send(&format!("{{\"t\":\"b\",\"i\":{}}}", quote(item)));
        self.sfx.buy();
    }
    fn bits(&mut self) -> u32 {
        let mut k = self.keys.iter().fold(self.debug_keys, |a, c| a | bit(c));
        if self.mouse[0] {
            k |= key::FIRE;
        }
        if self.mouse[2] {
            k |= key::ALT;
        }
        k | std::mem::take(&mut self.impulse)
    }

    // ---------- сеть ----------
    pub fn net_open(&mut self) {
        net_send(&format!("{{\"t\":\"join\",\"name\":{},\"team\":{}}}", quote(&self.set.name), self.set.team));
    }
    pub fn net_close(&mut self) {
        self.playing = false;
        self.offset = None;
        self.snaps.clear();
        self.pending.clear();
        self.release();
        self.hud.toggle_buy(false, 0);
        self.hud.class("hud", "hidden", true);
        self.hud.class("pause", "hidden", true);
        self.hud.class("menu", "hidden", false);
        self.hud.text("menuMsg", "Соединение с сервером потеряно.");
        mouse_lock(false);
    }
    pub fn net_message(&mut self, m: &Json) {
        match m.get("t").str() {
            "s" => self.on_snapshot(m),
            "p" => net_send(&format!("{{\"t\":\"p\",\"s\":{}}}", m.get("s").num())),
            "r" => self.on_roster(m),
            "w" => {
                self.my_id = m.get("id").int();
                self.me.id = self.my_id;
                self.team = (m.get("team").int() == 1) as usize;
                (self.playing, self.alive, self.seq) = (true, false, 0);
                self.pending.clear();
                self.hud.class("menu", "hidden", true);
                self.hud.class("hud", "hidden", false);
                self.hud.text("menuMsg", "");
                let goal = ["Задача: уничтожить охрану особняка", "Задача: удержать особняк до конца раунда"][self.team];
                self.hud.center(&format!("Вы за команду «{}»<small>{goal}</small>", esc(&self.team_names[self.team])), 4.0);
            }
            "full" => self.hud.text("menuMsg", "Сервер заполнен: 10 живых игроков уже в игре."),
            _ => {}
        }
    }
    fn on_roster(&mut self, m: &Json) {
        self.roster = m.get("l").arr().iter().map(|a| Row {
            id: a.at(0).int(), name: a.at(1).str().into(), team: (a.at(2).int() == 1) as usize, bot: a.at(3).truthy(), kills: a.at(4).int(),
            deaths: a.at(5).int(), ping: a.at(6).int(), alive: a.at(7).truthy(), money: a.at(8).int(),
        }).collect();
        for i in 0..2 {
            if let n @ 1.. = m.get("tn").at(i).str().len() {
                self.team_names[i] = m.get("tn").at(i).str()[..n].into();
            }
        }
        if let Some(r) = self.roster.iter().find(|r| r.id == self.my_id) {
            self.team = r.team;
        }
    }

    fn on_snapshot(&mut self, s: &Json) {
        let t = now();
        let off = s.get("st").num() - t;
        // быстро подстраиваемся к лучшей задержке, медленно отпускаем
        self.offset = Some(match self.offset {
            Some(o) if (off - o).abs() < 1500.0 => o + (off - o) * if off > o { 0.2 } else { 0.03 },
            _ => off,
        });
        let pl = s.get("pl").arr().iter().map(|a| {
            let n = |i: usize| a.at(i).num();
            Snap1 { id: a.at(0).int(), p: [n(1), n(2), n(3)], yaw: n(4), pitch: n(5), flags: a.at(6).int(), wpn: a.at(7).int(), team: (a.at(8).int() == 1) as usize }
        }).collect();
        self.snaps.push_back(Snap { t: s.get("st").num(), pl });
        if self.snaps.len() > 40 {
            self.snaps.pop_front();
        }
        self.phase = s.get("ph").str().into();
        (self.phase_t, self.phase_at, self.round) = (s.get("pt").num(), t, s.get("rn").int());
        self.score = [s.get("sc").at(0).int(), s.get("sc").at(1).int()];
        for e in s.get("ev").arr() {
            self.on_event(e);
        }
        self.reconcile(s.get("me"));
    }

    /// Сервер прав: берём его состояние и заново проигрываем команды, которых он ещё не видел.
    fn reconcile(&mut self, m: &Json) {
        let was = self.alive;
        self.alive = m.get("al").truthy();
        (self.hp, self.armor, self.money) = (m.get("hp").int(), m.get("ar").int(), m.get("m").int());
        self.can_buy = m.get("bz").truthy();
        self.me.frozen = m.get("fz").truthy();
        let old = [self.me.body.x, self.me.body.y, self.me.body.z];
        let v = m.get("b");
        let n = |i: usize| v.at(i).num();
        let (yaw, pitch) = (self.me.body.yaw, self.me.body.pitch);
        self.me.body = Body {
            x: n(0), y: n(1), z: n(2), vx: n(3), vy: n(4), vz: n(5), g: n(6) != 0.0, c: n(7) != 0.0, jh: n(8) != 0.0, yaw, pitch,
        };
        self.me.inv = unpack_inv(m.get("i"));
        let q = m.get("q").int();
        self.pending.retain(|c| c.seq > q);
        if !self.alive {
            self.pending.clear();
            return;
        }
        for c in &self.pending {
            sim_cmd(&self.world, &mut self.me, c);
        }
        let b = &self.me.body;
        let new = [b.x, b.y, b.z];
        let e: P3 = std::array::from_fn(|k| old[k] - new[k]);
        if !was {
            // появились: смотрим от своей базы вглубь карты
            let r = self.map.spawns[self.team].iter().min_by(|a, c| hypot2(a.x - b.x, a.z - b.z).total_cmp(&hypot2(c.x - b.x, c.z - b.z)));
            (self.yaw, self.pitch) = (r.map_or(0.0, |s| s.yaw), 0.0);
            (self.prev, self.smooth, self.spec) = (new, [0.0; 3], 0);
        } else if hypot3(e[0], e[1], e[2]) < 2.0 {
            for k in 0..3 {
                self.smooth[k] += e[k];
                // точка прошлого шага тоже переезжает, иначе поправка считалась бы дважды
                self.prev[k] -= e[k];
            }
        } else {
            (self.prev, self.smooth) = (new, [0.0; 3]);
        }
    }

    fn row(&self, id: i32) -> (&str, usize) {
        self.roster.iter().find(|r| r.id == id).map_or(("?", 0), |r| (r.name.as_str(), r.team))
    }

    fn on_event(&mut self, e: &Json) {
        let p3 = |j: &Json| [j.at(0).num(), j.at(1).num(), j.at(2).num()];
        match e.get("e").str() {
            "shot" => {
                let id = e.get("id").int();
                let Some(w) = Wpn::from_code(e.get("w").int()).filter(|_| id != self.my_id) else { return };
                let (o, to) = (p3(e.get("o")), p3(e.get("x")));
                let mut from = [o[0], o[1] - 0.15, o[2]];
                let hidden = id == self.spec && !self.alive;
                if let (Some(a), Some(s)) = (self.actors.iter_mut().find(|a| a.id == id), self.seen.iter().find(|s| s.id == id)) {
                    if !hidden {
                        a.muzzle();
                        from = a.muzzle_at(s);
                    }
                }
                self.fx.tracer(from, to, 0.8);
                if !e.get("n").arr().is_empty() {
                    self.impact(to, p3(e.get("n")), 4);
                    self.sfx.impact([to[0], to[2]]);
                }
                self.sfx.shot(w, Some([o[0], o[2]]));
            }
            "hit" => {
                let (v, head) = (e.get("v").int(), e.get("z").truthy());
                if let Some(s) = self.seen.iter().find(|s| s.id == v) {
                    let at = [s.p[0], s.p[1] + if head { 1.6 } else { 1.1 }, s.p[2]];
                    self.fx.burst(at, if head { 14 } else { 8 }, [0.55, 0.03, 0.02], 2.2, 0.45, [0.0; 3]);
                }
                if v == self.my_id {
                    self.hud.hurt();
                    self.sfx.hurt();
                }
                if e.get("a").int() == self.my_id {
                    self.hud.hit(head);
                    self.sfx.hit_mark(head);
                }
            }
            "kill" => {
                let (k, v, hs) = (e.get("k").int(), e.get("v").int(), e.get("hs").truthy());
                let (kn, vn) = (self.row(k), self.row(v));
                let (kn, vn) = ((kn.0.to_string(), kn.1), (vn.0.to_string(), vn.1));
                let killer = (k != v && k != 0).then_some((kn.0.as_str(), kn.1));
                let mine = k == self.my_id || v == self.my_id;
                self.hud.kill(killer, (&vn.0, vn.1), Wpn::from_code(e.get("w").int()), hs, mine);
                if v == self.my_id {
                    let text = format!(
                        "Вас убил {}{}<small>Ждите следующего раунда. ЛКМ — смена наблюдаемого</small>", esc(&kn.0), if hs { " — в голову" } else { "" }
                    );
                    self.hud.center(&text, 4.0);
                } else if k == self.my_id {
                    self.sfx.kill();
                }
            }
            "round" => {
                self.hud.center(&format!("Раунд {}<small>Закупка: B. Пять секунд на подготовку</small>", e.get("n").int()), 3.5);
                self.sfx.round(true);
                self.fx.clear_decals();
            }
            "go" => self.hud.center("Вперёд!", 1.5),
            "end" => {
                let sc = e.get("sc");
                let why = esc(e.get("reason").str());
                let text = match usize::try_from(e.get("w").int()) {
                    Ok(w @ 0..=1) => format!(
                        "<span class=\"c{w}\">Победа: {}</span><small>{why}. Счёт {} : {}</small>", esc(&self.team_names[w]), sc.at(0).int(), sc.at(1).int()
                    ),
                    _ => format!("Ничья<small>{why}</small>"),
                };
                self.hud.center(&text, 5.0);
                self.sfx.round(false);
            }
            "over" => {
                let (w, sc) = ((e.get("w").int() == 1) as usize, e.get("sc"));
                let text = format!(
                    "Матч окончен!<small>Победили {}, {} : {}. Новый матч через 10 секунд</small>", esc(&self.team_names[w]), sc.at(0).int(), sc.at(1).int()
                );
                self.hud.center(&text, 9.0);
            }
            "msg" => self.hud.note(e.get("text").str()),
            _ => {}
        }
    }
    fn impact(&mut self, at: P3, n: P3, sparks: usize) {
        self.fx.decal(at, n);
        self.fx.burst(at, sparks, [0.9, 0.8, 0.5], 2.5, 0.25, n);
    }

    // ---------- такты ввода ----------
    fn steps(&mut self, dt: f64, t: f64) {
        self.acc += dt;
        let mut out = String::new();
        let mut n = 0;
        while self.acc >= DT && n < 8 {
            self.acc -= DT;
            n += 1;
            self.seq += 1;
            let b = &self.me.body;
            self.prev = [b.x, b.y, b.z];
            let r4 = |v: f64| round_half_up(v * 1e4) / 1e4;
            let cmd = Cmd {
                seq: self.seq, k: self.bits(), yaw: r4(self.yaw), pitch: r4(self.pitch), rt: round_half_up(t + self.offset.unwrap_or(0.0) - INTERP),
            };
            if self.alive {
                let inv = &self.me.inv;
                if cmd.k & key::FIRE != 0 && inv.rl <= 0.0 && inv.ammo().is_some_and(|a| a.mag == 0) && t - self.click_t > 250.0 {
                    self.click_t = t;
                    self.sfx.click();
                }
                if let Some(shot) = sim_cmd(&self.world, &mut self.me, &cmd) {
                    self.on_fire(shot);
                }
                self.pending.push(cmd);
                if self.pending.len() > 120 {
                    self.pending.remove(0);
                }
            }
            let _ = write!(out, "{}[{},{},{},{},{}]", if out.is_empty() { "" } else { "," }, cmd.seq, cmd.k, cmd.yaw, cmd.pitch, cmd.rt);
        }
        if n == 8 {
            self.acc = 0.0;
        }
        if !out.is_empty() {
            net_send(&format!("{{\"t\":\"c\",\"c\":[{out}]}}"));
        }
    }
    /// Свой выстрел показываем сразу, не дожидаясь сервера.
    fn on_fire(&mut self, shot: Fire) {
        let (o, d) = (self.me.body.eye(), shot.dir);
        let hit = self.world.raycast(o, d, 160.0);
        let t = hit.map_or(160.0, |h| h.t);
        let end: P3 = std::array::from_fn(|k| o[k] + d[k] * t);
        let (s, c) = self.yaw.sin_cos();
        let from = [o[0] + d[0] * 0.6 + c * 0.12, o[1] - 0.1 + d[1] * 0.6, o[2] + d[2] * 0.6 - s * 0.12];
        self.fx.tracer(from, end, 0.6);
        if let Some(h) = hit {
            self.impact(end, h.n, 5);
        }
        self.sfx.shot(shot.wpn, None);
        self.vm.fire(shot.wpn);
        let kick = shot.wpn.def().kick;
        self.pitch = (self.pitch + kick * rnd(0.75, 1.25)).min(1.5);
        self.yaw += rnd(-0.3, 0.3) * kick;
    }

    // ---------- чужие игроки ----------
    fn interpolate(&mut self, t: f64) {
        let rt = t + self.offset.unwrap_or(0.0) - INTERP;
        let Some(last) = self.snaps.len().checked_sub(1) else {
            self.seen.clear();
            return;
        };
        // последняя пара снимков, между которыми лежит нужный момент
        let i = (1..=last).rev().find(|&i| self.snaps[i - 1].t <= rt);
        let (a, b) = match i {
            Some(i) => (&self.snaps[i - 1], &self.snaps[i]),
            None => (&self.snaps[0], &self.snaps[0]),
        };
        let span = b.t - a.t;
        let f = if span > 0.0 { ((rt - a.t) / span).clamp(0.0, 1.0) } else { 0.0 };
        self.seen = b.pl.iter().map(|q| {
            let p = a.pl.iter().find(|p| p.id == q.id).unwrap_or(q);
            // после возрождения игрок появляется на базе, а не пролетает через всю карту
            let p = if hypot2(q.p[0] - p.p[0], q.p[2] - p.p[2]) > 4.0 { q } else { p };
            Seen {
                id: q.id, p: std::array::from_fn(|k| p.p[k] + (q.p[k] - p.p[k]) * f), yaw: p.yaw + wrap(q.yaw - p.yaw) * f,
                pitch: p.pitch + (q.pitch - p.pitch) * f, alive: q.flags & 1 != 0, crouch: q.flags & 2 != 0, ground: q.flags & 4 != 0,
                wpn: q.wpn, team: q.team, speed: if span > 0.0 { hypot2(q.p[0] - p.p[0], q.p[2] - p.p[2]) / span * 1000.0 } else { 0.0 },
            }
        }).collect();
        let seen = &self.seen;
        self.actors.retain(|a| seen.iter().any(|s| s.id == a.id));
        for s in seen {
            if !self.actors.iter().any(|a| a.id == s.id) {
                self.actors.push(Actor::new(s.id));
            }
        }
    }
    fn next_spec(&mut self) {
        let alive = |own: bool| -> Vec<i32> {
            self.seen.iter().filter(|s| s.alive && s.id != self.my_id && (!own || s.team == self.team)).map(|s| s.id).collect()
        };
        let mut list = alive(true);
        if list.is_empty() {
            list = alive(false);
        }
        let i = list.iter().position(|&id| id == self.spec).map_or(0, |i| i + 1);
        self.spec = if list.is_empty() { 0 } else { list[i % list.len()] };
    }

    // ---------- кадр ----------
    fn camera(&mut self, dt: f64, t: f64) -> (Camera, String) {
        let aspect = self.size.0 / self.size.1.max(1.0);
        if !self.playing {
            // за меню медленно оглядываем двор
            return (Camera::new([0.0, 6.0, -30.0], PI + (t / 9000.0).sin() * 0.5, -0.05, FOV, aspect), String::new());
        }
        if self.alive {
            let b = &self.me.body;
            self.eye += (b.eye_height() - self.eye) * (dt * 14.0).min(1.0);
            let f = (self.acc / DT).min(1.0);
            let new = [b.x, b.y, b.z];
            let mut p: P3 = std::array::from_fn(|k| self.prev[k] + (new[k] - self.prev[k]) * f + self.smooth[k]);
            p[1] += self.eye;
            let fov = if self.scoped() { FOV_SCOPE } else { FOV };
            return (Camera::new(p, self.yaw, self.pitch, fov, aspect), String::new());
        }
        let find = |a: &App| a.seen.iter().find(|s| s.id == a.spec && s.alive).copied();
        if find(self).is_none() {
            self.next_spec();
        }
        match find(self) {
            Some(s) => {
                let eye = if s.crouch { 1.04 } else { 1.62 };
                let text = format!("Наблюдение: {} · ЛКМ — следующий", self.row(s.id).0);
                (Camera::new([s.p[0], s.p[1] + eye, s.p[2]], s.yaw, s.pitch, FOV, aspect), text)
            }
            None => (Camera::new([0.0, 14.0, -34.0], PI, -0.35, FOV, aspect), "Наблюдение".into()),
        }
    }
    fn scoped(&self) -> bool {
        self.alive && self.me.inv.sc && self.me.inv.def().scoped.is_some()
    }

    fn quality(&mut self, dt: f64) {
        self.fps.0 += dt;
        self.fps.1 += 1;
        if self.fps.0 >= 2.0 {
            let avg = self.fps.0 / self.fps.1 as f64;
            self.hud.text("fps", &format!("{} к/с · {}%", (1.0 / avg).round(), (self.scale * 100.0).round()));
            if self.set.quality == "auto" && avg > 0.021 {
                self.scale = (self.scale - 0.125).max(0.5);
            }
            self.fps = (0.0, 0);
        }
    }

    pub fn resize(&mut self, w: f64, h: f64) {
        self.size = (w, h);
    }

    pub fn frame(&mut self) {
        let t = now();
        let dt = ((t - self.last) / 1000.0).clamp(0.0, 0.1);
        self.last = t;
        self.quality(dt);
        if self.playing {
            self.steps(dt, t);
        }
        self.interpolate(t);
        self.smooth = self.smooth.map(|v| v * (-dt * 12.0).exp());
        let (cam, spec_text) = self.camera(dt, t);
        self.fx.cam = cam.p;
        self.sfx.listener(cam.p[0], cam.p[2], cam.yaw);

        // свет для бойцов и оружия: пять раз в секунду хватает
        self.light_t -= dt;
        let relight = self.light_t <= 0.0;
        if relight {
            self.light_t = 0.2;
            self.my_light = self.light.level(&self.map, &self.world, [cam.p[0], cam.p[1] - 0.3, cam.p[2]]);
        }
        for a in &mut self.actors {
            let Some(s) = self.seen.iter().find(|s| s.id == a.id) else { continue };
            if relight {
                a.light = self.light.level(&self.map, &self.world, [s.p[0], s.p[1] + 1.3, s.p[2]]);
            }
            a.update(s, dt);
            a.step_t -= dt;
            if s.id != self.my_id && s.alive && s.ground && s.speed > 3.3 && a.step_t <= 0.0 {
                a.step_t = 0.36;
                self.sfx.step(Some([s.p[0], s.p[2]]));
            }
        }
        let b = self.me.body;
        if self.alive {
            self.step_t -= dt;
            if b.g && b.speed() > 3.3 && self.step_t <= 0.0 {
                self.step_t = 0.36;
                self.sfx.step(None);
            }
            let rl = self.me.inv.rl > 0.0;
            if rl && !self.was_reload {
                self.sfx.reload();
            }
            self.was_reload = rl;
        }
        self.fx.update(dt);
        self.draw(&cam, dt, t / 1000.0);
        if self.playing {
            self.draw_hud(dt, t, &spec_text);
        }
    }

    fn draw(&mut self, cam: &Camera, dt: f64, time: f64) {
        let px = |v: f64| (v * self.scale).round().max(1.0) as i32;
        self.gfx.begin(px(self.size.0), px(self.size.1));
        self.gfx.world(cam, time);
        let hide = if self.alive { self.my_id } else { self.spec };
        let list: Vec<(&Actor, Seen)> = self.actors.iter().filter_map(|a| {
            let s = self.seen.iter().find(|s| s.id == a.id && s.id != hide)?;
            // убитый сам себя не видит только пока жив
            let (lo, hi) = ([s.p[0] - 1.9, s.p[1] - 0.2, s.p[2] - 1.9], [s.p[0] + 1.9, s.p[1] + 2.0, s.p[2] + 1.9]);
            cam.sees(lo, hi).then_some((a, *s))
        }).collect();
        self.gfx.models(&cam.vp, None);
        for (a, s) in &list {
            a.draw(&mut self.gfx, &self.kit, s);
        }
        for (a, s) in &list {
            a.shadow(s, self.world.floor_at(s.p[0], s.p[2], s.p[1] + 0.1), &mut self.sprites);
        }
        self.fx.draw_decals(&mut self.sprites);
        self.gfx.sprites(&cam.vp, &mut self.sprites, true);
        self.gfx.water(cam, time);
        self.fx.draw(cam, &mut self.sprites);
        for (a, s) in &list {
            a.flash(s, cam, &mut self.sprites);
        }
        self.gfx.sprites(&cam.vp, &mut self.sprites, false);

        if self.playing && self.alive {
            gl_clear_depth();
            let (inv, b) = (&self.me.inv, &self.me.body);
            let reload = if inv.rl > 0.0 { 1.0 - inv.rl / inv.def().reload } else { 0.0 };
            let show = !self.scoped();
            self.vm.draw(
                &mut self.gfx, &self.kit, &mut self.sprites, dt, cam.aspect, inv.wpn(), self.team, b.speed() > 1.0 && b.g, reload, self.mouse_d,
                self.my_light, show,
            );
        }
        self.mouse_d = [0.0; 2];
    }

    fn draw_hud(&mut self, dt: f64, t: f64, spec: &str) {
        let count = [0, 1].map(|k| self.seen.iter().filter(|s| s.alive && s.team == k).count());
        let v = View {
            alive: self.alive, hp: self.hp, armor: self.armor, money: self.money, inv: &self.me.inv, phase: &self.phase,
            phase_t: self.phase_t - (t - self.phase_at) / 1000.0, score: self.score, count, can_buy: self.can_buy && self.alive,
            spread: if self.alive { current_spread(&self.me.inv, &self.me.body) } else { 0.0 }, scoped: self.scoped(),
        };
        self.hud.frame(dt, &v);
        self.hud.text("spec", spec);
        let tab = self.keys.iter().any(|k| k == "Tab");
        self.hud.board(tab, &self.roster, self.my_id, &self.team_names, self.score);
    }

    // ---------- для автоматических проверок ----------
    pub fn debug_keys(&mut self, k: u32) {
        self.debug_keys = k;
    }
    pub fn debug_look(&mut self, yaw: f64, pitch: f64) {
        (self.yaw, self.pitch) = (yaw, pitch);
    }
    pub fn debug_info(&self) -> String {
        let (b, a) = (&self.me.body, self.me.inv.ammo());
        let ping = self.roster.iter().find(|r| r.id == self.my_id).map_or(0, |r| r.ping);
        let seen: Vec<String> = self.seen.iter().map(|s| format!("[{},{:.2},{:.2},{:.2},{},{}]", s.id, s.p[0], s.p[1], s.p[2], s.alive as u8, s.team)).collect();
        format!(
            "{{\"verts\":{},\"ms\":{:.0},\"calls\":{},\"tris\":{},\"scale\":{},\"myId\":{},\"team\":{},\"alive\":{},\"hp\":{},\"phase\":{},\"round\":{},\
             \"score\":[{},{}],\"players\":{},\"pos\":[{},{},{}],\"look\":[{},{}],\"pending\":{},\"smooth\":{:.4},\"ping\":{ping},\"mag\":{},\"seen\":[{}]}}",
            self.verts, self.load_ms, self.gfx.calls, self.gfx.tris, self.scale, self.my_id, self.team, self.alive, self.hp, quote(&self.phase), self.round,
            self.score[0], self.score[1], self.seen.len(), b.x, b.y, b.z, self.yaw, self.pitch, self.pending.len(),
            hypot3(self.smooth[0], self.smooth[1], self.smooth[2]), a.map_or(-1, |a| a.mag), seen.join(",")
        )
    }
}

fn bit(code: &str) -> u32 {
    match code {
        "KeyW" | "ArrowUp" => key::F,
        "KeyS" | "ArrowDown" => key::B,
        "KeyA" | "ArrowLeft" => key::L,
        "KeyD" | "ArrowRight" => key::R,
        "Space" => key::JUMP,
        "KeyC" | "ControlLeft" | "ControlRight" => key::CROUCH,
        "ShiftLeft" | "ShiftRight" => key::WALK,
        "KeyR" => key::RELOAD,
        _ => 0,
    }
}

/// Инвентарь с сервера: [что в руках, основное, пистолет, пауза, перезарядка, разброс, прицел, огонь зажат, прицел зажат].
fn unpack_inv(j: &Json) -> Inventory {
    let ammo = |j: &Json| Some(Ammo { id: Wpn::from_id(j.at(0).str())?, mag: j.at(1).int(), res: j.at(2).int() });
    Inventory {
        cur: if j.at(0).str() == "p" { Slot::P } else { Slot::S }, p: ammo(j.at(1)), s: ammo(j.at(2)), cd: j.at(3).num(), rl: j.at(4).num(),
        sa: j.at(5).num(), sc: j.at(6).truthy(), fh: j.at(7).truthy(), ah: j.at(8).truthy(),
    }
}
