// Авторитетная логика матча: игроки, боты, раунды, экономика, попадания с откатом позиций.
import { World, rayBox } from '../shared/world.js';
import { MAP } from '../shared/map_mansion.js';
import { simCmd, newBody, DT, TICK, eyeHeight } from '../shared/movement.js';
import { WEAPONS, newInventory, packInv, ARMOR_PRICE, AMMO_PRICE } from '../shared/weapons.js';
import { Nav } from './nav.js';
import { Bot, BOT_NAMES } from './bots.js';

export const TEAM_NAMES = ['Налётчики', 'Охрана'];
const TEAM_SIZE = 5;
const FREEZE = 5, ROUND = 115, END = 6, OVER = 10, BUY_TIME = 25, WIN_ROUNDS = 8;
const START_MONEY = 800, MAX_MONEY = 10000, WIN_REWARD = 3000, LOSS_BASE = 1400, LOSS_STEP = 500, LOSS_MAX = 2900;
const WPN_CODE = { pistol: 0, smg: 1, rifle: 2, sniper: 3 };

export class Game {
  constructor(log = console.log, dev = false) {
    this.log = log;
    this.dev = dev;
    this.world = new World(MAP.boxes);
    const t0 = Date.now();
    this.nav = new Nav(this.world, MAP.bounds, [...MAP.spawns[0], ...MAP.spawns[1]]);
    this.log(`навигация: ${this.nav.nodes.length} узлов за ${Date.now() - t0} мс`);
    this.players = new Map();
    this.nextId = 1;
    this.phase = 'waiting'; this.phaseT = 0;
    this.round = 0; this.score = [0, 0]; this.lossStreak = [0, 0];
    this.time = 0; this.tickN = 0;
    this.ev = [];
    this.botNameIdx = 0;
    this.rosterDirty = true; this.rosterT = 0; this.pingT = 0;
    for (let t = 0; t < 2; t++) for (let i = 0; i < TEAM_SIZE; i++) this.addBot(t, false);
  }

  get nowMs() { return Math.round(this.time * 1000); }
  humans() { return [...this.players.values()].filter((p) => !p.bot); }
  teamPlayers(t) { return [...this.players.values()].filter((p) => p.team === t); }

  newPlayer(name, team, conn) {
    const p = {
      id: this.nextId++, name, team, conn, bot: null,
      body: newBody(0, -50, 0, 0), inv: newInventory(), alive: false, hp: 0, armor: 0, money: START_MONEY,
      k: 0, d: 0, ping: 0, cmdq: [], lastSeq: 0, hist: [], frozen: true,
    };
    this.players.set(p.id, p);
    this.rosterDirty = true;
    return p;
  }

  addBot(team, alive) {
    const name = 'БОТ ' + BOT_NAMES[this.botNameIdx++ % BOT_NAMES.length];
    const p = this.newPlayer(name, team, null);
    p.bot = new Bot(this, p);
    if (alive) this.spawn(p, this.freeSpawn(team));
    return p;
  }

  freeSpawn(team) {
    const list = MAP.spawns[team];
    const used = this.teamPlayers(team).filter((p) => p.alive);
    for (const s of list) if (!used.some((p) => Math.hypot(p.body.x - s.x, p.body.z - s.z) < 1.2)) return s;
    return list[Math.floor(Math.random() * list.length)];
  }

  spawn(p, s) {
    p.body = newBody(s.x, s.y, s.z, s.yaw);
    p.alive = true; p.hp = 100; p.hist = [];
    p.inv.cd = 0; p.inv.rl = 0; p.inv.sc = false; p.inv.sa = 0;
    if (p.bot) p.bot.onSpawn();
  }

