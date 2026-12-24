//! Движение от первого лица. Детерминированный шаг 1/60 с, один код в браузере (предсказание) и на сервере.
use crate::hypot2;
use crate::weapons::{weapon_step, Fire, Inventory};
use crate::world::World;

pub const TICK: f64 = 60.0;
pub const DT: f64 = 1.0 / TICK;
/// Половина ширины игрока.
pub const HW: f64 = 0.33;
pub const STAND_H: f64 = 1.8;
pub const CROUCH_H: f64 = 1.2;
pub const EYE_STAND: f64 = 1.62;
pub const EYE_CROUCH: f64 = 1.04;
/// Высота ступеньки, на которую заходим без прыжка.
pub const STEP: f64 = 0.45;
/// Числа движения как в шутерах конца девяностых: юнит — дюйм, рост игрока 72 юнита.
const UNIT: f64 = 0.0254;
const GRAVITY: f64 = 800.0 * UNIT;
/// Скорость прыжка на 45 юнитов вверх: √(2·800·45).
const JUMP_V: f64 = 268.328 * UNIT;
pub const RUN_SPEED: f64 = 250.0 * UNIT;
const FRICTION: f64 = 4.0;
const STOP_SPEED: f64 = 75.0 * UNIT;
const ACCEL: f64 = 5.0;
const AIR_ACCEL: f64 = 10.0;
/// В воздухе разгоняемся только до этой скорости вдоль желаемого направления: отсюда повороты в прыжке.
const AIR_CAP: f64 = 30.0 * UNIT;
const DUCK_SPEED: f64 = 0.333;
const WALK_SPEED: f64 = 0.52;
/// Быстрее этого (в долях обычного бега) распрыжкой не разогнаться.
const BUNNY_MAX: f64 = 1.2;
/// Усталость после прыжка, с: пока не прошла, на земле тормозит, а следующий прыжок ниже.
const TIRED: f64 = 1.3158;
/// Присев в прыжке, поджимаем ноги на столько: так запрыгивают на ящики.
pub const TUCK: f64 = 0.42;
/// Быстрее этого стрелять неточно: перед выстрелом надо остановиться или идти шагом.
pub const STEADY: f64 = 140.0 * UNIT;
const EPS: f64 = 0.002;

