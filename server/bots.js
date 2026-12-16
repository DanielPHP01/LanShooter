// Простые боты: идут по маршрутам (налётчики) или держат точки (охрана), видят врага лучом, реагируют с задержкой,
// целятся с ошибкой и стреляют очередями. Под конец раунда идут искать оставшихся врагов.
import { K, eyeHeight } from '../shared/movement.js';
import { WEAPONS } from '../shared/weapons.js';
import { MAP } from '../shared/map_mansion.js';

export const BOT_NAMES = ['Арслан', 'Бакыт', 'Нурлан', 'Эрмек', 'Тимур', 'Азамат', 'Данияр', 'Кубат', 'Мирлан', 'Улан',
  'Айбек', 'Санжар', 'Эльдар', 'Руслан', 'Марат', 'Чингиз'];

const TAU = Math.PI * 2;
const wrap = (a) => { a %= TAU; if (a > Math.PI) a -= TAU; if (a < -Math.PI) a += TAU; return a; };
const rnd = (a, b) => a + Math.random() * (b - a);

export class Bot {
  constructor(game, p) {
    this.g = game; this.p = p; this.seq = 0;
    this.skill = rnd(0.45, 0.9);
    this.reset();
  }
  reset() {
    this.path = null; this.pi = 0; this.goal = null; this.repathT = 0;
    this.target = null; this.react = 0; this.lostT = 0; this.lastSeen = null;
    this.alert = null; this.hurtT = 0;
    this.stuckT = 0; this.stuckN = 0; this.lastPos = null; this.unstickT = 0; this.unstickDir = 1;
    this.burst = 0; this.pause = 0; this.semi = false; this.altPrev = false;
    this.aimOff = [0, 0]; this.aimHead = false; this.strafeT = 0; this.strafeDir = 1; this.crouchFight = false;
    this.mode = 'route'; this.route = null; this.wp = 0; this.hold = null; this.holdUntil = 0;
  }
  onSpawn() {
    this.reset();
    this.yaw = this.p.body.yaw; this.pitch = 0;
    if (this.p.team === 0) {
      this.route = MAP.routes[Math.floor(Math.random() * MAP.routes.length)];
      this.mode = 'route'; this.wp = 0;
    } else {
      const taken = new Set(this.g.teamPlayers(1).filter((q) => q.bot && q.bot !== this && q.bot.hold).map((q) => q.bot.hold));
      const free = MAP.holds.filter((h) => !taken.has(h));
      this.hold = free[Math.floor(Math.random() * free.length)] || MAP.holds[0];
      this.mode = 'hold'; this.holdUntil = rnd(20, 55);
    }
  }
  buy() {
    const p = this.p, g = this.g;
    const m = () => p.money;
    if (!p.inv.p) {
      if (m() >= 4200 + 650 && Math.random() < 0.18) { g.buy(p, 'sniper'); }
      else if (m() >= 2700 + 650) g.buy(p, 'rifle');
      else if (m() >= 1250 + 650) g.buy(p, 'smg');
      else if (m() >= 2700 && Math.random() < 0.5) g.buy(p, 'rifle');
    }
    if (p.armor < 100 && m() >= 650 && (g.round > 1 || Math.random() < 0.5)) g.buy(p, 'armor');
  }
  onSound(x, y, z, src) {
    const b = this.p.body;
    if (this.target) return;
    if (Math.hypot(x - b.x, z - b.z) > 30) return;
    this.alert = { x, y: y, z, t: 2.5, who: src };
  }
  onHurt(a) {
    this.hurtT = 1.5;
    if (!this.target || !this.target.alive) this.alert = { x: a.body.x, y: a.body.y + 1.4, z: a.body.z, t: 3, who: a };
  }

  enemies() { return [...this.g.players.values()].filter((q) => q.alive && q.team !== this.p.team); }