  // ---------- подключения ----------
  join(conn, name, team) {
    name = String(name || 'Игрок').replace(/[<>]/g, '').slice(0, 16) || 'Игрок';
    if (team !== 0 && team !== 1) {
      const h0 = this.teamPlayers(0).filter((p) => !p.bot).length, h1 = this.teamPlayers(1).filter((p) => !p.bot).length;
      team = h0 <= h1 ? 0 : 1;
    }
    if (this.teamPlayers(team).filter((p) => !p.bot).length >= TEAM_SIZE) team = 1 - team;
    if (this.teamPlayers(team).filter((p) => !p.bot).length >= TEAM_SIZE) return null;
    const p = this.newPlayer(name, team, conn);
    this.removeBot(team, p);
    if (this.phase === 'waiting') this.startMatch();
    else if (this.phase === 'freeze') this.spawn(p, this.freeSpawn(team));
    this.log(`+ ${name} (${conn.ip}) → ${TEAM_NAMES[team]}`);
    this.ev.push({ e: 'msg', text: `${name} вошёл за команду «${TEAM_NAMES[team]}»` });
    return p;
  }

  removeBot(team, heir) {
    const bots = this.teamPlayers(team).filter((p) => p.bot);
    if (!bots.length) return;
    bots.sort((a, b) => (a.alive ? 1 : 0) - (b.alive ? 1 : 0));
    const b = bots[0];
    if (heir) heir.money = Math.max(START_MONEY, b.money);
    this.players.delete(b.id);
    this.rosterDirty = true;
  }

  leave(p) {
    if (!this.players.has(p.id)) return;
    this.players.delete(p.id);
    this.log(`- ${p.name}`);
    this.ev.push({ e: 'msg', text: `${p.name} вышел` });
    const bot = this.addBot(p.team, false);
    bot.money = p.money;
    if (this.phase === 'freeze') this.spawn(bot, this.freeSpawn(p.team));
    this.rosterDirty = true;
    if (!this.humans().length) { this.phase = 'waiting'; this.log('игроков нет — ожидание'); }
  }

  changeTeam(p, team) {
    if (team !== 0 && team !== 1 || team === p.team) return;
    if (this.teamPlayers(team).filter((q) => !q.bot).length >= TEAM_SIZE) return;
    const old = p.team;
    if (p.alive && this.phase === 'live') { p.alive = false; p.d++; }
    p.alive = false;
    this.removeBot(team, null);
    p.team = team;
    const bot = this.addBot(old, false);
    bot.money = START_MONEY;
    if (this.phase === 'freeze') { this.spawn(p, this.freeSpawn(team)); this.spawn(bot, this.freeSpawn(old)); }
    this.ev.push({ e: 'msg', text: `${p.name} перешёл в команду «${TEAM_NAMES[team]}»` });
    this.rosterDirty = true;
  }

  onMessage(p, m) {
    if (!m || typeof m !== 'object') return;
    if (m.t === 'c' && Array.isArray(m.c)) {
      for (const c of m.c) {
        if (!Array.isArray(c) || c.length < 5) continue;
        const cmd = { seq: c[0] | 0, k: c[1] | 0, yaw: +c[2] || 0, pitch: Math.max(-1.55, Math.min(1.55, +c[3] || 0)), rt: +c[4] || 0 };
        if (cmd.seq <= p.lastSeq) continue;
        p.cmdq.push(cmd);
      }
      if (p.cmdq.length > 40) { p.cmdq.splice(0, p.cmdq.length - 40); }
    } else if (m.t === 'b') this.buy(p, String(m.i));
    else if (m.t === 'p') p.ping = Math.max(0, Math.min(999, Date.now() - (+m.s || 0)));
    else if (m.t === 'team') this.changeTeam(p, m.team | 0);
    else if (m.t === 'dev' && this.dev && p.alive) {
      // только для проверок (LAN_DEV=1): поставить игрока в точку
      if (m.x !== undefined) Object.assign(p.body, { x: +m.x, y: +m.y, z: +m.z, vx: 0, vy: 0, vz: 0, g: true });
      p.god = !!m.god;
    }
  }

