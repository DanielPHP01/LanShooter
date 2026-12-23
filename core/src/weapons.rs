//! Оружие: характеристики, магазины, перезарядка, разброс. Разброс детерминированный (номер игрока и номер
//! команды), поэтому клиент рисует след пули туда же, куда сервер считает попадание.
use crate::movement::{key, Body, Cmd, Sim, DT};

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
    pub kick: f64,
    pub range: f64,
    pub reward: i32,
    /// Сколько дробин в выстреле и как широко они расходятся.
    pub pellets: usize,
    pub cone: f64,
    /// Ближний бой: докуда достаёт удар, м. 0 — это огнестрел.
    pub reach: f64,
}
const BASE: Def = Def {
    id: "", name: "", short: "", price: 0, dmg: 0.0, head: 1.0, legs: 1.0, rate: 1.0, auto: false, mag: 0, res: 0, reload: 1.0, base: 0.0,
    scoped: None, mv: 0.0, jump: 0.0, per: 0.0, max: 0.0, recover: 1.0, speed: 1.0, pen: 0.5, kick: 0.0, range: 1.0, reward: 300, pellets: 1,
    cone: 0.0, reach: 0.0,
};

pub static DEFS: [Def; 6] = [
    Def { id: "pistol", name: "Пистолет «Шмель»", short: "«Шмель»", price: 0, dmg: 27.0, head: 4.0, legs: 0.75, rate: 0.17, auto: false,
        mag: 12, res: 48, reload: 2.0, base: 0.006, scoped: None, mv: 0.035, jump: 0.12, per: 0.014, max: 0.06, recover: 0.12,
        speed: 1.0, pen: 0.5, kick: 0.012, range: 0.88, reward: 300, ..BASE },
    Def { id: "smg", name: "ПП «Оса»", short: "«Оса»", price: 1250, dmg: 23.0, head: 3.5, legs: 0.75, rate: 0.075, auto: true,
        mag: 30, res: 120, reload: 2.3, base: 0.011, scoped: None, mv: 0.025, jump: 0.12, per: 0.006, max: 0.065, recover: 0.16,
        speed: 0.98, pen: 0.55, kick: 0.006, range: 0.8, reward: 500, ..BASE },
    Def { id: "rifle", name: "Винтовка «Буран»", short: "«Буран»", price: 2700, dmg: 35.0, head: 4.0, legs: 0.75, rate: 0.1, auto: true,
        mag: 30, res: 90, reload: 2.5, base: 0.004, scoped: None, mv: 0.07, jump: 0.16, per: 0.0085, max: 0.085, recover: 0.17,
        speed: 0.9, pen: 0.75, kick: 0.009, range: 0.97, reward: 300, ..BASE },
    Def { id: "sniper", name: "Снайперская «Сокол»", short: "«Сокол»", price: 4200, dmg: 115.0, head: 4.0, legs: 0.75, rate: 1.4, auto: false,
        mag: 5, res: 20, reload: 3.4, base: 0.07, scoped: Some(0.0007), mv: 0.14, jump: 0.25, per: 0.0, max: 0.0, recover: 1.0,
        speed: 0.84, pen: 0.95, kick: 0.03, range: 0.99, reward: 150, ..BASE },
    Def { id: "shotgun", name: "Дробовик «Кувалда»", short: "«Кувалда»", price: 1700, dmg: 15.0, head: 2.0, legs: 0.75, rate: 0.85, auto: false,
        mag: 7, res: 28, reload: 2.8, base: 0.012, mv: 0.015, jump: 0.05, recover: 0.5, speed: 0.95, pen: 0.5, kick: 0.028, range: 0.55,
        reward: 600, pellets: 9, cone: 0.055, ..BASE },
    Def { id: "poker", name: "Кочерга", short: "кочерга", dmg: 50.0, head: 1.6, legs: 0.8, rate: 0.55, speed: 1.06, pen: 0.85, reward: 900,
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
}
impl Default for Inventory {
    fn default() -> Self {
        Inventory { cur: Slot::S, p: None, s: Some(Ammo::full(Wpn::Pistol)), cd: 0.0, rl: 0.0, sa: 0.0, sc: false, fh: false, ah: false, frag: 0, smoke: 0, kit: false }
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
    } else if sp > 1.4 {
        s += def.mv * (sp / 5.0).min(1.0);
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
    inv.cd = (inv.cd - DT).max(0.0);
    inv.sa = (inv.sa - inv.def().recover * DT).max(0.0);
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
            let take = (def.mag - w.mag).min(w.res);
            w.mag += take;
            w.res -= take;
        }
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
            let dirs = (0..def.pellets as u32).map(|i| spread_dir(cmd.yaw, cmd.pitch, spread, p.id, cmd.seq, i * 2)).collect();
            shot = Some(Fire { wpn: w.id, dirs });
            inv.sa = def.max.min(inv.sa + def.per);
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
