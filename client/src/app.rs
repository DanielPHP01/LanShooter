//! Клиент целиком: сеть, предсказание своего движения, сглаживание чужих игроков, ввод и сборка кадра.
use crate::actor::{Actor, Holding, Kit, Seen, ViewModel};
use crate::audio::Sfx;
use crate::fx::Fx;
use crate::gfx::{Gfx, Kind, Shaders, Sprites};
use crate::hud::{buy_list, esc, Hud, Row, View};
use crate::m4::Camera;
use crate::m4;
use crate::models::Models;
use crate::overlay::{self, Mate, Radar};
use crate::sys::*;
use osobnyak_core::json::{quote, Json};
use osobnyak_core::map::{mansion, Map, Mat};
use osobnyak_core::mapgeom::{albedo, bake_colors, build_geometry, read_bake, FaceMap, Lighter, Probe, CELL};
use osobnyak_core::movement::{key, sim_cmd, Body, Cmd, Sim, DT, EYE_STAND, RUN_SPEED, TUCK};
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
/// Свет вспышки выстрела.
const MUZZLE: [f32; 3] = [2.0, 1.35, 0.65];
const FOV_SCOPE: f64 = 20.0;

struct Settings {
    name: String,
    team: i32,
    /// Играть с ботами, если ведущий — я.
    bots: bool,
    quality: String,
    sens: f64,
    vol: f64,
}
/// Картинка: точек кадра на точку окна и сглаживание краёв (0 или 4).
type Look = (f64, i32);
/// Ступени «Авто» снизу вверх. На экранах с мелкими точками выше есть ещё одна — в полном разрешении экрана.
const STEPS: [Look; 6] = [(0.5, 0), (0.625, 0), (0.75, 0), (0.875, 0), (1.0, 0), (1.0, 4)];
/// Больше точек в кадре не рисуем и на «Высоком»: это 2560×1440.
const MAX_PIXELS: f64 = 3.7e6;

/// Подбирает ступень раз в секунду по времени видеокарты, а где браузер его не сообщает — по опозданиям кадров.
struct Auto {
    step: usize,
    /// Промежутки между кадрами за последнюю секунду, мс.
    gaps: Vec<f64>,
    /// Сколько спокойных секунд подряд и сколько нужно, чтобы подняться.
    calm: (i32, i32),
}
impl Auto {
    /// Возвращает к/с, когда набралась секунда.
    fn frame(&mut self, gap: f64, gpu: f64, top: f64) -> Option<f64> {
        if gap > 250.0 {
            // вкладку сворачивали: это не тормоза
            self.gaps.clear();
            return None;
        }
        self.gaps.push(gap);
        let sum: f64 = self.gaps.iter().sum();
        if sum < 1000.0 {
            return None;
        }
        let mut g = std::mem::take(&mut self.gaps);
        g.sort_by(f64::total_cmp);
        // обычный промежуток — частота экрана: 60 Гц, 144 Гц, а у ноутбука от батареи и 48
        let (avg, usual) = (sum / g.len() as f64, g[g.len() / 10]);
        let late = g.iter().filter(|&&v| v > usual * 1.5).count() as f64 / g.len() as f64;
        // видеокарта не успевает сама или занята заметно и кадры уже выпадают
        let slow = if gpu > 0.0 { gpu > 12.0 || (gpu > 7.0 && avg > usual * 1.06) } else { avg > 21.0 || (avg > 17.5 && late > 0.1) };
        let cost = |i: usize| {
            let (k, aa) = Auto::look(i, top);
            0.15 + k * k * if aa > 0 { 1.4 } else { 1.0 }
        };
        let next = self.step + 1;
        if slow {
            self.step = self.step.saturating_sub(if avg > 33.0 || gpu > 26.0 { 2 } else { 1 });
            self.calm = (0, (self.calm.1 * 2).clamp(4, 64));
        } else if next < STEPS.len() + (top > 1.2) as usize {
            let room = if gpu > 0.0 { gpu * cost(next) / cost(self.step) < 8.0 } else { next < STEPS.len() && late < 0.03 };
            self.calm.0 = if room && avg < usual * 1.1 { self.calm.0 + 1 } else { 0 };
            if self.calm.0 >= self.calm.1 {
                (self.step, self.calm.0) = (next, 0);
            }
        }
        Some(1000.0 / avg)
    }
    fn look(step: usize, top: f64) -> Look {
        STEPS.get(step).copied().unwrap_or((top, 4))
    }
}

