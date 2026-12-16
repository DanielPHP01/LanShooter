// Оружие: характеристики, магазины, перезарядка, разброс. Разброс детерминированный (id игрока + номер команды),
// поэтому клиент рисует след пули туда же, куда сервер считает попадание.

export const WEAPONS = {
  pistol: { id: 'pistol', name: 'Пистолет «Шмель»', slot: 's', price: 0, dmg: 27, head: 4, legs: 0.75, rate: 0.17, auto: false,
    mag: 12, res: 48, reload: 2.0, base: 0.006, move: 0.035, jump: 0.12, per: 0.014, max: 0.06, recover: 0.12, speed: 1.0,
    pen: 0.5, kick: 0.012, range: 0.88, reward: 300 },
  smg: { id: 'smg', name: 'ПП «Оса»', slot: 'p', price: 1250, dmg: 23, head: 3.5, legs: 0.75, rate: 0.075, auto: true,
    mag: 30, res: 120, reload: 2.3, base: 0.011, move: 0.025, jump: 0.12, per: 0.006, max: 0.065, recover: 0.16, speed: 0.98,
    pen: 0.55, kick: 0.006, range: 0.8, reward: 500 },
  rifle: { id: 'rifle', name: 'Винтовка «Буран»', slot: 'p', price: 2700, dmg: 35, head: 4, legs: 0.75, rate: 0.1, auto: true,
    mag: 30, res: 90, reload: 2.5, base: 0.004, move: 0.07, jump: 0.16, per: 0.0085, max: 0.085, recover: 0.17, speed: 0.9,
    pen: 0.75, kick: 0.009, range: 0.97, reward: 300 },
  sniper: { id: 'sniper', name: 'Снайперская «Сокол»', slot: 'p', price: 4200, dmg: 115, head: 4, legs: 0.75, rate: 1.4, auto: false,
    mag: 5, res: 20, reload: 3.4, base: 0.07, scoped: 0.0007, move: 0.14, jump: 0.25, per: 0.0, max: 0.0, recover: 1, speed: 0.84,
    pen: 0.95, kick: 0.03, range: 0.99, reward: 150, scope: true },
};
export const ARMOR_PRICE = 650;
export const BUY_LIST = [
  { key: '1', item: 'smg' },
  { key: '2', item: 'rifle' },
  { key: '3', item: 'sniper' },
  { key: '4', item: 'armor' },
  { key: '5', item: 'ammo' },
];
export const AMMO_PRICE = 100;

export function newInventory() {
  return { cur: 's', p: null, s: { id: 'pistol', mag: 12, res: 48 }, cd: 0, rl: 0, sa: 0, sc: false, fh: false, ah: false };
}

export function currentDef(inv) {
  const w = inv[inv.cur];
  return w ? WEAPONS[w.id] : WEAPONS.pistol;
}

const DT = 1 / 60;
// Биты повторены здесь, чтобы не было циклического импорта.
const FIRE = 128, RELOAD = 256, ALT = 512, W1 = 1024, W2 = 2048;

function hash01(a, b, salt) {
  let h = Math.imul(a ^ 0x9e3779b9, 0x85ebca6b) ^ Math.imul(b + salt * 0x27d4eb2f, 0xc2b2ae35);
  h ^= h >>> 15; h = Math.imul(h, 0x2c1b3c6d); h ^= h >>> 12; h = Math.imul(h, 0x297a2d39); h ^= h >>> 15;
  return (h >>> 0) / 4294967296;
}

export function aimDir(yaw, pitch) {
  const cp = Math.cos(pitch);
  return [-Math.sin(yaw) * cp, Math.sin(pitch), -Math.cos(yaw) * cp];
}