  // ---------- покупки ----------
  canBuy(p) {
    if (!p.alive) return false;
    const elapsed = this.phase === 'freeze' ? 0 : this.phase === 'live' ? ROUND - this.phaseT + FREEZE : 999;
    if (elapsed > BUY_TIME) return false;
    const z = MAP.buyZones[p.team];
    return p.body.x >= z.x0 && p.body.x <= z.x1 && p.body.z >= z.z0 && p.body.z <= z.z1;
  }
  buy(p, item) {
    if (!this.canBuy(p)) return false;
    const inv = p.inv;
    if (WEAPONS[item] && WEAPONS[item].slot === 'p') {
      const def = WEAPONS[item];
      if (p.money < def.price || (inv.p && inv.p.id === item)) return false;
      p.money -= def.price;
      inv.p = { id: item, mag: def.mag, res: def.res };
      inv.cur = 'p'; inv.cd = 0.4; inv.rl = 0; inv.sc = false; inv.sa = 0;
    } else if (item === 'armor') {
      if (p.money < ARMOR_PRICE || p.armor >= 100) return false;
      p.money -= ARMOR_PRICE; p.armor = 100;
    } else if (item === 'ammo') {
      if (p.money < AMMO_PRICE) return false;
      p.money -= AMMO_PRICE;
      for (const s of ['p', 's']) if (inv[s]) inv[s].res = WEAPONS[inv[s].id].res;
    } else return false;
    this.rosterDirty = true;
    return true;
  }

  // ---------- раунды ----------
  startMatch() {
    this.score = [0, 0]; this.lossStreak = [0, 0]; this.round = 0;
    for (const p of this.players.values()) { p.money = START_MONEY; p.k = 0; p.d = 0; p.inv = newInventory(); p.armor = 0; p.alive = false; }
    this.log('новый матч');
    this.startRound();
  }
  startRound() {
    this.round++;
    this.phase = 'freeze'; this.phaseT = FREEZE;
    for (let t = 0; t < 2; t++) {
      const spots = MAP.spawns[t].slice().sort(() => Math.random() - 0.5);
      this.teamPlayers(t).forEach((p, i) => {
        if (!p.alive) { p.inv = newInventory(); p.armor = 0; }
        else { for (const s of ['p', 's']) if (p.inv[s] && p.inv[s].res < WEAPONS[p.inv[s].id].res / 2) p.inv[s].res = WEAPONS[p.inv[s].id].res / 2; }
        this.spawn(p, spots[i % spots.length]);
        if (p.bot) p.bot.buy();
      });
    }
    this.ev.push({ e: 'round', n: this.round });
    this.log(`раунд ${this.round}, счёт ${this.score[0]}:${this.score[1]}`);
    this.rosterDirty = true;
  }
  endRound(w, reason) {
    this.phase = 'end'; this.phaseT = END;
    if (w >= 0) {
      this.score[w]++;
      const l = 1 - w;
      for (const p of this.teamPlayers(w)) p.money = Math.min(MAX_MONEY, p.money + WIN_REWARD);
      const lossPay = Math.min(LOSS_MAX, LOSS_BASE + LOSS_STEP * this.lossStreak[l]);
      for (const p of this.teamPlayers(l)) p.money = Math.min(MAX_MONEY, p.money + lossPay);
      this.lossStreak[l]++; this.lossStreak[w] = 0;
    }
    this.ev.push({ e: 'end', w, reason, sc: this.score.slice() });
    this.log(`раунд ${this.round}: ${w >= 0 ? 'победа ' + TEAM_NAMES[w] : 'ничья'} (${reason}), счёт ${this.score[0]}:${this.score[1]}`);
    if (w >= 0 && this.score[w] >= WIN_ROUNDS) {
      this.phase = 'over'; this.phaseT = OVER;
      this.ev.push({ e: 'over', w, sc: this.score.slice() });
      this.log(`матч окончен: победили ${TEAM_NAMES[w]}`);
    }
    this.rosterDirty = true;
  }

  updatePhase() {
    if (this.phase === 'waiting') return;
    this.phaseT -= DT;
    if (this.phase === 'freeze' && this.phaseT <= 0) { this.phase = 'live'; this.phaseT = ROUND; this.ev.push({ e: 'go' }); }
    else if (this.phase === 'live') {
      const a0 = this.teamPlayers(0).some((p) => p.alive), a1 = this.teamPlayers(1).some((p) => p.alive);
      if (!a0 && !a1) this.endRound(-1, 'всех убили');
      else if (!a0) this.endRound(1, 'налётчики уничтожены');
      else if (!a1) this.endRound(0, 'охрана уничтожена');
      else if (this.phaseT <= 0) this.endRound(1, 'время вышло');
    } else if (this.phase === 'end' && this.phaseT <= 0) this.startRound();
    else if (this.phase === 'over' && this.phaseT <= 0) this.startMatch();
  }

