//! Оружие: характеристики, магазины, перезарядка, разброс. Разброс детерминированный (номер игрока и номер
//! команды), поэтому клиент рисует след пули туда же, куда сервер считает попадание. Отдача уводит ствол вверх и вбок
//! по одному и тому же закону, пуля летит туда, куда увело: очередь можно выучить и компенсировать мышью.
use crate::movement::{key, Body, Cmd, Sim, DT, STEADY};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Wpn {
    Pistol = 0,
    Smg = 1,
    Rifle = 2,
    Sniper = 3,
    Shotgun = 4,
    /// Кочерга от камина: всегда с собой, патронов не просит.
    Poker = 5,
}

pub struct Def {
    pub id: &'static str,
    pub name: &'static str,
    /// Короткое имя для ленты убийств.
    pub short: &'static str,
    pub price: i32,
    pub dmg: f64,
    pub head: f64,
    pub legs: f64,
    pub rate: f64,
    pub auto: bool,
    pub mag: i32,
    pub res: i32,
    pub reload: f64,
    pub base: f64,
    /// Разброс с прицелом; None — прицела нет.
    pub scoped: Option<f64>,
    pub mv: f64,
    pub jump: f64,
    pub per: f64,
    pub max: f64,
    pub recover: f64,
    pub speed: f64,
    pub pen: f64,
    pub kick: Kick,
    pub range: f64,
    pub reward: i32,
    /// Сколько дробин в выстреле и как широко они расходятся.
    pub pellets: usize,
    pub cone: f64,
    /// Ближний бой: докуда достаёт удар, м. 0 — это огнестрел.
    pub reach: f64,
    /// Заряжается по одному патрону; стрельба прерывает зарядку. reload — время на патрон.
    pub shells: bool,
}
/// Отдача в градусах: первый выстрел и прибавка за каждый следующий, потолок, и в среднем раз во сколько выстрелов
/// ствол начинает вести в другую сторону (0 — не ведёт).
#[derive(Clone, Copy, Debug)]
pub struct Kick {
    pub up: f64,
    pub side: f64,
    pub up_add: f64,
    pub side_add: f64,
    pub up_max: f64,
    pub side_max: f64,
    pub flip: f64,
}
const fn kick(up: f64, side: f64, up_add: f64, side_add: f64, up_max: f64, side_max: f64, flip: f64) -> Kick {
    Kick { up, side, up_add, side_add, up_max, side_max, flip }
}
const BASE: Def = Def {
    id: "", name: "", short: "", price: 0, dmg: 0.0, head: 1.0, legs: 1.0, rate: 1.0, auto: false, mag: 0, res: 0, reload: 1.0, base: 0.0,
    scoped: None, mv: 0.0, jump: 0.0, per: 0.0, max: 0.0, recover: 1.0, speed: 1.0, pen: 0.5, kick: kick(0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0), range: 1.0,
    reward: 300, pellets: 1, cone: 0.0, reach: 0.0, shells: false,
};