  perceive() {
    const b = this.p.body, w = this.g.world;
    const ey = b.y + eyeHeight(b);
    const fx = -Math.sin(this.yaw), fz = -Math.cos(this.yaw);
    let best = null, bestD = Infinity;
    for (const q of this.enemies()) {
      const qb = q.body;
      const dx = qb.x - b.x, dz = qb.z - b.z, d = Math.hypot(dx, dz, qb.y - b.y);
      if (d > 75) continue;
      const wide = this.hurtT > 0 || q === this.target || d < 4;
      if (!wide && (dx * fx + dz * fz) / Math.max(0.01, Math.hypot(dx, dz)) < 0.25) continue;
      const hy = qb.y + (qb.c ? 1.0 : 1.55), cy = qb.y + (qb.c ? 0.7 : 1.1);
      if (!w.visible(b.x, ey, b.z, qb.x, hy, qb.z) && !w.visible(b.x, ey, b.z, qb.x, cy, qb.z)) continue;
      if (d < bestD) { bestD = d; best = q; }
    }
    if (best) {
      if (best !== this.target) {
        this.target = best;
        this.react = rnd(0.22, 0.4) + (1 - this.skill) * 0.3;
        const e = 0.09 * (1.2 - this.skill);
        this.aimOff = [rnd(-e, e), rnd(-e, e) * 0.6];
        this.aimHead = Math.random() < 0.15 + 0.35 * this.skill;
        this.crouchFight = Math.random() < 0.3;
      }
      this.lostT = 0;
      this.lastSeen = { x: best.body.x, y: best.body.y, z: best.body.z };
    } else if (this.target) {
      this.lostT += 0.1;
      if (this.lostT > 1.2) {
        this.target = null;
        if (this.lastSeen) { this.goal = this.lastSeen; this.path = null; this.mode = 'search'; this.searchT = 6; }
      }
    }
  }

  setGoal(x, y, z) {
    this.goal = { x, y, z };
    this.path = null;
  }

  planGoal() {
    const g = this.g;
    if (g.phase === 'live' && g.phaseT < 50 && this.mode !== 'hunt-late') {
      this.mode = 'hunt-late';
    }
    if (this.mode === 'hunt-late') {
      if (!this.goal || this.repathT <= 0) {
        const en = this.enemies();
        if (en.length) { const q = en[Math.floor(Math.random() * en.length)]; this.setGoal(q.body.x, q.body.y, q.body.z); }
        this.repathT = 4;
      }
      return;
    }
    if (this.mode === 'search') {
      if (this.searchT <= 0 || this.arrived()) { this.mode = this.p.team === 0 ? 'route' : 'hunt'; this.goal = null; }
      else return;
    }
    if (this.mode === 'route') {
      if (!this.goal) {
        const pt = this.route[Math.min(this.wp, this.route.length - 1)];
        this.setGoal(pt[0], pt[1], pt[2]);
      } else if (this.arrived()) {
        this.wp++;
        if (this.wp >= this.route.length) { this.mode = 'hunt'; this.goal = null; }
        else { const pt = this.route[this.wp]; this.setGoal(pt[0], pt[1], pt[2]); }
      }
    }
    if (this.mode === 'hold') {
      const elapsed = g.phase === 'live' ? 115 - g.phaseT : 0;
      if (elapsed > this.holdUntil) { this.mode = 'hunt'; this.goal = null; }
      else if (!this.goal) this.setGoal(this.hold.p[0], this.hold.p[1], this.hold.p[2]);
    }
    if (this.mode === 'hunt' && (!this.goal || this.arrived())) {
      const pts = this.p.team === 0 ? MAP.holds.map((h) => h.p) : MAP.routes.flat();
      const pt = pts[Math.floor(Math.random() * pts.length)];
      this.setGoal(pt[0], pt[1], pt[2]);
    }
  }

  arrived() {
    if (!this.goal) return true;
    const b = this.p.body;
    return Math.hypot(this.goal.x - b.x, this.goal.z - b.z) < 1.2 && Math.abs(this.goal.y - b.y) < 1.5;
  }

  ensurePath() {
    if (!this.goal) { this.path = null; return; }
    if (this.path && this.repathT > 0) return;
    const b = this.p.body, nav = this.g.nav;
    const a = nav.nearest(b.x, b.y, b.z), t = nav.nearest(this.goal.x, this.goal.y, this.goal.z);
    this.path = nav.path(a, t) || null;
    this.pi = 0;
    this.repathT = this.mode === 'hunt-late' ? 4 : 12;
  }

