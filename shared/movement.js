// Движение от первого лица. Детерминированный шаг 1/60 с, один код на клиенте (предсказание) и сервере.
import { WEAPONS, weaponStep } from './weapons.js';

export const TICK = 60;
export const DT = 1 / TICK;
export const HW = 0.33;          // половина ширины игрока
export const STAND_H = 1.8;
export const CROUCH_H = 1.2;
export const EYE_STAND = 1.62;
export const EYE_CROUCH = 1.04;
export const STEP = 0.45;        // высота ступеньки, на которую заходим без прыжка
const GRAVITY = 20;
const JUMP_V = 6.3;
const RUN_SPEED = 5.2;
const FRICTION = 7;
const STOP_SPEED = 1.6;
const ACCEL = 9;
const AIR_ACCEL = 1.6;
const EPS = 0.002;

// Биты команды ввода
export const K = { F: 1, B: 2, L: 4, R: 8, JUMP: 16, CROUCH: 32, WALK: 64, FIRE: 128, RELOAD: 256, ALT: 512, W1: 1024, W2: 2048 };

export function newBody(x, y, z, yaw) {
  return { x, y, z, vx: 0, vy: 0, vz: 0, g: true, c: false, jh: false, yaw, pitch: 0 };
}

export const eyeHeight = (b) => (b.c ? EYE_CROUCH : EYE_STAND);
export const bodyHeight = (b) => (b.c ? CROUCH_H : STAND_H);

const list = [];

function blocked(w, x, y, z, h) {
  return w.overlap(x - HW, y, z - HW, x + HW, y + h, z + HW);
}

// Пробуем опуститься на пол не глубже maxDrop. true — стоим на полу.
function settleDown(w, b, maxDrop, h) {
  list.length = 0;
  w.overlap(b.x - HW, b.y - maxDrop, b.z - HW, b.x + HW, b.y + 0.001, b.z + HW, list);
  let top = -Infinity;
  for (const q of list) if (q.y1 <= b.y + 0.001 && q.y1 > top) top = q.y1;
  if (top === -Infinity) return false;
  b.y = top;
  void h;
  return true;
}

function moveHoriz(w, b, axis, delta, h) {
  if (delta === 0) return;
  const nx = axis === 0 ? b.x + delta : b.x;
  const nz = axis === 2 ? b.z + delta : b.z;
  if (!blocked(w, nx, b.y, nz, h)) { b.x = nx; b.z = nz; return; }
  // ступенька
  if (b.g && !blocked(w, nx, b.y + STEP, nz, h) && !blocked(w, b.x, b.y + STEP, b.z, h)) {
    const oy = b.y;
    b.x = nx; b.z = nz; b.y = oy + STEP;
    if (!settleDown(w, b, STEP + 0.01, h)) b.y = oy;
    return;
  }
  // упираемся в стену
  list.length = 0;
  w.overlap(nx - HW, b.y, nz - HW, nx + HW, b.y + h, nz + HW, list);
  if (axis === 0) {
    let lim = nx;
    for (const q of list) lim = delta > 0 ? Math.min(lim, q.x0 - HW - EPS) : Math.max(lim, q.x1 + HW + EPS);
    b.x = delta > 0 ? Math.max(b.x, Math.min(nx, lim)) : Math.min(b.x, Math.max(nx, lim));
    b.vx = 0;
  } else {
    let lim = nz;
    for (const q of list) lim = delta > 0 ? Math.min(lim, q.z0 - HW - EPS) : Math.max(lim, q.z1 + HW + EPS);
    b.z = delta > 0 ? Math.max(b.z, Math.min(nz, lim)) : Math.min(b.z, Math.max(nz, lim));
    b.vz = 0;
  }
}