pub static DEFS: [Def; 6] = [
    Def { id: "pistol", name: "Пистолет «Шмель»", short: "«Шмель»", price: 0, dmg: 27.0, head: 4.0, legs: 0.75, rate: 0.15, auto: false,
        mag: 12, res: 48, reload: 2.0, base: 0.005, scoped: None, mv: 0.03, jump: 0.12, per: 0.014, max: 0.06, recover: 0.16,
        speed: 1.0, pen: 0.5, kick: kick(1.9, 0.0, 0.0, 0.0, 6.0, 0.0, 0.0), range: 0.88, reward: 300, ..BASE },
    Def { id: "smg", name: "ПП «Оса»", short: "«Оса»", price: 1250, dmg: 23.0, head: 3.5, legs: 0.75, rate: 0.075, auto: true,
        mag: 30, res: 120, reload: 2.4, base: 0.008, scoped: None, mv: 0.012, jump: 0.1, per: 0.0016, max: 0.024, recover: 0.1,
        speed: 1.0, pen: 0.55, kick: kick(0.55, 0.28, 0.1, 0.03, 3.6, 1.6, 8.0), range: 0.8, reward: 500, ..BASE },
    Def { id: "rifle", name: "Винтовка «Буран»", short: "«Буран»", price: 2700, dmg: 35.0, head: 4.0, legs: 0.75, rate: 0.1, auto: true,
        mag: 30, res: 90, reload: 2.5, base: 0.003, scoped: None, mv: 0.045, jump: 0.16, per: 0.0018, max: 0.022, recover: 0.09,
        speed: 0.884, pen: 0.75, kick: kick(1.0, 0.36, 0.18, 0.04, 5.8, 1.8, 8.0), range: 0.97, reward: 300, ..BASE },
    Def { id: "sniper", name: "Снайперская «Сокол»", short: "«Сокол»", price: 4200, dmg: 115.0, head: 4.0, legs: 0.75, rate: 1.4, auto: false,
        mag: 5, res: 20, reload: 3.4, base: 0.07, scoped: Some(0.0007), mv: 0.14, jump: 0.25, per: 0.0, max: 0.0, recover: 1.0,
        speed: 0.84, pen: 0.95, kick: kick(2.2, 0.0, 0.0, 0.0, 4.0, 0.0, 0.0), range: 0.99, reward: 150, ..BASE },
    Def { id: "shotgun", name: "Дробовик «Кувалда»", short: "«Кувалда»", price: 1700, dmg: 15.0, head: 2.0, legs: 0.75, rate: 0.88, auto: false,
        mag: 7, res: 28, reload: 0.5, base: 0.012, mv: 0.015, jump: 0.05, recover: 0.5, speed: 0.92, pen: 0.5,
        kick: kick(4.6, 0.0, 0.0, 0.0, 7.0, 0.0, 0.0), range: 0.55, reward: 600, pellets: 9, cone: 0.055, shells: true, ..BASE },
    Def { id: "poker", name: "Кочерга", short: "кочерга", dmg: 50.0, head: 1.6, legs: 0.8, rate: 0.55, speed: 1.0, pen: 0.85, reward: 900,
        reach: 2.0, ..BASE },
];
pub const ALL_WPN: [Wpn; 6] = [Wpn::Pistol, Wpn::Smg, Wpn::Rifle, Wpn::Sniper, Wpn::Shotgun, Wpn::Poker];
pub const ARMOR_PRICE: i32 = 650;
pub const AMMO_PRICE: i32 = 100;
pub const FRAG_PRICE: i32 = 300;
pub const SMOKE_PRICE: i32 = 300;
pub const KIT_PRICE: i32 = 400;
pub const MAX_FRAG: i32 = 2;
pub const MAX_SMOKE: i32 = 1;