  // ---------- стрельба ----------
  posAt(q, t) {
    const h = q.hist;
    if (!h.length || t >= h[h.length - 1].t) return q.body;
    for (let i = h.length - 1; i > 0; i--) {
      const a = h[i - 1], b = h[i];
      if (a.t <= t) {
        const f = (t - a.t) / Math.max(1, b.t - a.t);
        return { x: a.x + (b.x - a.x) * f, y: a.y + (b.y - a.y) * f, z: a.z + (b.z - a.z) * f, c: f < 0.5 ? a.c : b.c };
      }
    }
    return h[0];
  }

  fire(p, cmd, dir, def) {
    const b = p.body;
    const ox = b.x, oy = b.y + eyeHeight(b), oz = b.z;
    const maxD = 160;
    const wall = this.world.raycast(ox, oy, oz, dir[0], dir[1], dir[2], maxD);
    let best = wall ? wall.t : maxD, victim = null, zone = null;
    const now = this.nowMs;
    const rt = p.bot ? now : Math.max(now - 350, Math.min(now, cmd.rt || now));
    for (const q of this.players.values()) {
      if (q === p || !q.alive || q.team === p.team) continue;
      const pos = this.posAt(q, rt);
      const top = pos.y + (pos.c ? 1.2 : 1.8);
      const hb = [
        ['head', pos.x - 0.17, top - 0.34, pos.z - 0.17, pos.x + 0.17, top, pos.z + 0.17],
        ['body', pos.x - 0.3, pos.y + (pos.c ? 0.45 : 0.85), pos.z - 0.3, pos.x + 0.3, top - 0.34, pos.z + 0.3],
        ['legs', pos.x - 0.26, pos.y, pos.z - 0.26, pos.x + 0.26, pos.y + (pos.c ? 0.45 : 0.85), pos.z + 0.26],
      ];
      for (const [zn, x0, y0, z0, x1, y1, z1] of hb) {
        const t = rayBox(ox, oy, oz, dir[0], dir[1], dir[2], x0, y0, z0, x1, y1, z1, best);
        if (t >= 0 && t < best) { best = t; victim = q; zone = zn; }
      }
    }
    const ex = ox + dir[0] * best, ey = oy + dir[1] * best, ez = oz + dir[2] * best;
    const ev = { e: 'shot', id: p.id, w: WPN_CODE[def.id], o: [r2(ox), r2(oy), r2(oz)], x: [r2(ex), r2(ey), r2(ez)], hp: victim ? 1 : 0 };
    if (!victim && wall) ev.n = [wall.nx, wall.ny, wall.nz];
    this.ev.push(ev);
    for (const q of this.players.values()) if (q.bot && q.alive && q.team !== p.team) q.bot.onSound(ox, oy, oz, p);
    if (victim) this.damage(victim, p, def, zone, best);
  }

  damage(q, a, def, zone, dist) {
    let dmg = def.dmg * (zone === 'head' ? def.head : zone === 'legs' ? def.legs : 1) * Math.pow(def.range, dist / 10);
    if (q.armor > 0 && zone !== 'legs') {
      let hpD = dmg * def.pen, arD = (dmg - hpD) * 0.5;
      if (arD > q.armor) { hpD += (arD - q.armor) * 2; arD = q.armor; }
      q.armor = Math.max(0, Math.round(q.armor - arD));
      dmg = hpD;
    }
    dmg = Math.max(1, Math.round(dmg));
    if (q.god) dmg = 0;
    q.hp -= dmg;
    this.ev.push({ e: 'hit', v: q.id, a: a.id, d: dmg, z: zone === 'head' ? 1 : 0, ax: r2(a.body.x), az: r2(a.body.z) });
    if (q.bot) q.bot.onHurt(a);
    if (q.hp <= 0) this.kill(q, a, def, zone === 'head');
  }