  canWalkDirect(pt) {
    const b = this.p.body, w = this.g.world;
    if (Math.abs(pt.y - b.y) > 0.3) return false;
    const dx = pt.x - b.x, dz = pt.z - b.z, l = Math.hypot(dx, dz);
    if (l < 0.01) return true;
    const px = -dz / l * 0.34, pz = dx / l * 0.34;
    for (const s of [-1, 1]) for (const h of [0.5, 1.4]) {
      if (!w.visible(b.x + px * s, b.y + h, b.z + pz * s, pt.x + px * s, pt.y + h, pt.z + pz * s)) return false;
    }
    return true;
  }

  think() {
    const g = this.g, p = this.p, b = p.body, dt = 1 / 60;
    const heavy = (g.tickN + p.id) % 6 === 0;
    this.repathT -= dt; this.hurtT -= dt; if (this.searchT) this.searchT -= dt;
    if (heavy && g.phase !== 'freeze') this.perceive();
    if (this.target && !this.target.alive) this.target = null;
    let k = 0;
    const inv = p.inv, w = inv[inv.cur], def = WEAPONS[w ? w.id : 'pistol'];

    // оружие
    if (inv.p && inv.cur !== 'p' && (inv.p.mag + inv.p.res) > 0) k |= K.W1;
    else if (inv.cur === 'p' && inv.p && inv.p.mag + inv.p.res === 0) k |= K.W2;
    if (w && w.mag === 0 && w.res > 0) k |= K.RELOAD;
    if (!this.target && w && w.mag < def.mag * 0.5 && w.res > 0 && heavy) k |= K.RELOAD;

    let look = null, moveTo = null;
    if (g.phase !== 'freeze') this.planGoal();

    if (this.target) {
      const tb = this.target.body;
      const aimY = tb.y + (this.aimHead ? (tb.c ? 1.02 : 1.6) : (tb.c ? 0.75 : 1.2));
      look = { x: tb.x, y: aimY, z: tb.z };
      this.react -= dt;
      this.aimOff[0] *= Math.exp(-2.2 * dt * (0.5 + this.skill));
      this.aimOff[1] *= Math.exp(-2.2 * dt * (0.5 + this.skill));
      const dist = Math.hypot(tb.x - b.x, tb.z - b.z);
      // уклонение
      this.strafeT -= dt;
      if (this.strafeT <= 0) { this.strafeT = rnd(0.4, 1.1); this.strafeDir = Math.random() < 0.5 ? -1 : 1; }
      if (!def.scope && dist > 4 && this.skill > 0.55) k |= this.strafeDir > 0 ? K.R : K.L;
      if (this.crouchFight && dist > 12 && !def.scope) k |= K.CROUCH;
      if (dist < 3) k |= K.B;
    } else if (this.alert && this.alert.t > 0) {
      this.alert.t -= dt;
      look = { x: this.alert.x, y: this.alert.y, z: this.alert.z };
      if (this.mode === 'hold' && this.alert.t < 0.5 && Math.random() < 0.02) { this.mode = 'search'; this.searchT = 6; this.setGoal(this.alert.x, this.alert.y - 1.4, this.alert.z); }
    }

    const holding = this.mode === 'hold' && this.arrived();
    if (!this.target && g.phase !== 'freeze' && !holding) {
      this.ensurePath();
      if (this.path) {
        while (this.pi < this.path.length) {
          const n = this.path[this.pi];
          if (Math.hypot(n.x - b.x, n.z - b.z) < 0.45 && Math.abs(n.y - b.y) < 0.8) this.pi++; else break;
        }
        if (heavy) {
          for (let j = Math.min(this.pi + 6, this.path.length - 1); j > this.pi; j--) {
            let flat = true;
            for (let q = this.pi; q <= j; q++) if (Math.abs(this.path[q].y - b.y) > 0.3) { flat = false; break; }
            if (flat && this.canWalkDirect(this.path[j])) { this.pi = j; break; }
          }
        }
        if (this.pi < this.path.length) moveTo = this.path[this.pi];
        else this.path = null;
      }
    }
    if (holding && !look) look = { x: this.hold.look[0], y: this.hold.look[1] + 1.4, z: this.hold.look[2] };

    // поворот
    const ey = b.y + eyeHeight(b);
    let wantYaw = this.yaw, wantPitch = 0;
    if (look) {
      wantYaw = Math.atan2(-(look.x - b.x), -(look.z - b.z)) + this.aimOff[0];
      wantPitch = Math.atan2(look.y - ey, Math.hypot(look.x - b.x, look.z - b.z)) + this.aimOff[1];
    } else if (moveTo) {
      wantYaw = Math.atan2(-(moveTo.x - b.x), -(moveTo.z - b.z));
      wantPitch = 0;
    }
    const turn = (this.target ? 9 : 5) * (0.6 + this.skill * 0.6) * dt;
    const dy = wrap(wantYaw - this.yaw);
    this.yaw = wrap(this.yaw + Math.max(-turn, Math.min(turn, dy)));
    this.pitch += Math.max(-turn, Math.min(turn, wantPitch - this.pitch));

    // стрельба
    if (this.target && this.react <= 0 && g.phase === 'live') {
      const err = Math.abs(wrap(wantYaw - this.aimOff[0] - this.yaw)) + Math.abs(wantPitch - this.aimOff[1] - this.pitch);
      const tb = this.target.body;
      const dist = Math.hypot(tb.x - b.x, tb.z - b.z);
      const tol = def.scope ? 0.02 : Math.max(0.04, 0.6 / Math.max(1, dist));
      if (def.scope && !inv.sc && dist > 7 && inv.cd <= 0) {
        if (!this.altPrev) k |= K.ALT;
      } else if (err < tol + Math.hypot(...this.aimOff)) {
        if (def.auto) {
          if (this.burst > 0) { k |= K.FIRE; this.burst -= dt; }
          else { this.pause -= dt; if (this.pause <= 0) { this.burst = dist > 22 ? rnd(0.12, 0.25) : rnd(0.35, 0.7); this.pause = dist > 22 ? rnd(0.25, 0.45) : rnd(0.15, 0.3); } }
        } else {
          this.semi = !this.semi;
          if (this.semi && inv.cd <= 0) k |= K.FIRE;
        }
      }
    }
    this.altPrev = !!(k & K.ALT);

    // движение к точке
    if (moveTo) {
      const dx = moveTo.x - b.x, dz = moveTo.z - b.z, l = Math.hypot(dx, dz) || 1;
      const fx = -Math.sin(this.yaw), fz = -Math.cos(this.yaw), rx = Math.cos(this.yaw), rz = -Math.sin(this.yaw);
      const f = (dx * fx + dz * fz) / l, r = (dx * rx + dz * rz) / l;
      if (f > 0.38) k |= K.F; else if (f < -0.38) k |= K.B;
      if (r > 0.38) k |= K.R; else if (r < -0.38) k |= K.L;
      if (this.alert && this.alert.t > 0 && this.p.team === 1) k |= K.WALK;
    }
    // застревание
    if (moveTo || (k & (K.F | K.B | K.L | K.R))) {
      this.stuckT += dt;
      if (this.stuckT > 1) {
        const moved = this.lastPos ? Math.hypot(b.x - this.lastPos.x, b.z - this.lastPos.z) : 9;
        this.lastPos = { x: b.x, z: b.z }; this.stuckT = 0;
        if (moved < 0.35 && moveTo) {
          this.stuckN++;
          this.unstickT = 0.5; this.unstickDir = Math.random() < 0.5 ? -1 : 1;
          if (this.stuckN >= 3) { this.path = null; this.repathT = 0; this.stuckN = 0; if (this.mode === 'route') this.wp++; this.goal = null; }
        } else this.stuckN = 0;
      }
    }
    if (this.unstickT > 0) { this.unstickT -= dt; k |= K.JUMP | (this.unstickDir > 0 ? K.R : K.L); }

    this.seq++;
    return { seq: this.seq, k, yaw: this.yaw, pitch: this.pitch, rt: 0 };
  }
}