impl Wpn {
    pub fn def(self) -> &'static Def {
        &DEFS[self as usize]
    }
    pub fn from_id(id: &str) -> Option<Wpn> {
        ALL_WPN.into_iter().find(|w| w.def().id == id)
    }
    pub fn from_code(c: i32) -> Option<Wpn> {
        ALL_WPN.get(usize::try_from(c).ok()?).copied()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Slot {
    /// Основное оружие.
    P,
    /// Пистолет.
    S,
    /// Кочерга.
    K,
}
#[derive(Clone, Copy, Debug)]
pub struct Ammo {
    pub id: Wpn,
    pub mag: i32,
    pub res: i32,
}
impl Ammo {
    pub fn full(id: Wpn) -> Ammo {
        Ammo { id, mag: id.def().mag, res: id.def().res }
    }
}

#[derive(Clone, Debug)]
pub struct Inventory {
    pub cur: Slot,
    pub p: Option<Ammo>,
    pub s: Option<Ammo>,
    /// Пауза до следующего выстрела.
    pub cd: f64,
    /// Осталось перезаряжаться.
    pub rl: f64,
    /// Накопленный разброс от стрельбы.
    pub sa: f64,
    /// Смотрит в прицел.
    pub sc: bool,
    pub fh: bool,
    pub ah: bool,
    pub frag: i32,
    pub smoke: i32,
    /// Набор для разминирования.
    pub kit: bool,
    /// Куда отдача увела ствол: вверх и вправо, градусы.
    pub punch: [f64; 2],
    /// Сколько выстрелов подряд сделано: чем больше, тем сильнее отдача.
    pub streak: f64,
    /// Сейчас ведёт вправо.
    pub right: bool,
}
impl Default for Inventory {
    fn default() -> Self {
        Inventory { cur: Slot::S, p: None, s: Some(Ammo::full(Wpn::Pistol)), cd: 0.0, rl: 0.0, sa: 0.0, sc: false, fh: false, ah: false, frag: 0, smoke: 0, kit: false,
            punch: [0.0; 2], streak: 0.0, right: false }
    }
}
impl Inventory {
    /// Патроны того, что в руках; у кочерги их нет.
    pub fn ammo(&self) -> Option<Ammo> {
        match self.cur {
            Slot::P => self.p,
            Slot::S => self.s,
            Slot::K => None,
        }
    }
    fn set_ammo(&mut self, a: Ammo) {
        match self.cur {
            Slot::P => self.p = Some(a),
            Slot::S => self.s = Some(a),
            Slot::K => {}
        }
    }
    pub fn wpn(&self) -> Wpn {
        match self.cur {
            Slot::K => Wpn::Poker,
            _ => self.ammo().map_or(Wpn::Pistol, |a| a.id),
        }
    }
    pub fn def(&self) -> &'static Def {
        self.wpn().def()
    }
    pub fn speed_mul(&self) -> f64 {
        self.def().speed * if self.sc { 0.75 } else { 1.0 }
    }
    pub fn give_primary(&mut self, w: Wpn) {
        self.p = Some(Ammo::full(w));
        self.cur = Slot::P;
        self.cd = 0.4;
        self.rl = 0.0;
        self.sc = false;
        self.sa = 0.0;
    }
    /// Отдача после выстрела; seq — номер команды, чтобы сервер и клиент получили одно и то же.
    fn recoil(&mut self, k: &Kick, id: i32, seq: i32) {
        self.streak = (self.streak + 1.0).min(15.0);
        let n = self.streak - 1.0;
        self.punch[0] = (self.punch[0] + k.up + k.up_add * n).min(k.up_max.max(k.up));
        if k.side > 0.0 {
            let side = k.side + k.side_add * n;
            self.punch[1] = (self.punch[1] + if self.right { side } else { -side }).clamp(-k.side_max, k.side_max);
            if hash01(id, seq, 77) * k.flip < 1.0 {
                self.right = !self.right;
            }
        }
    }
    /// Ствол возвращается: чем дальше увело, тем быстрее.
    fn settle(&mut self) {
        let l = crate::hypot2(self.punch[0], self.punch[1]);
        if l > 0.0 {
            let k = (l - (10.0 + l * 0.5) * DT).max(0.0) / l;
            self.punch = self.punch.map(|v| v * k);
        }
    }
    /// Куда на самом деле смотрит ствол.
    pub fn aim(&self, yaw: f64, pitch: f64) -> [f64; 2] {
        [yaw - self.punch[1].to_radians(), (pitch + self.punch[0].to_radians()).min(1.55)]
    }
}

/// Хэш (номер игрока, номер команды, соль) в [0, 1).
pub fn hash01(a: i32, b: i32, salt: u32) -> f64 {
    let mut h = (a as u32 ^ 0x9e3779b9).wrapping_mul(0x85ebca6b) ^ (b as u32).wrapping_add(salt.wrapping_mul(0x27d4eb2f)).wrapping_mul(0xc2b2ae35);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a2d39);
    h ^= h >> 15;
    h as f64 / 4294967296.0
}

pub fn aim_dir(yaw: f64, pitch: f64) -> [f64; 3] {
    let cp = pitch.cos();
    [-yaw.sin() * cp, pitch.sin(), -yaw.cos() * cp]
}

pub fn spread_dir(yaw: f64, pitch: f64, spread: f64, id: i32, seq: i32, salt: u32) -> [f64; 3] {
    let f = aim_dir(yaw, pitch);
    if spread <= 0.0 {
        return f;
    }
    let r = [yaw.cos(), 0.0, -yaw.sin()];
    let u = [r[1] * f[2] - r[2] * f[1], r[2] * f[0] - r[0] * f[2], r[0] * f[1] - r[1] * f[0]];
    let rad = spread * hash01(id, seq, salt + 1).sqrt();
    let (sin, cos) = (6.2831853 * hash01(id, seq, salt + 2)).sin_cos();
    let (a, b) = (cos * rad, sin * rad);
    let d = [f[0] + r[0] * a + u[0] * b, f[1] + r[1] * a + u[1] * b, f[2] + r[2] * a + u[2] * b];
    let l = crate::hypot3(d[0], d[1], d[2]);
    [d[0] / l, d[1] / l, d[2] / l]
}