export function spreadDir(yaw, pitch, spread, id, seq) {
  const f = aimDir(yaw, pitch);
  if (spread <= 0) return f;
  const r = [Math.cos(yaw), 0, -Math.sin(yaw)];
  const u = [r[1] * f[2] - r[2] * f[1], r[2] * f[0] - r[0] * f[2], r[0] * f[1] - r[1] * f[0]];
  const rad = spread * Math.sqrt(hash01(id, seq, 1));
  const ang = 6.2831853 * hash01(id, seq, 2);
  const a = Math.cos(ang) * rad, b = Math.sin(ang) * rad;
  const d = [f[0] + r[0] * a + u[0] * b, f[1] + r[1] * a + u[1] * b, f[2] + r[2] * a + u[2] * b];
  const l = Math.hypot(d[0], d[1], d[2]);
  return [d[0] / l, d[1] / l, d[2] / l];
}

export function currentSpread(p) {
  const inv = p.inv, def = currentDef(inv), b = p.body;
  let s = (def.scope && inv.sc) ? def.scoped : def.base;
  s += inv.sa;
  const sp = Math.hypot(b.vx, b.vz);
  if (!b.g) s += def.jump;
  else if (sp > 1.4) s += def.move * Math.min(1, sp / 5);
  if (b.c && b.g) s *= 0.75;
  return s;
}

// Шаг оружия для одной команды ввода.
export function weaponStep(p, cmd, onFire) {
  const inv = p.inv;
  const k = cmd.k;
  inv.cd = Math.max(0, inv.cd - DT);
  let def = currentDef(inv);
  inv.sa = Math.max(0, inv.sa - def.recover * DT);
  // смена оружия
  let want = null;
  if ((k & W1) && inv.cur !== 'p' && inv.p) want = 'p';
  if ((k & W2) && inv.cur !== 's' && inv.s) want = 's';
  if (want) {
    inv.cur = want; inv.rl = 0; inv.sc = false; inv.cd = Math.max(inv.cd, 0.45); inv.sa = 0;
    def = currentDef(inv);
  }
  const w = inv[inv.cur];
  if (!w) { inv.fh = !!(k & FIRE); return; }
  // прицел
  const alt = !!(k & ALT);
  if (def.scope && alt && !inv.ah && inv.rl <= 0) inv.sc = !inv.sc;
  inv.ah = alt;
  // перезарядка
  if ((k & RELOAD) && inv.rl <= 0 && w.mag < def.mag && w.res > 0) { inv.rl = def.reload; inv.sc = false; }
  if (inv.rl > 0) {
    inv.rl -= DT;
    if (inv.rl <= 0) {
      inv.rl = 0;
      const take = Math.min(def.mag - w.mag, w.res);
      w.mag += take; w.res -= take;
    }
  }
  const fire = !!(k & FIRE);
  if (fire && !p.frozen && inv.cd <= 0 && inv.rl <= 0 && (def.auto || !inv.fh)) {
    if (w.mag <= 0) {
      if (w.res > 0) { inv.rl = def.reload; inv.sc = false; }
      inv.cd = 0.25;
    } else {
      w.mag--;
      inv.cd = def.rate;
      const dir = spreadDir(cmd.yaw, cmd.pitch, currentSpread(p), p.id, cmd.seq);
      if (onFire) onFire(p, cmd, dir, def);
      inv.sa = Math.min(def.max, inv.sa + def.per);
      if (def.scope) inv.sc = false;
      if (w.mag === 0 && w.res > 0) inv.rl = def.reload + def.rate;
    }
  }
  inv.fh = fire;
}

// Сжатая копия инвентаря для сети и обратно.
export function packInv(inv) {
  return [inv.cur, inv.p ? [inv.p.id, inv.p.mag, inv.p.res] : 0, inv.s ? [inv.s.id, inv.s.mag, inv.s.res] : 0,
    +inv.cd.toFixed(4), +inv.rl.toFixed(4), +inv.sa.toFixed(5), inv.sc ? 1 : 0, inv.fh ? 1 : 0, inv.ah ? 1 : 0];
}
export function unpackInv(a) {
  return { cur: a[0], p: a[1] ? { id: a[1][0], mag: a[1][1], res: a[1][2] } : null, s: a[2] ? { id: a[2][0], mag: a[2][1], res: a[2][2] } : null,
    cd: a[3], rl: a[4], sa: a[5], sc: !!a[6], fh: !!a[7], ah: !!a[8] };
}