// Один шаг тела. cmd: {k, yaw, pitch}. speedMul — множитель скорости от оружия. frozen — фаза закупки.
export function moveBody(w, b, cmd, speedMul, frozen) {
  const k = frozen ? 0 : cmd.k;
  b.yaw = cmd.yaw; b.pitch = cmd.pitch;
  // присед
  if (k & K.CROUCH) {
    if (!b.c) b.c = true;
  } else if (b.c) {
    if (!blocked(w, b.x, b.y, b.z, STAND_H)) b.c = false;
  }
  const h = bodyHeight(b);
  let fm = 0, sm = 0;
  if (k & K.F) fm += 1;
  if (k & K.B) fm -= 1;
  if (k & K.R) sm += 1;
  if (k & K.L) sm -= 1;
  const sy = Math.sin(b.yaw), cy = Math.cos(b.yaw);
  // вперёд = (-sin, -cos), вправо = (cos, -sin)
  let wx = -sy * fm + cy * sm, wz = -cy * fm - sy * sm;
  const wl = Math.hypot(wx, wz);
  let wishSpeed = 0;
  if (wl > 0) {
    wx /= wl; wz /= wl;
    wishSpeed = RUN_SPEED * speedMul;
    if (b.c) wishSpeed *= 0.36;
    else if (k & K.WALK) wishSpeed *= 0.52;
  }
  if (b.g) {
    const sp = Math.hypot(b.vx, b.vz);
    if (sp > 0) {
      const drop = Math.max(sp, STOP_SPEED) * FRICTION * DT;
      const ns = Math.max(0, sp - drop) / sp;
      b.vx *= ns; b.vz *= ns;
    }
    accelerate(b, wx, wz, wishSpeed, ACCEL);
    if ((k & K.JUMP) && !b.jh && !b.c) {
      b.vy = JUMP_V; b.g = false;
    }
  } else {
    accelerate(b, wx, wz, Math.min(wishSpeed, 1.2), AIR_ACCEL * 8);
  }
  b.jh = !!(k & K.JUMP);
  if (frozen) { b.vx = 0; b.vz = 0; }
  if (!b.g) b.vy -= GRAVITY * DT;

  moveHoriz(w, b, 0, b.vx * DT, h);
  moveHoriz(w, b, 2, b.vz * DT, h);

  if (!b.g || b.vy > 0) {
    const ny = b.y + b.vy * DT;
    list.length = 0;
    w.overlap(b.x - HW, Math.min(ny, b.y), b.z - HW, b.x + HW, Math.max(ny, b.y) + h, b.z + HW, list);
    if (list.length === 0) { b.y = ny; b.g = false; }
    else if (b.vy <= 0) {
      let top = -Infinity;
      for (const q of list) if (q.y1 <= b.y + 0.01 && q.y1 > top) top = q.y1;
      if (top > -Infinity) { b.y = top; b.vy = 0; b.g = true; }
      else { b.y = ny; }
    } else {
      let bot = Infinity;
      for (const q of list) if (q.y0 >= b.y + h - 0.01 && q.y0 < bot) bot = q.y0;
      if (bot < Infinity) { b.y = Math.min(ny, bot - h - EPS); b.vy = 0; } else b.y = ny;
    }
  } else {
    // стоим: проверяем опору и спускаемся по лестнице
    if (!settleDown(w, b, STEP + 0.02, h)) { b.g = false; }
    else b.vy = 0;
  }
  if (b.y < -20) { b.y = 0; b.vy = 0; }
}

function accelerate(b, wx, wz, wishSpeed, accel) {
  if (wishSpeed <= 0) return;
  const cur = b.vx * wx + b.vz * wz;
  const add = wishSpeed - cur;
  if (add <= 0) return;
  const as = Math.min(accel * DT * wishSpeed, add);
  b.vx += as * wx; b.vz += as * wz;
}

// Полный шаг игрока: движение + оружие. onFire(p, cmd, dir) вызывается при выстреле.
export function simCmd(w, p, cmd, onFire) {
  const wpn = p.inv && p.inv[p.inv.cur];
  const def = wpn ? WEAPONS[wpn.id] : null;
  const mul = def ? def.speed * (p.inv.sc ? 0.75 : 1) : 1;
  moveBody(w, p.body, cmd, mul, p.frozen);
  if (p.inv) weaponStep(p, cmd, onFire);
}