pub fn current_spread(inv: &Inventory, b: &Body) -> f64 {
    let def = inv.def();
    let mut s = match def.scoped {
        Some(v) if inv.sc => v,
        _ => def.base,
    };
    s += inv.sa;
    let sp = b.speed();
    if !b.g {
        s += def.jump;
    } else if sp > STEADY {
        s += def.mv;
    }
    if b.c && b.g {
        s *= 0.75;
    }
    s
}

#[derive(Clone, Debug)]
pub struct Fire {
    pub wpn: Wpn,
    /// Куда полетела каждая дробина; у обычного оружия она одна.
    pub dirs: Vec<[f64; 3]>,
}

/// Шаг оружия для одной команды ввода.
pub fn weapon_step(p: &mut Sim, cmd: &Cmd) -> Option<Fire> {
    let inv = &mut p.inv;
    let k = cmd.k;
    inv.cd -= DT;
    // остаток округления не должен стоить лишнего такта
    if inv.cd < 1e-6 {
        inv.cd = 0.0;
    }
    inv.settle();
    // смена оружия
    let mut want = None;
    if k & key::W1 != 0 && inv.cur != Slot::P && inv.p.is_some() {
        want = Some(Slot::P);
    }
    if k & key::W2 != 0 && inv.cur != Slot::S && inv.s.is_some() {
        want = Some(Slot::S);
    }
    if k & key::W3 != 0 && inv.cur != Slot::K {
        want = Some(Slot::K);
    }
    if let Some(s) = want {
        inv.cur = s;
        inv.rl = 0.0;
        inv.sc = false;
        inv.cd = inv.cd.max(0.45);
        inv.sa = 0.0;
    }
    let def = inv.def();
    let fire = k & key::FIRE != 0;
    if inv.cd <= 0.0 {
        // точность возвращается только в паузе между очередями
        inv.sa = (inv.sa - def.recover * DT).max(0.0);
        if !fire {
            inv.streak = (inv.streak - 20.0 * DT).max(0.0);
        }
    }
    if inv.cur == Slot::K {
        let hit = fire && !p.frozen && inv.cd <= 0.0;
        if hit {
            inv.cd = def.rate;
        }
        (inv.fh, inv.ah) = (fire, k & key::ALT != 0);
        return hit.then(|| Fire { wpn: Wpn::Poker, dirs: vec![aim_dir(cmd.yaw, cmd.pitch)] });
    }
    let Some(mut w) = inv.ammo() else {
        inv.fh = fire;
        return None;
    };
    // прицел
    let alt = k & key::ALT != 0;
    if def.scoped.is_some() && alt && !inv.ah && inv.rl <= 0.0 {
        inv.sc = !inv.sc;
    }
    inv.ah = alt;
    // перезарядка
    if k & key::RELOAD != 0 && inv.rl <= 0.0 && w.mag < def.mag && w.res > 0 {
        inv.rl = def.reload;
        inv.sc = false;
    }
    if inv.rl > 0.0 {
        inv.rl -= DT;
        if inv.rl <= 0.0 {
            inv.rl = 0.0;
            let take = (def.mag - w.mag).min(w.res).min(if def.shells { 1 } else { def.mag });
            w.mag += take;
            w.res -= take;
            if def.shells && w.mag < def.mag && w.res > 0 {
                inv.rl = def.reload;
            }
        }
    }
    if def.shells && fire && !inv.fh && w.mag > 0 {
        inv.rl = 0.0;
    }
    let mut shot = None;
    if fire && !p.frozen && inv.cd <= 0.0 && inv.rl <= 0.0 && (def.auto || !inv.fh) {
        if w.mag <= 0 {
            if w.res > 0 {
                inv.rl = def.reload;
                inv.sc = false;
            }
            inv.cd = 0.25;
        } else {
            w.mag -= 1;
            inv.cd = def.rate;
            let spread = current_spread(inv, &p.body) + def.cone;
            let [yaw, pitch] = inv.aim(cmd.yaw, cmd.pitch);
            let dirs = (0..def.pellets as u32).map(|i| spread_dir(yaw, pitch, spread, p.id, cmd.seq, i * 2)).collect();
            shot = Some(Fire { wpn: w.id, dirs });
            inv.sa = def.max.min(inv.sa + def.per);
            inv.recoil(&def.kick, p.id, cmd.seq);
            if def.scoped.is_some() {
                inv.sc = false;
            }
            if w.mag == 0 && w.res > 0 {
                inv.rl = def.reload + def.rate;
            }
        }
    }
    inv.set_ammo(w);
    inv.fh = fire;
    shot
}