/// Биты команды ввода.
pub mod key {
    pub const F: u32 = 1;
    pub const B: u32 = 2;
    pub const L: u32 = 4;
    pub const R: u32 = 8;
    pub const JUMP: u32 = 16;
    pub const CROUCH: u32 = 32;
    pub const WALK: u32 = 64;
    pub const FIRE: u32 = 128;
    pub const RELOAD: u32 = 256;
    pub const ALT: u32 = 512;
    pub const W1: u32 = 1024;
    pub const W2: u32 = 2048;
    pub const W3: u32 = 4096;
    /// Бросить гранату и дымовую шашку.
    pub const FRAG: u32 = 8192;
    pub const SMOKE: u32 = 16384;
    /// Заложить или обезвредить заряд.
    pub const USE: u32 = 32768;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Cmd {
    pub seq: i32,
    pub k: u32,
    pub yaw: f64,
    pub pitch: f64,
    /// Время мира, которое игрок видел на экране (для отката целей), мс.
    pub rt: f64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Body {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub vx: f64,
    pub vy: f64,
    pub vz: f64,
    /// Стоит на полу.
    pub g: bool,
    /// Присел.
    pub c: bool,
    /// Прыжок был зажат на прошлом шаге.
    pub jh: bool,
    /// Сколько ещё длится усталость после прыжка, с.
    pub tired: f64,
    /// С какой скоростью приземлился на этом шаге (0 — не приземлялся).
    pub land: f64,
    pub yaw: f64,
    pub pitch: f64,
}
impl Body {
    pub fn new(x: f64, y: f64, z: f64, yaw: f64) -> Body {
        Body { x, y, z, yaw, g: true, ..Body::default() }
    }
    pub fn eye_height(&self) -> f64 {
        if self.c { EYE_CROUCH } else { EYE_STAND }
    }
    pub fn height(&self) -> f64 {
        if self.c { CROUCH_H } else { STAND_H }
    }
    pub fn eye(&self) -> [f64; 3] {
        [self.x, self.y + self.eye_height(), self.z]
    }
    pub fn speed(&self) -> f64 {
        hypot2(self.vx, self.vz)
    }
}

/// Всё, что нужно для шага игрока и на сервере, и в предсказании клиента.
#[derive(Clone, Debug)]
pub struct Sim {
    pub id: i32,
    pub body: Body,
    pub inv: Inventory,
    /// Фаза подготовки: можно смотреть и закупаться, но не ходить и не стрелять.
    pub frozen: bool,
}

fn blocked(w: &World, x: f64, y: f64, z: f64, h: f64) -> bool {
    w.overlaps([x - HW, y, z - HW], [x + HW, y + h, z + HW])
}

/// Опускаемся на пол не глубже max_drop. true — стоим на полу.
fn settle_down(w: &World, b: &mut Body, max_drop: f64) -> bool {
    let mut top = f64::NEG_INFINITY;
    w.each_overlap([b.x - HW, b.y - max_drop, b.z - HW], [b.x + HW, b.y + 0.001, b.z + HW], |q| {
        if q.y1 <= b.y + 0.001 && q.y1 > top {
            top = q.y1;
        }
        false
    });
    if top == f64::NEG_INFINITY {
        return false;
    }
    b.y = top;
    true
}

fn move_horiz(w: &World, b: &mut Body, along_x: bool, delta: f64, h: f64) {
    if delta == 0.0 {
        return;
    }
    let nx = if along_x { b.x + delta } else { b.x };
    let nz = if along_x { b.z } else { b.z + delta };
    if !blocked(w, nx, b.y, nz, h) {
        b.x = nx;
        b.z = nz;
        return;
    }
    // ступенька
    if b.g && !blocked(w, nx, b.y + STEP, nz, h) && !blocked(w, b.x, b.y + STEP, b.z, h) {
        let oy = b.y;
        b.x = nx;
        b.z = nz;
        b.y = oy + STEP;
        if !settle_down(w, b, STEP + 0.01) {
            b.y = oy;
        }
        return;
    }
    // упираемся в стену: встаём вплотную к ближайшей
    let mut lim = if along_x { nx } else { nz };
    w.each_overlap([nx - HW, b.y, nz - HW], [nx + HW, b.y + h, nz + HW], |q| {
        let (lo, hi) = if along_x { (q.x0, q.x1) } else { (q.z0, q.z1) };
        lim = if delta > 0.0 { lim.min(lo - HW - EPS) } else { lim.max(hi + HW + EPS) };
        false
    });
    let (pos, vel) = if along_x { (&mut b.x, &mut b.vx) } else { (&mut b.z, &mut b.vz) };
    *pos = if delta > 0.0 { pos.max(lim) } else { pos.min(lim) };
    *vel = 0.0;
}

/// Разгон вдоль (wx, wz): не больше step за шаг и не быстрее cap в эту сторону.
fn accelerate(b: &mut Body, wx: f64, wz: f64, cap: f64, step: f64) {
    let add = cap - (b.vx * wx + b.vz * wz);
    if cap > 0.0 && add > 0.0 {
        let s = step.min(add);
        b.vx += s * wx;
        b.vz += s * wz;
    }
}

/// Присед на земле опускает голову, в воздухе — поджимает ноги.
fn duck(w: &World, b: &mut Body, want: bool) {
    if want && !b.c {
        b.c = true;
        if !b.g && !blocked(w, b.x, b.y + TUCK, b.z, CROUCH_H) {
            b.y += TUCK;
        }
    } else if !want && b.c {
        // встаём, только если есть место; в воздухе ноги сначала опускаются
        let y = if b.g { b.y } else { b.y - TUCK };
        if !blocked(w, b.x, y, b.z, STAND_H) {
            b.c = false;
            b.y = y;
        }
    }
}

/// Один шаг тела. speed_mul — множитель скорости от оружия.
pub fn move_body(w: &World, b: &mut Body, cmd: &Cmd, speed_mul: f64, frozen: bool) {
    let k = if frozen { 0 } else { cmd.k };
    b.yaw = cmd.yaw;
    b.pitch = cmd.pitch;
    b.land = 0.0;
    b.tired = (b.tired - DT).max(0.0);
    duck(w, b, k & key::CROUCH != 0);
    let h = b.height();
    let axis = |plus: u32, minus: u32| ((k & plus != 0) as i32 - (k & minus != 0) as i32) as f64;
    let (fm, sm) = (axis(key::F, key::B), axis(key::R, key::L));
    let (sy, cy) = b.yaw.sin_cos();
    // вперёд = (-sin, -cos), вправо = (cos, -sin)
    let (mut wx, mut wz) = (-sy * fm + cy * sm, -cy * fm - sy * sm);
    let wl = hypot2(wx, wz);
    let top = RUN_SPEED * speed_mul;
    let mut wish = 0.0;
    if fm != 0.0 || sm != 0.0 {
        wx /= wl;
        wz /= wl;
        wish = top * if b.c { DUCK_SPEED } else if k & key::WALK != 0 { WALK_SPEED } else { 1.0 };
    }
    // прыжок раньше трения: кто прыгнул в миг приземления, скорости не теряет
    if b.g && k & key::JUMP != 0 && !b.jh {
        let sp = b.speed();
        if sp > top * BUNNY_MAX {
            let f = top * BUNNY_MAX / sp * 0.8;
            b.vx *= f;
            b.vz *= f;
        }
        b.vy = JUMP_V * (1.0 - 0.19 * b.tired);
        b.tired = TIRED;
        b.g = false;
    }
    b.jh = k & key::JUMP != 0;
    if b.g {
        let sp = b.speed();
        if sp > 0.0 {
            // множитель усталости в оригинале — за кадр при 100 кадрах в секунду
            let tired = (1.0 - 0.19 * b.tired).powf(DT * 100.0);
            let ns = (sp - sp.max(STOP_SPEED) * FRICTION * DT).max(0.0) / sp * tired;
            b.vx *= ns;
            b.vz *= ns;
        }
        accelerate(b, wx, wz, wish, ACCEL * DT * wish);
    } else {
        accelerate(b, wx, wz, wish.min(AIR_CAP), AIR_ACCEL * DT * wish);
    }
    if frozen {
        b.vx = 0.0;
        b.vz = 0.0;
    }
    // тяжесть половинами до и после шага: высота прыжка не зависит от частоты тактов
    if !b.g {
        b.vy -= GRAVITY * DT * 0.5;
    }

    let (dx, dz) = (b.vx * DT, b.vz * DT);
    move_horiz(w, b, true, dx, h);
    move_horiz(w, b, false, dz, h);

    if !b.g || b.vy > 0.0 {
        let ny = b.y + b.vy * DT;
        let (mut any, mut top, mut bot) = (false, f64::NEG_INFINITY, f64::INFINITY);
        w.each_overlap([b.x - HW, ny.min(b.y), b.z - HW], [b.x + HW, ny.max(b.y) + h, b.z + HW], |q| {
            any = true;
            if q.y1 <= b.y + 0.01 && q.y1 > top {
                top = q.y1;
            }
            if q.y0 >= b.y + h - 0.01 && q.y0 < bot {
                bot = q.y0;
            }
            false
        });
        if !any {
            b.y = ny;
            b.g = false;
        } else if b.vy <= 0.0 {
            if top > f64::NEG_INFINITY {
                b.y = top;
                b.land = -b.vy;
                b.vy = 0.0;
                b.g = true;
            } else {
                b.y = ny;
            }
        } else if bot < f64::INFINITY {
            b.y = ny.min(bot - h - EPS);
            b.vy = 0.0;
        } else {
            b.y = ny;
        }
        if !b.g {
            b.vy -= GRAVITY * DT * 0.5;
        }
    } else if settle_down(w, b, STEP + 0.02) {
        b.vy = 0.0;
    } else {
        b.g = false;
    }
    if b.y < -20.0 {
        b.y = 0.0;
        b.vy = 0.0;
    }
}

/// Полный шаг игрока: движение и оружие. Возвращает выстрел, если он случился.
pub fn sim_cmd(w: &World, p: &mut Sim, cmd: &Cmd) -> Option<Fire> {
    let mul = p.inv.speed_mul();
    move_body(w, &mut p.body, cmd, mul, p.frozen);
    weapon_step(p, cmd)
}