  kill(q, a, def, hs) {
    q.hp = 0; q.alive = false; q.d++;
    q.inv = newInventory(); q.armor = 0;
    if (a && a !== q && a.team !== q.team) { a.k++; a.money = Math.min(MAX_MONEY, a.money + def.reward); }
    this.ev.push({ e: 'kill', k: a ? a.id : 0, v: q.id, w: WPN_CODE[def.id], hs: hs ? 1 : 0 });
    this.rosterDirty = true;
  }

  // ---------- такт ----------
  tick() {
    this.time += DT; this.tickN++;
    this.updatePhase();
    const frozen = this.phase === 'freeze' || this.phase === 'waiting';
    const onFire = (p, cmd, dir, def) => this.fire(p, cmd, dir, def);
    for (const p of this.players.values()) {
      p.frozen = frozen;
      if (p.bot) {
        if (this.phase === 'waiting') continue;
        if (!p.alive) continue;
        const cmd = p.bot.think();
        simCmd(this.world, p, cmd, onFire);
      } else {
        let n = 0;
        while (p.cmdq.length && n < 4) {
          const cmd = p.cmdq.shift();
          if (p.alive) simCmd(this.world, p, cmd, onFire);
          p.lastSeq = cmd.seq;
          n++;
        }
      }
    }
    const now = this.nowMs;
    for (const p of this.players.values()) {
      if (!p.alive) continue;
      p.hist.push({ t: now, x: p.body.x, y: p.body.y, z: p.body.z, c: p.body.c });
      if (p.hist.length > 40) p.hist.shift();
    }
    if (this.tickN % 2 === 0) this.broadcast();
    this.rosterT += DT; this.pingT += DT;
    if (this.pingT > 1) { this.pingT = 0; for (const p of this.humans()) p.conn.send({ t: 'p', s: Date.now() }); }
    if (this.rosterDirty || this.rosterT > 1) this.sendRoster();
  }

  sendRoster() {
    this.rosterDirty = false; this.rosterT = 0;
    const l = [...this.players.values()].map((p) => [p.id, p.name, p.team, p.bot ? 1 : 0, p.k, p.d, p.ping, p.alive ? 1 : 0, p.money]);
    const msg = JSON.stringify({ t: 'r', l, tn: TEAM_NAMES });
    for (const p of this.humans()) p.conn.send(msg);
  }

  broadcast() {
    const pl = [];
    for (const p of this.players.values()) {
      const b = p.body, inv = p.inv;
      const w = inv[inv.cur];
      const flags = (p.alive ? 1 : 0) | (b.c ? 2 : 0) | (b.g ? 4 : 0) | (inv.sc ? 8 : 0) | (inv.rl > 0 ? 16 : 0);
      pl.push([p.id, r2(b.x), r3(b.y), r2(b.z), r3(b.yaw), r3(b.pitch), flags, w ? WPN_CODE[w.id] : 0, p.team]);
    }
    const common = { t: 's', st: this.nowMs, ph: this.phase, pt: Math.max(0, Math.round(this.phaseT * 10) / 10), rn: this.round, sc: this.score, pl, ev: this.ev };
    this.ev = [];
    for (const p of this.humans()) {
      const b = p.body;
      const me = {
        q: p.lastSeq, b: [b.x, b.y, b.z, b.vx, b.vy, b.vz, b.g ? 1 : 0, b.c ? 1 : 0, b.jh ? 1 : 0],
        i: packInv(p.inv), hp: p.hp, ar: p.armor, m: p.money, al: p.alive ? 1 : 0, fz: p.frozen ? 1 : 0, bz: this.canBuy(p) ? 1 : 0,
      };
      p.conn.send(JSON.stringify({ ...common, me }));
    }
  }
}

const r2 = (v) => Math.round(v * 100) / 100;
const r3 = (v) => Math.round(v * 1000) / 1000;
export { TICK };