impl Settings {
    fn save(&self) {
        save(&format!(
            "{{\"name\":{},\"team\":{},\"bots\":{},\"quality\":{},\"sens\":{},\"vol\":{}}}",
            quote(&self.name), self.team, self.bots as u8, quote(&self.quality), self.sens, self.vol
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
    /// Гранаты в полёте: номер, дымовая ли, место.
    nades: Vec<(i32, bool, P3)>,
}
/// Заряд налётчиков, каким его видит клиент.
#[derive(Clone, Copy, PartialEq)]
enum Charge {
    None,
    Carried(i32),
    Dropped(P3),
    Planted(P3),
}

pub struct App {
    map: Map,
    world: World,
    light: Lighter,
    /// Запечённый свет карты: по нему бойцы получают отсвет стен.
    faces: FaceMap,
    colors: Vec<u16>,
    kit: Kit,
    gfx: Gfx,
    fx: Fx,
    sfx: Sfx,
    hud: Hud,
    vm: ViewModel,
    radar: Radar,
    sprites: Sprites,
    set: Settings,
    test: bool,
    size: (f64, f64),
    /// Точек экрана на точку окна: в Windows при масштабе 150 % это 1,5.
    dpr: f64,
    auto: Auto,
    /// Картинка из адреса страницы (?look=1,4): для замеров и снимков она не должна меняться сама.
    fixed: Option<Look>,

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
    charge: Charge,
    /// Сколько тикать заряду (на момент phase_at).
    fuse: f64,
    beep_t: f64,
    using: f64,
    can_use: bool,
    admin: bool,
    typing: bool,
    /// Откуда попали по нам: место и сколько ещё показывать.
    hurts: Vec<([f64; 2], f64)>,
    shake: f64,
    nades: Vec<(i32, bool, P3)>,
    /// Время сервера минус местное, мс.
    offset: Option<f64>,

    // предсказание
    pending: Vec<Cmd>,
    seq: i32,
    acc: f64,
    prev: P3,
    smooth: P3,
    eye: f64,
    /// Просадка взгляда после приземления, м.
    dip: f64,
    /// Отдача на прошлом такте: между тактами взгляд ведём плавно.
    punch: [f64; 2],

    // ввод
    yaw: f64,
    pitch: f64,
    keys: Vec<String>,
    mouse: [bool; 3],
    impulse: u32,
    locked: bool,
    /// Браузер отказался захватить мышь.
    refused: bool,
    /// Захвата здесь нет совсем: играем без него, у края окна поворачиваемся сами.
    free: bool,
    paused: bool,
    /// Где курсор в окне (нужно только без захвата).
    cursor: [f64; 2],
    debug_keys: u32,
    mouse_d: [f64; 2],

    // кадр
    seen: Vec<Seen>,
    actors: Vec<Actor>,
    spec: i32,
    last: f64,
    /// Чей свет обновлять в этом кадре: по одному, чтобы работа шла ровно.
    light_i: usize,
    my_light: Probe,
    step_t: f64,
    was_reload: f64,
    click_t: f64,
    load_ms: f64,
    verts: usize,
}

/// Файлы, которые мост загружает до старта.
#[derive(Default)]
pub struct Files {
    pub bake: Vec<u8>,
    pub actors: Vec<u8>,
}

fn wrap(a: f64) -> f64 {
    let a = a % TAU;
    if a > PI { a - TAU } else if a < -PI { a + TAU } else { a }
}

impl App {
    pub fn new(files: Files, cfg: &Json) -> App {
        let t0 = now();
        let shaders = Shaders::start();
        let map = mansion();
        let world = World::new(&map.boxes);
        let geom = build_geometry(&map, &world, CELL);
        // свет считает сервер; если его файл не подошёл, считаем сами — дольше, но играть можно
        let colors = read_bake(&map, &geom, &files.bake).unwrap_or_else(|| bake_colors(&map, &world, &geom, 1));
        let mut models = Models::default();
        if models.load_glb(&files.actors).is_none() {
            log("actors.glb не читается");
        }
        let kit = Kit::new(&mut models);
        let gfx = Gfx::new(shaders, &map, &geom, &colors, &models);
        let (params, saved) = (cfg.get("params"), cfg.get("saved"));
        let text = |j: &Json, or: &str| if j.str().is_empty() { or.to_string() } else { j.str().to_string() };
        let name = text(params.get("name"), &text(saved.get("name"), &format!("Игрок{}", rnd(100.0, 999.0) as i32)));
        let set = Settings {
            name,
            team: params.get("team").str().parse().ok().or(saved.get("team").opt_num().map(|t| t as i32)).unwrap_or(-1),
            bots: saved.get("bots").opt_num() != Some(0.0),
            quality: text(saved.get("quality"), "auto"),
            sens: saved.get("sens").opt_num().unwrap_or(1.0).clamp(0.2, 4.0),
            vol: saved.get("vol").opt_num().unwrap_or(0.6).clamp(0.0, 1.0),
        };
        let fixed = params.get("look").str().split_once(',').and_then(|(k, aa)| Some((k.parse().ok()?, aa.parse().ok()?)));
        let light = Lighter::new(&map);
        let mut app = App {
            kit, gfx, light, faces: geom.faces, colors, world, fx: Fx::default(), sfx: Sfx::default(), hud: Hud::default(), vm: ViewModel::default(),
            radar: Radar::new(&map), charge: Charge::None, fuse: 0.0, beep_t: 0.0, using: 0.0, can_use: false, admin: false, typing: false,
            hurts: vec![], shake: 0.0, nades: vec![],
            sprites: Sprites::default(), dpr: 1.0, auto: Auto { step: 4, gaps: vec![], calm: (0, 2) }, fixed, set, test: !matches!(params.get("test"), Json::Null), size: (1.0, 1.0), playing: false, my_id: 0, team: 0,
            me: Sim { id: 0, body: Body::new(0.0, 0.0, -42.0, PI), inv: Inventory::default(), frozen: true }, alive: false, hp: 100, armor: 0,
            money: 800, can_buy: false, phase: "waiting".into(), phase_t: 0.0, phase_at: 0.0, round: 0, score: [0; 2], roster: vec![], map,
            team_names: ["Налётчики".into(), "Охрана".into()], snaps: VecDeque::new(), offset: None, pending: vec![], seq: 0, acc: 0.0,
            prev: [0.0; 3], smooth: [0.0; 3], eye: EYE_STAND, dip: 0.0, punch: [0.0; 2], yaw: PI, pitch: 0.0, keys: vec![], mouse: [false; 3], impulse: 0, locked: false, refused: false, free: false, paused: false, cursor: [-1.0; 2],
            debug_keys: 0, mouse_d: [0.0; 2], seen: vec![], actors: vec![], spec: 0, last: now(), light_i: 0, my_light: Probe::default(), step_t: 0.0,
            was_reload: 0.0, click_t: 0.0, load_ms: 0.0, verts: geom.verts,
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
        self.show_bots("bots", self.set.bots);
        self.hud.text("sensVal", &format!("{:.2}", self.set.sens));
    }
    fn show_bots(&mut self, row: &str, on: bool) {
        self.hud.class(&format!("{row}1"), "sel", on);
        self.hud.class(&format!("{row}0"), "sel", !on);
    }
    /// Кнопки и поля страницы: «команда:значение» или «поле=значение».
    pub fn ui(&mut self, ev: &str) {
        if let Some((k, v)) = ev.split_once('=') {
            match k {
                "say" => return self.end_say(v),
                "size" | "diff" => return net_send(&format!("{{\"t\":\"host\",\"{k}\":{}}}", v.parse().unwrap_or(1u8))),
                "name" => self.set.name = v.trim().chars().take(16).collect(),
                "quality" => {
                    self.set.quality = v.into();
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
            "bots" => {
                self.set.bots = arg != "0";
                self.show_settings();
                self.set.save();
                if self.playing {
                    net_send(&format!("{{\"t\":\"host\",\"bots\":{}}}", self.set.bots as u8));
                }
            }
            "play" => self.play(),
            "resume" => self.lock(),
            "join" => {
                net_send(&format!("{{\"t\":\"team\",\"team\":{}}}", if arg == "0" { 0 } else { 1 }));
                self.lock();
            }
            "buy" => self.buy(arg),
            "restart" => {
                net_send("{\"t\":\"host\",\"restart\":1}");
                self.lock();
            }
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
            self.pause(false);
        }
        self.refused = false;
        mouse_lock(true);
    }
    fn pause(&mut self, on: bool) {
        self.paused = on;
        self.hud.class("pause", "hidden", !on);
    }
    /// 0 — мышь отпущена, 1 — захвачена, 2 — захват недоступен, играем без него.
    pub fn lock_changed(&mut self, state: i32) {
        if state == 2 && self.free {
            return;
        }
        let on = state == 1;
        self.locked = on;
        self.free = state == 2;
        self.refused = state == 0;
        if self.playing {
            self.pause(self.refused && !self.test);
        }
        if !on {
            // Esc при захваченной мыши браузер забирает себе: чат надо закрыть самим
            if self.typing {
                self.end_say("");
            }
            self.release();
        }
    }
    pub fn release(&mut self) {
        self.keys.clear();
        self.mouse = [false; 3];
    }
    fn active(&self) -> bool {
        self.playing && !self.typing && !self.paused && (self.locked || self.free || self.test)
    }

    // ---------- ввод ----------
    /// true — клавиша наша, браузеру её не отдавать.
    pub fn key(&mut self, code: &str, down: bool, repeat: bool) -> bool {
        if !down {
            self.keys.retain(|k| k != code);
            return false;
        }
        if self.typing {
            // клавиша дошла сюда мимо поля чата: оно потеряло фокус
            self.end_say("");
        }
        if code == "Escape" && self.playing && !self.locked && !self.typing {
            // мышь не захвачена, сам браузер паузу не вызовет
            self.release();
            self.free = false;
            self.pause(true);
        }
        if !self.playing || (!self.active() && code != "Tab") {
            return false;
        }
        let digit = code.strip_prefix("Digit").and_then(|d| d.parse::<usize>().ok()).and_then(|d| d.checked_sub(1));
        if !repeat {
            match code {
                "KeyB" => self.toggle_buy(),
                _ if digit.is_some() && self.hud.buy_open => {
                    if let Some(i) = digit.and_then(|n| buy_list(self.team).into_iter().nth(n)) {
                        self.buy(i.id);
                    }
                    return true;
                }
                "Digit1" => self.impulse |= key::W1,
                "Digit2" => self.impulse |= key::W2,
                "Digit3" => self.impulse |= key::W3,
                "KeyQ" => self.impulse |= if self.me.inv.cur == Slot::P { key::W2 } else { key::W1 },
                "Enter" | "NumpadEnter" | "KeyY" => {
                    self.release();
                    self.typing = true;
                    self.hud.class("say", "hidden", false);
                    ui_focus("say", true);
                    return true;
                }
                _ => {}
            }
            if !self.keys.iter().any(|k| k == code) {
                self.keys.push(code.into());
            }
            // короткое нажатие между двумя кадрами не должно пропасть
            self.impulse |= bit(code) & (key::JUMP | key::RELOAD | key::FRAG | key::SMOKE);
        }
        bit(code) != 0 || digit.is_some() || matches!(code, "Tab" | "KeyB" | "KeyQ")
    }
    fn end_say(&mut self, text: &str) {
        self.typing = false;
        self.hud.class("say", "hidden", true);
        ui_focus("say", false);
        if !text.trim().is_empty() {
            net_send(&format!("{{\"t\":\"say\",\"m\":{}}}", quote(text)));
        }
    }
    /// Колесо перебирает то, что есть: основное, пистолет, кочерга.
    pub fn wheel(&mut self, down: bool) {
        if !self.active() {
            return;
        }
        let inv = &self.me.inv;
        let mut l = vec![(Slot::S, key::W2), (Slot::K, key::W3)];
        if inv.p.is_some() {
            l.insert(0, (Slot::P, key::W1));
        }
        let i = l.iter().position(|s| s.0 == inv.cur).unwrap_or(0) + if down { 1 } else { l.len() - 1 };
        self.impulse |= l[i % l.len()].1;
    }
    /// Сдвиг мыши и место курсора в долях окна (отрицательное — курсор ушёл из окна).
    pub fn mouse_move(&mut self, dx: f64, dy: f64, x: f64, y: f64) {
        self.cursor = [x, y];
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
        if down && self.typing {
            self.end_say("");
        }
        if b > 2 || (down && !self.active()) {
            return;
        }
        self.mouse[b] = down;
        if down && self.alive {
            self.impulse |= [key::FIRE, 0, key::ALT][b];
        }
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
        self.hud.toggle_buy(on, self.money, self.team);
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
        net_send(&format!("{{\"t\":\"join\",\"name\":{},\"team\":{},\"bots\":{}}}", quote(&self.set.name), self.set.team, self.set.bots as u8));
    }
    pub fn net_close(&mut self) {
        self.playing = false;
        self.offset = None;
        self.snaps.clear();
        self.pending.clear();
        self.release();
        self.charge = Charge::None;
        self.fx.clouds.clear();
        self.hud.class("say", "hidden", true);
        ov_clear();
        self.hud.toggle_buy(false, 0, 0);
        self.hud.class("hud", "hidden", true);
        self.pause(false);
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
                if self.refused {
                    self.pause(true);
                }
                let text = self.goal_text("Вы за команду");
                self.hud.center(&text, 5.0);
            }
            "full" => self.hud.text("menuMsg", "Сервер заполнен: 10 живых игроков уже в игре."),
            _ => {}
        }
    }
    fn goal_text(&self, head: &str) -> String {
        let goal = ["Заложите заряд в библиотеке (А) или на кухне (Б) либо уничтожьте охрану", "Не дайте взорвать заряд: библиотека (А) и кухня (Б)"][self.team];
        format!("{head} «{}»<small>{goal}</small>", esc(&self.team_names[self.team]))
    }
    fn on_roster(&mut self, m: &Json) {
        self.admin = m.get("ad").int() == self.my_id;
        self.hud.class("host", "hidden", !self.admin);
        let bots = m.get("bots").truthy();
        self.show_bots("hbots", bots);
        self.hud.class("botSet", "hidden", !bots);
        self.hud.value("inSize", &m.get("size").int().to_string());
        self.hud.value("inDiff", &m.get("diff").int().to_string());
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
        let p3 = |a: &Json, i: usize| [a.at(i).num(), a.at(i + 1).num(), a.at(i + 2).num()];
        let nades = s.get("nd").arr().iter().map(|a| (a.at(0).int(), a.at(1).truthy(), p3(a, 2))).collect();
        self.snaps.push_back(Snap { t: s.get("st").num(), pl, nades });
        self.fx.clouds = s.get("sm").arr().iter().map(|a| (p3(a, 0), a.at(3).num())).collect();
        let ch = s.get("ch");
        self.charge = match ch.at(0).int() {
            1 => Charge::Carried(ch.at(1).int()),
            2 => Charge::Dropped(p3(ch, 2)),
            3 => Charge::Planted(p3(ch, 2)),
            _ => Charge::None,
        };
        self.fuse = ch.at(6).num();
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
        self.using = m.get("u").num();
        self.can_use = m.get("cu").truthy();
        self.me.frozen = m.get("fz").truthy();
        let old = [self.me.body.x, self.me.body.y, self.me.body.z];
        let v = m.get("b");
        let n = |i: usize| v.at(i).num();
        let (yaw, pitch) = (self.me.body.yaw, self.me.body.pitch);
        self.me.body = Body {
            x: n(0), y: n(1), z: n(2), vx: n(3), vy: n(4), vz: n(5), g: n(6) != 0.0, c: n(7) != 0.0, jh: n(8) != 0.0, tired: n(9), land: 0.0,
            yaw, pitch,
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
                let o = p3(e.get("o"));
                let melee = w.def().reach > 0.0;
                let mut from = [o[0], o[1] - 0.15, o[2]];
                let hidden = id == self.spec && !self.alive;
                if let (Some(a), Some(s)) = (self.actors.iter_mut().find(|a| a.id == id), self.seen.iter().find(|s| s.id == id)) {
                    if !hidden && !melee {
                        a.muzzle();
                        from = a.muzzle_at(&self.kit, s);
                        self.fx.flash(from, 6.0, MUZZLE, 0.06);
                    }
                }
                // по одному концу на каждую дробину; если дальше идёт нормаль — попали в стену
                for (n, x) in e.get("x").arr().iter().enumerate() {
                    let to = p3(x);
                    if !melee {
                        self.fx.tracer(from, to, 0.8);
                    }
                    if x.arr().len() > 3 {
                        self.impact(to, [x.at(3).num(), x.at(4).num(), x.at(5).num()], if n == 0 { 4 } else { 1 });
                        if n == 0 {
                            self.sfx.impact([to[0], to[2]]);
                        }
                    }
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
                    if self.hurts.len() > 5 {
                        self.hurts.remove(0);
                    }
                    self.hurts.push(([e.get("ax").num(), e.get("az").num()], 1.4));
                }
                if e.get("a").int() == self.my_id && v != self.my_id {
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
                self.hud.kill(killer, (&vn.0, vn.1), e.get("w").int(), hs, mine);
                if v == self.my_id {
                    let who = match killer {
                        Some((n, _)) => format!("Вас убил {}{}", esc(n), if hs { " — в голову" } else { "" }),
                        None => "Вы погибли от взрыва".into(),
                    };
                    self.hud.center(&format!("{who}<small>Ждите следующего раунда. ЛКМ — смена наблюдаемого</small>"), 4.0);
                } else if k == self.my_id {
                    self.sfx.kill();
                }
            }
            "throw" => {
                let id = e.get("id").int();
                let at = self.seen.iter().find(|s| s.id == id).map(|s| [s.p[0], s.p[2]]);
                self.sfx.throw(if id == self.my_id { None } else { at });
                if id == self.my_id {
                    self.vm.dip();
                }
            }
            "boom" => {
                let (p, r) = (p3(e.get("p")), e.get("r").num());
                self.fx.boom(p, r);
                self.sfx.boom([p[0], p[2]], r > 10.0);
                let d = hypot3(p[0] - self.fx.cam[0], p[1] - self.fx.cam[1], p[2] - self.fx.cam[2]);
                self.shake = self.shake.max((1.0 - d / (r * 3.5)).max(0.0));
            }
            "puff" => {
                let p = p3(e.get("p"));
                self.sfx.puff([p[0], p[2]]);
            }
            "use" => {
                let p = p3(e.get("p"));
                self.sfx.work([p[0], p[2]]);
            }
            "plant" => {
                let site = &self.map.sites[(e.get("s").int() == 1) as usize];
                let todo = ["Не подпускайте охрану к заряду", "Найдите заряд и держите E, чтобы обезвредить"][self.team];
                self.hud.center(&format!("Заряд заложен {} ({})<small>{todo}</small>", site.at, site.letter), 4.0);
                self.sfx.alarm();
            }
            "defuse" => {
                let name = self.row(e.get("id").int()).0.to_string();
                self.hud.note(&format!("{name} обезвредил заряд"));
            }
            "took" if self.team == 0 => {
                let id = e.get("id").int();
                let name = self.row(id).0.to_string();
                self.hud.note(&if id == self.my_id { "Заряд у вас".into() } else { format!("{name} подобрал заряд") });
            }
            "say" => {
                let (name, team) = self.row(e.get("id").int());
                let name = name.to_string();
                self.hud.say(&name, team, e.get("m").str());
            }
            "round" => {
                // уцелевших тоже переставили на базу: пусть и они повернутся к карте (см. reconcile)
                self.alive = false;
                if e.get("swap").truthy() {
                    // список игроков мог прийти и раньше, и позже: сторону берём из этого же снимка
                    if let Some(p) = self.snaps.back().and_then(|s| s.pl.iter().find(|p| p.id == self.my_id)) {
                        self.team = p.team;
                    }
                    let text = self.goal_text("Смена сторон: теперь вы");
                    self.hud.center(&text, 5.0);
                } else {
                    let carry = if self.charge == Charge::Carried(self.my_id) { "Заряд у вас. " } else { "" };
                    self.hud.center(&format!("Раунд {}<small>{carry}Закупка: B. Пять секунд на подготовку</small>", e.get("n").int()), 3.5);
                }
                self.sfx.round(true);
                self.fx.clear_decals();
            }
            "go" => self.hud.center("Вперёд!", 1.5),
            "end" => {
                let sc = e.get("sc");
                let mut why = esc(e.get("reason").str());
                if !e.get("mvp").str().is_empty() {
                    let _ = write!(why, "; лучший — {}, урон {}", esc(e.get("mvp").str()), e.get("md").int());
                }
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
        // из чего стена: короткий луч обратно в неё
        let back = self.world.raycast(std::array::from_fn(|k| at[k] + n[k] * 0.05), n.map(|v| -v), 0.2);
        let m = back.map_or(Mat::Plaster, |h| self.world.boxes[h.b as usize].m);
        let c = albedo(m);
        if matches!(m, Mat::Metal | Mat::Brass) {
            self.fx.burst(at, sparks * 2, [1.0, 0.85, 0.5], 4.5, 0.3, n);
        } else {
            self.fx.burst(at, sparks, c.map(|v| v * 0.8), 2.2, 0.4, n);
            if sparks > 1 {
                self.fx.dust(at, n, c);
            }
        }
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
            let (was_low, was_air) = (b.c, !b.g);
            self.punch = self.me.inv.punch;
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
                let b = &self.me.body;
                if b.c != was_low && was_air {
                    // поджал или опустил ноги в прыжке: тело сдвинулось, а взгляд остаётся на месте
                    let d = if b.c { TUCK } else { -TUCK };
                    self.prev[1] += d;
                    self.eye -= d;
                }
                if b.land > 3.0 {
                    self.dip = (self.dip + b.land * 0.012).min(0.14);
                    self.sfx.land(b.land);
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
        let o = self.me.body.eye();
        let (s, c) = self.yaw.sin_cos();
        let reach = shot.wpn.def().reach;
        for d in &shot.dirs {
            let max = if reach > 0.0 { reach } else { 160.0 };
            let hit = self.world.raycast(o, *d, max);
            let t = hit.map_or(max, |h| h.t);
            let end: P3 = std::array::from_fn(|k| o[k] + d[k] * t);
            if reach == 0.0 {
                self.fx.tracer([o[0] + d[0] * 0.6 + c * 0.12, o[1] - 0.1 + d[1] * 0.6, o[2] + d[2] * 0.6 - s * 0.12], end, 0.6);
            }
            if let Some(h) = hit {
                self.impact(end, h.n, if shot.dirs.len() > 1 { 1 } else { 5 });
            }
        }
        self.sfx.shot(shot.wpn, None);
        self.vm.fire(shot.wpn);
        if reach > 0.0 {
            return;
        }
        let [yaw, pitch] = self.me.inv.aim(self.yaw, self.pitch);
        let cam = Camera::new(o, yaw, pitch, FOV, 1.0);
        self.fx.flash(self.vm.spot(&self.kit, shot.wpn, &cam, true), 7.0, MUZZLE, 0.06);
        // гильза летит вправо и вверх; у дробовика и снайперской её выбрасывает затвор
        let delay = match shot.wpn {
            Wpn::Shotgun => 0.3,
            Wpn::Sniper => 0.66,
            _ => 0.0,
        };
        if delay > 0.0 {
            self.sfx.bolt(delay - 0.1, 0.2);
        }
        let b = &self.me.body;
        let (side, rise, on) = (rnd(1.3, 2.1), rnd(1.2, 2.0), rnd(-0.5, 0.3));
        let v = [b.vx, b.vy * 0.5, b.vz];
        let v = std::array::from_fn(|k| v[k] + cam.right[k] * side + cam.up[k] * rise + cam.fwd[k] * on);
        self.fx.casing(self.vm.spot(&self.kit, shot.wpn, &cam, false), v, delay, shot.wpn == Wpn::Shotgun);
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
                carry: q.flags & 64 != 0, using: q.flags & 32 != 0, wpn: q.wpn, team: q.team, speed: if span > 0.0 { hypot2(q.p[0] - p.p[0], q.p[2] - p.p[2]) / span * 1000.0 } else { 0.0 },
            }
        }).collect();
        self.nades = b.nades.iter().map(|n| {
            let p = a.nades.iter().find(|m| m.0 == n.0).unwrap_or(n);
            (n.0, n.1, std::array::from_fn(|k| p.2[k] + (n.2[k] - p.2[k]) * f))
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
            self.dip *= (-dt * 9.0).exp();
            p[1] -= self.dip;
            // отдача: взгляд уходит вместе со стволом, пуля всегда летит в середину экрана
            let kick: [f64; 2] = std::array::from_fn(|k| self.punch[k] + (self.me.inv.punch[k] - self.punch[k]) * f);
            let (kup, kside) = (kick[0].to_radians(), kick[1].to_radians());
            let fov = if self.scoped() { FOV_SCOPE } else { FOV };
            // тряска от взрыва: быстро гаснет
            let (sx, sy) = ((t * 0.071).sin() * self.shake * 0.05, (t * 0.093).sin() * self.shake * 0.05);
            return (Camera::new(p, self.yaw + sx - kside, (self.pitch + sy + kup).min(1.55), fov, aspect), String::new());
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

    /// Предел чёткости: точки экрана, но не больше MAX_PIXELS на кадр.
    fn sharp(&self) -> f64 {
        self.dpr.min((MAX_PIXELS / (self.size.0 * self.size.1).max(1.0)).sqrt()).max(1.0)
    }
    fn look(&self) -> Look {
        if let Some(l) = self.fixed {
            return l;
        }
        match self.set.quality.as_str() {
            "low" => (0.5, 0),
            "med" => (0.75, 0),
            "high" => (self.sharp(), 4),
            _ => Auto::look(self.auto.step, self.sharp()),
        }
    }
    fn quality(&mut self, gap: f64) {
        let gpu = gl_ms();
        if let Some(fps) = self.auto.frame(gap, gpu, self.sharp()) {
            let (k, aa) = self.look();
            let gpu = if gpu > 0.0 { format!(" · {gpu:.1} мс") } else { String::new() };
            self.hud.text("fps", &format!("{fps:.0} к/с{gpu} · {:.0}%{}", k * 100.0, if aa > 0 { " · сглаживание" } else { "" }));
        }
    }

    pub fn resize(&mut self, w: f64, h: f64, dpr: f64) {
        (self.size, self.dpr) = ((w, h), dpr);
    }

    pub fn frame(&mut self) {
        let t = now();
        let dt = ((t - self.last) / 1000.0).clamp(0.0, 0.1);
        self.quality(t - self.last);
        self.last = t;
        let aim = self.active() && !self.hud.buy_open;
        self.hud.class("body", "aim", aim);
        if aim && self.free && self.cursor[0] >= 0.0 {
            // мышь не захвачена и дальше края окна не уйдёт: у края поворачиваемся сами
            let edge = |v: f64| ((v - 0.88).max(0.0) - (0.12 - v).max(0.0)) / 0.12;
            let k = self.set.sens.clamp(0.5, 2.0) * dt;
            self.yaw -= edge(self.cursor[0]) * 3.2 * k;
            self.pitch = (self.pitch - edge(self.cursor[1]) * 1.6 * k).clamp(-1.5, 1.5);
        }
        if self.playing {
            self.steps(dt, t);
        }
        self.interpolate(t);
        self.shake *= (-dt * 5.0).exp();
        self.hurts.iter_mut().for_each(|h| h.1 -= dt);
        self.hurts.retain(|h| h.1 > 0.0);
        self.smooth = self.smooth.map(|v| v * (-dt * 12.0).exp());
        let (cam, spec_text) = self.camera(dt, t);
        self.fx.cam = cam.p;
        self.sfx.listener(cam.p[0], cam.p[2], cam.yaw);

        // свет для оружия и бойцов: по одному за кадр, на каждого выходит раз пять в секунду
        self.light_i = (self.light_i + 1) % (self.actors.len() + 1);
        if self.light_i == 0 {
            let p = [cam.p[0], cam.p[1] - 0.3, cam.p[2]];
            self.my_light = self.light.probe(&self.map, &self.world, &self.faces, &self.colors, p).at_least(0.5);
        }
        for (i, a) in self.actors.iter_mut().enumerate() {
            let Some(s) = self.seen.iter().find(|s| s.id == a.id) else { continue };
            // только что появившемуся свет нужен сразу
            if self.light_i == i + 1 || a.light.up == [0.0; 3] {
                let p = [s.p[0], s.p[1] + 1.3, s.p[2]];
                a.light = self.light.probe(&self.map, &self.world, &self.faces, &self.colors, p).at_least(0.36);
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
            // у дробовика каждый патрон — отдельная перезарядка
            let (rl, def) = (self.me.inv.rl, self.me.inv.def());
            if rl > self.was_reload {
                self.sfx.reload(def.reload, def.shells);
            }
            self.was_reload = rl;
        }
        if let Charge::Planted(p) = self.charge {
            // чем меньше осталось, тем чаще пищит
            self.beep_t -= dt;
            if self.beep_t <= 0.0 {
                self.beep_t = 0.12 + (self.fuse - (t - self.phase_at) / 1000.0).max(0.0) / 38.0 * 0.95;
                self.sfx.beep([p[0], p[2]]);
            }
        }
        for p in self.fx.update(&self.world, dt) {
            self.sfx.casing([p[0], p[2]]);
        }
        self.draw(&cam, dt, t / 1000.0);
        if self.playing {
            self.draw_hud(dt, t, &spec_text);
            self.draw_overlay(&cam);
        }
    }

    fn draw(&mut self, cam: &Camera, dt: f64, time: f64) {
        let (k, aa) = self.look();
        let px = |v: f64| (v * k).round().max(1.0) as i32;
        self.gfx.begin(px(self.size.0), px(self.size.1), aa);
        self.gfx.glows = self.fx.glows();
        self.gfx.world(cam, time);
        let hide = if self.alive { self.my_id } else { self.spec };
        let list: Vec<(&Actor, Seen)> = self.actors.iter().filter_map(|a| {
            let s = self.seen.iter().find(|s| s.id == a.id && s.id != hide)?;
            // убитый сам себя не видит только пока жив
            let (lo, hi) = ([s.p[0] - 1.9, s.p[1] - 0.2, s.p[2] - 1.9], [s.p[0] + 1.9, s.p[1] + 2.0, s.p[2] + 1.9]);
            cam.sees(lo, hi).then_some((a, *s))
        }).collect();
        self.gfx.models(cam);
        for (a, s) in &list {
            a.draw(&mut self.gfx, &self.kit, s);
        }
        let lay = |p: P3| self.light.probe(&self.map, &self.world, &self.faces, &self.colors, [p[0], p[1] + 0.3, p[2]]).at_least(0.45);
        if let Charge::Dropped(p) | Charge::Planted(p) = self.charge {
            self.gfx.probe(&lay(p));
            self.gfx.part(self.kit.charge, &m4::trans(p[0], p[1], p[2]));
        }
        for (id, smoke, p) in &self.nades {
            let spin = time * 9.0 + *id as f64;
            let m = m4::chain(&[m4::trans(p[0], p[1], p[2]), m4::rot_x(spin), m4::rot_z(spin * 0.7)]);
            self.gfx.probe(&lay(*p));
            self.gfx.part(self.kit.nades[*smoke as usize], &m);
        }
        self.gfx.probe(&self.my_light);
        for c in self.fx.casings() {
            let m = m4::chain(&[m4::trans(c.p[0], c.p[1] + 0.005, c.p[2]), m4::rot_y(c.rot[1]), m4::rot_x(c.rot[0]), m4::rot_z(c.rot[2])]);
            self.gfx.part(self.kit.casings[c.shell as usize], &m);
        }
        for (a, s) in &list {
            // вытянутая тень ложится только на ровное место: на ступеньках и краях она повисла бы в воздухе
            let (floor, sun) = (self.world.floor_at(s.p[0], s.p[2], s.p[1] + 0.1), self.gfx.sun());
            let far = |k: f64| self.world.floor_at(s.p[0] - sun[0] * k, s.p[2] - sun[2] * k, floor + 0.3);
            let level = [0.6, 1.3, 2.0].iter().all(|&k| (far(k) - floor).abs() < 0.03);
            a.shadow(s, floor, sun, level, &mut self.sprites);
        }
        for s in &self.map.sites {
            // место для заряда обведено полосой на полу
            let z = &s.zone;
            let (cx, cz, hx, hz) = ((z.x0 + z.x1) / 2.0, (z.z0 + z.z1) / 2.0, (z.x1 - z.x0) / 2.0, (z.z1 - z.z0) / 2.0);
            for (x, zz, u, v) in [(cx, z.z0, hx, 0.05), (cx, z.z1, hx, 0.05), (z.x0, cz, 0.05, hz), (z.x1, cz, 0.05, hz)] {
                self.sprites.quad([x, 0.012, zz], [u, 0.0, 0.0], [0.0, 0.0, v], [0.95, 0.62, 0.15, 0.55], Kind::Flat);
            }
        }
        self.fx.draw_decals(&mut self.sprites);
        self.gfx.sprites(&cam.vp, &mut self.sprites, true);
        self.gfx.water(cam, time);
        if let Charge::Planted(p) = self.charge {
            if self.beep_t > 0.0 && (time * 1000.0 - self.phase_at) >= 0.0 && (self.beep_t * 6.0) as i32 % 2 == 1 {
                self.sprites.billboard(cam, [p[0], p[1] + 0.16, p[2]], 0.16, 0.0, [1.0, 0.25, 0.15, 1.0], Kind::Star);
            }
        }
        self.fx.draw(cam, &mut self.sprites);
        for (a, s) in &list {
            a.flash(&self.kit, s, cam, &mut self.sprites);
        }
        self.fx.draw_smoke(cam, &mut self.sprites);
        self.gfx.sprites(&cam.vp, &mut self.sprites, false);

        if self.playing && self.alive {
            gl_clear_depth();
            let (inv, b) = (&self.me.inv, &self.me.body);
            let hold = Holding {
                w: inv.wpn(), team: self.team, mag: inv.ammo().map_or(0, |a| a.mag), walk: if b.g { (b.speed() / RUN_SPEED).min(1.0) } else { 0.0 }, vy: b.vy,
                reload: (inv.rl > 0.0).then(|| (1.0 - inv.rl / inv.def().reload).max(0.0)), mouse: self.mouse_d, light: &self.my_light, show: !self.scoped(),
            };
            self.vm.draw(&mut self.gfx, &self.kit, &mut self.sprites, dt, cam, &hold);
        }
        gl_end();
        self.mouse_d = [0.0; 2];
    }

    fn draw_hud(&mut self, dt: f64, t: f64, spec: &str) {
        let count = [0, 1].map(|k| self.seen.iter().filter(|s| s.alive && s.team == k).count());
        let carry = self.alive && self.charge == Charge::Carried(self.my_id);
        let hint = if !self.alive || self.using > 0.0 {
            ""
        } else if self.can_use {
            ["Держите E — заложить заряд", "Держите E — обезвредить заряд"][self.team]
        } else if carry && self.phase == "live" && self.phase_t > 100.0 {
            "Заряд у вас: несите его в место А или Б"
        } else if self.phase == "warm" && self.admin {
            "Соперников пока нет, разминка. Позовите друга или включите ботов в паузе (Esc)"
        } else if self.phase == "warm" {
            "Соперников пока нет, идёт разминка"
        } else {
            ""
        };
        let v = View {
            team: self.team, carry, using: if self.alive { self.using } else { 0.0 }, hint,
            alive: self.alive, hp: self.hp, armor: self.armor, money: self.money, inv: &self.me.inv, phase: &self.phase,
            phase_t: self.phase_t - (t - self.phase_at) / 1000.0, score: self.score, count, can_buy: self.can_buy && self.alive,
            spread: if self.alive { current_spread(&self.me.inv, &self.me.body) } else { 0.0 }, scoped: self.scoped(),
        };
        self.hud.frame(dt, &v);
        self.hud.text("spec", spec);
        let tab = self.keys.iter().any(|k| k == "Tab");
        self.hud.board(tab, &self.roster, self.my_id, &self.team_names, self.score);
    }

    fn draw_overlay(&mut self, cam: &Camera) {
        ov_clear();
        let hide = if self.alive { self.my_id } else { self.spec };
        let mates: Vec<Mate> = self.seen.iter().filter(|s| s.alive && s.team == self.team && s.id != hide).map(|s| {
            Mate { p: s.p, name: self.row(s.id).0, col: overlay::TEAM[s.team.min(1)], crouch: s.crouch }
        }).collect();
        overlay::names(cam, self.size, &mates);
        // налётчики знают, где их заряд; охрана — только когда он заложен (по писку)
        let charge = match self.charge {
            Charge::Planted(p) => Some(p),
            Charge::Dropped(p) if self.team == 0 => Some(p),
            Charge::Carried(id) if self.team == 0 && id != self.my_id => self.seen.iter().find(|s| s.id == id).map(|s| s.p),
            _ => None,
        };
        if !self.scoped() {
            if let (Some(p), Charge::Planted(_) | Charge::Dropped(_)) = (charge, self.charge) {
                overlay::marker(cam, self.size, [p[0], p[1] + 0.9, p[2]], "ЗАРЯД");
            } else if self.alive && (self.phase == "freeze" || self.charge == Charge::Carried(self.my_id)) {
                for s in &self.map.sites {
                    let z = &s.zone;
                    overlay::marker(cam, self.size, [(z.x0 + z.x1) / 2.0, 1.8, (z.z0 + z.z1) / 2.0], s.letter);
                }
            }
        }
        for (at, t) in &self.hurts {
            overlay::hurt_from(cam, self.size, *at, *t);
        }
        self.radar.draw(&self.map, cam, &mates, charge);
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
            "{{\"verts\":{},\"ms\":{:.0},\"calls\":{},\"tris\":{},\"scale\":{},\"aa\":{},\"gpu\":{:.2},\"myId\":{},\"team\":{},\"alive\":{},\"hp\":{},\"phase\":{},\"round\":{},\
             \"score\":[{},{}],\"players\":{},\"pos\":[{},{},{}],\"look\":[{},{}],\"pending\":{},\"smooth\":{:.4},\"ping\":{ping},\"charge\":{},\"wpn\":{},\"money\":{},\"nades\":{},\"clouds\":{},\"mag\":{},\"speed\":{:.3},\"punch\":[{:.3},{:.3}],\"seen\":[{}]}}",
            self.verts, self.load_ms, self.gfx.calls, self.gfx.tris, self.look().0, self.look().1, gl_ms(), self.my_id, self.team, self.alive, self.hp, quote(&self.phase), self.round,
            self.score[0], self.score[1], self.seen.len(), b.x, b.y, b.z, self.yaw, self.pitch, self.pending.len(),
            hypot3(self.smooth[0], self.smooth[1], self.smooth[2]),
            match self.charge { Charge::None => 0, Charge::Carried(_) => 1, Charge::Dropped(_) => 2, Charge::Planted(_) => 3 },
            self.me.inv.wpn() as u8, self.money, self.nades.len(), self.fx.clouds.len(), a.map_or(-1, |a| a.mag), b.speed(), self.me.inv.punch[0], self.me.inv.punch[1], seen.join(",")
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
        "KeyE" => key::USE,
        "KeyG" | "Digit4" => key::FRAG,
        "KeyF" | "Digit5" => key::SMOKE,
        _ => 0,
    }
}

/// Инвентарь с сервера: [что в руках, основное, пистолет, пауза, перезарядка, разброс, прицел, огонь зажат, прицел зажат].
fn unpack_inv(j: &Json) -> Inventory {
    let ammo = |j: &Json| Some(Ammo { id: Wpn::from_id(j.at(0).str())?, mag: j.at(1).int(), res: j.at(2).int() });
    Inventory {
        cur: match j.at(0).str() {
            "p" => Slot::P,
            "k" => Slot::K,
            _ => Slot::S,
        },
        frag: j.at(9).int(), smoke: j.at(10).int(), kit: j.at(11).truthy(), p: ammo(j.at(1)), s: ammo(j.at(2)), cd: j.at(3).num(), rl: j.at(4).num(),
        sa: j.at(5).num(), sc: j.at(6).truthy(), fh: j.at(7).truthy(), ah: j.at(8).truthy(),
        punch: [j.at(12).num(), j.at(13).num()], streak: j.at(14).num(), right: j.at(15).truthy(),
    }
}
