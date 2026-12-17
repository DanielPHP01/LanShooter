// Клиент «Особняк 5×5»: отрисовка, ввод, предсказание своего движения и сглаживание чужих игроков.
import * as THREE from 'three';
import { MAP } from '../shared/map_mansion.js';
import { World } from '../shared/world.js';
import { simCmd, newBody, DT, K, eyeHeight } from '../shared/movement.js';
import { WEAPONS, newInventory, unpackInv, currentSpread, BUY_LIST } from '../shared/weapons.js';
import { lightLevel } from '../shared/mapgeom.js';
import { buildWorldMeshes } from './world_mesh.js';
import { Actor, ViewModel } from './models.js';
import { loadModels } from './assets.js';
import { Fx } from './fx.js';
import { Sfx } from './audio.js';
import { Hud, WPN_BY_CODE } from './hud.js';

THREE.ColorManagement.enabled = false;
const params = new URLSearchParams(location.search);
const TEST = params.has('test');
const INTERP = 100; // мс задержки отрисовки чужих игроков
const SCALES = { low: 0.5, med: 0.75, high: 1 };

const $ = (id) => document.getElementById(id);
const settings = Object.assign({ name: '', team: -1, quality: 'auto', sens: 1, vol: 0.6 }, JSON.parse(localStorage.getItem('osobnyak.settings') || '{}'));
const saveSettings = () => localStorage.setItem('osobnyak.settings', JSON.stringify(settings));

// ---------- рендер ----------
const canvas = $('view');
const renderer = new THREE.WebGLRenderer({ canvas, antialias: false, powerPreference: 'high-performance', stencil: false });
renderer.outputColorSpace = THREE.LinearSRGBColorSpace;
renderer.autoClear = false;
let renderScale = settings.quality === 'auto' ? 1 : SCALES[settings.quality] || 1;
function applySize() {
  renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 1) * renderScale);
  renderer.setSize(window.innerWidth, window.innerHeight, false);
  camera.aspect = window.innerWidth / window.innerHeight; camera.updateProjectionMatrix();
  vm.cam.aspect = camera.aspect; vm.cam.updateProjectionMatrix();
}
const scene = new THREE.Scene();
scene.fog = new THREE.Fog(new THREE.Color(0.8, 0.83, 0.84), 48, 250);   // дымка у горизонта, как в небе
const camera = new THREE.PerspectiveCamera(72, 1, 0.05, 600);
camera.rotation.order = 'YXZ';
const vm = new ViewModel();
const fx = new Fx(scene);
const sfx = new Sfx(); sfx.setVolume(settings.vol);
const hud = new Hud();
const world = new World(MAP.boxes);
window.addEventListener('resize', applySize);

// ---------- состояние ----------
const S = {
  ws: null, connected: false, myId: 0, team: 0,
  me: { id: 0, body: newBody(0, 0, -42, Math.PI), inv: newInventory(), frozen: true },
  alive: false, hp: 100, armor: 0, money: 800, canBuy: false,
  phase: 'waiting', phaseT: 0, score: [0, 0], round: 0,
  pending: [], seq: 0, outbox: [], acc: 0, prev: { x: 0, y: 0, z: 0 }, smooth: { x: 0, y: 0, z: 0 }, eye: 1.62,
  snaps: [], offset: null,
  roster: [], byId: new Map(), teamNames: ['Налётчики', 'Охрана'],
  actors: new Map(), interp: new Map(),
  yaw: Math.PI, pitch: 0, keys: new Set(), mouse: [false, false, false], impulse: 0, lastSlot: 's',
  specId: 0, playing: false, locked: false, buy: false, mdx: 0, mdy: 0, stepT: 0, wasRl: false, clickT: 0,
  testKeys: 0,
};

// ---------- мир ----------
$('loading').classList.remove('hidden');
let worldInfo = null;
setTimeout(async () => {
  await loadModels();
  worldInfo = await buildWorldMeshes(MAP, world, scene);
  $('loading').classList.add('hidden');
  applySize();
  menuInit();
  renderer.setAnimationLoop(frame);
}, 30);

// ---------- меню ----------
function menuInit() {
  $('inName').value = params.get('name') || settings.name || ('Игрок' + Math.floor(Math.random() * 900 + 100));
  const teamBtns = [...document.querySelectorAll('#menu .team')];
  const selTeam = (t) => { settings.team = t; teamBtns.forEach((b) => b.classList.toggle('sel', +b.dataset.team === t)); };
  selTeam(params.has('team') ? +params.get('team') : settings.team);
  teamBtns.forEach((b) => { b.onclick = () => selTeam(+b.dataset.team); });
  $('inQuality').value = settings.quality; $('inQuality2').value = settings.quality;
  $('btnPlay').onclick = () => play();
  $('inSens').value = settings.sens; $('sensVal').textContent = (+settings.sens).toFixed(2);
  $('inSens').oninput = (e) => { settings.sens = +e.target.value; $('sensVal').textContent = settings.sens.toFixed(2); saveSettings(); };
  $('inVol').value = settings.vol;
  $('inVol').oninput = (e) => { settings.vol = +e.target.value; sfx.setVolume(settings.vol); saveSettings(); };
  const qChange = (e) => { settings.quality = e.target.value; renderScale = settings.quality === 'auto' ? 1 : SCALES[settings.quality]; applySize(); saveSettings(); };
  $('inQuality').onchange = qChange; $('inQuality2').onchange = qChange;
  $('btnResume').onclick = () => lock();
  $('btnTeam0').onclick = () => { send({ t: 'team', team: 0 }); lock(); };
  $('btnTeam1').onclick = () => { send({ t: 'team', team: 1 }); lock(); };
  if (params.has('auto')) play();
}

function play() {
  settings.name = $('inName').value.trim() || 'Игрок';
  settings.quality = $('inQuality').value;
  renderScale = settings.quality === 'auto' ? 1 : SCALES[settings.quality];
  applySize();
  saveSettings();
  sfx.init();
  $('menuMsg').textContent = 'Подключение…';
  connect();
  lock();
}

function lock() {
  if (TEST) { $('pause').classList.add('hidden'); return; }
  const p = canvas.requestPointerLock && canvas.requestPointerLock({ unadjustedMovement: true });
  if (p && p.catch) p.catch(() => { canvas.requestPointerLock(); });
}
document.addEventListener('pointerlockchange', () => {
  S.locked = document.pointerLockElement === canvas;
  if (S.playing) $('pause').classList.toggle('hidden', S.locked || TEST);
  if (!S.locked) { S.keys.clear(); S.mouse = [false, false, false]; }
});
canvas.addEventListener('click', () => { if (S.playing && !S.locked) lock(); });

// ---------- сеть ----------
function send(o) { if (S.ws && S.ws.readyState === 1) S.ws.send(JSON.stringify(o)); }
function connect() {
  if (S.ws) S.ws.close();
  const ws = new WebSocket(`${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/ws`);
  S.ws = ws;
  ws.onopen = () => send({ t: 'join', name: settings.name, team: settings.team });
  ws.onmessage = (ev) => { let m; try { m = JSON.parse(ev.data); } catch { return; } onMsg(m); };
  ws.onclose = () => {
    if (S.ws !== ws) return;
    S.connected = false; S.playing = false;
    hud.show(false);
    $('pause').classList.add('hidden');
    $('menu').classList.remove('hidden');
    $('menuMsg').textContent = 'Соединение с сервером потеряно.';
    if (document.pointerLockElement) document.exitPointerLock();
  };
}

function onMsg(m) {
  if (m.t === 's') onSnap(m);
  else if (m.t === 'p') send({ t: 'p', s: m.s });
  else if (m.t === 'r') {
    S.roster = m.l.map((a) => ({ id: a[0], name: a[1], team: a[2], bot: a[3], k: a[4], d: a[5], ping: a[6], alive: a[7], money: a[8] }));
    S.byId = new Map(S.roster.map((r) => [r.id, r]));
    if (m.tn) S.teamNames = m.tn;
    const meR = S.byId.get(S.myId);
    if (meR && meR.team !== S.team) { S.team = meR.team; vm.setTeam(S.team); }
  } else if (m.t === 'w') {
    S.myId = m.id; S.me.id = m.id; S.team = m.team; S.connected = true; S.playing = true;
    vm.setTeam(m.team);
    $('menu').classList.add('hidden');
    $('menuMsg').textContent = '';
    hud.show(true);
    hud.center(`Вы за команду «${S.teamNames[m.team]}»<small>${m.team === 0 ? 'Задача: уничтожить охрану особняка' : 'Задача: удержать особняк до конца раунда'}</small>`, 4);
  } else if (m.t === 'full') { $('menuMsg').textContent = 'Сервер заполнен: 10 живых игроков уже в игре.'; }
}

function onSnap(s) {
  const now = performance.now();
  const off = s.st - now;
  S.offset = S.offset === null ? off : S.offset + (off - S.offset) * (off > S.offset ? 0.2 : 0.03);
  const pl = new Map();
  for (const a of s.pl) pl.set(a[0], a);
  S.snaps.push({ t: s.st, pl });
  if (S.snaps.length > 40) S.snaps.shift();
  S.phase = s.ph; S.phaseT = s.pt; S.score = s.sc; S.round = s.rn;
  S.phaseT0 = now;
  for (const e of s.ev) onEvent(e);
  const m = s.me;
  if (!m) return;
  const wasAlive = S.alive;
  S.alive = !!m.al; S.hp = m.hp; S.armor = m.ar; S.money = m.m; S.canBuy = !!m.bz;
  const b = S.me.body;
  const before = { x: b.x, y: b.y, z: b.z };
  b.x = m.b[0]; b.y = m.b[1]; b.z = m.b[2]; b.vx = m.b[3]; b.vy = m.b[4]; b.vz = m.b[5]; b.g = !!m.b[6]; b.c = !!m.b[7]; b.jh = !!m.b[8];
  S.me.inv = unpackInv(m.i); S.me.frozen = !!m.fz;
  S.pending = S.pending.filter((c) => c.seq > m.q);
  if (S.alive) for (const c of S.pending) simCmd(world, S.me, c, null);
  else S.pending.length = 0;
  if (S.alive && !wasAlive) {
    S.yaw = b.yaw; S.pitch = 0; S.prev = { x: b.x, y: b.y, z: b.z }; S.smooth = { x: 0, y: 0, z: 0 }; S.specId = 0;
  } else if (S.alive) {
    const ex = before.x - b.x, ey = before.y - b.y, ez = before.z - b.z;
    if (Math.hypot(ex, ey, ez) < 2) { S.smooth.x += ex; S.smooth.y += ey; S.smooth.z += ez; }
    else { S.prev = { x: b.x, y: b.y, z: b.z }; S.smooth = { x: 0, y: 0, z: 0 }; }
  }
}

const nameOf = (id) => (S.byId.get(id) || {}).name || '?';
const teamOf = (id) => (S.byId.get(id) || {}).team ?? 0;
const tmpV = new THREE.Vector3();

function onEvent(e) {
  switch (e.e) {
    case 'shot': {
      if (e.id === S.myId) return;
      const a = S.actors.get(e.id);
      let from = { x: e.o[0], y: e.o[1] - 0.15, z: e.o[2] };
      if (a && a.group.visible) { a.muzzle(); a.muzzleWorld(tmpV); from = { x: tmpV.x, y: tmpV.y, z: tmpV.z }; }
      const to = { x: e.x[0], y: e.x[1], z: e.x[2] };
      fx.tracer(from, to, 0.8);
      if (e.n) { fx.decal(to, e.n); fx.burst(to, 4, [0.9, 0.8, 0.5], 2.5, 0.25, e.n); sfx.impact(to); }
      sfx.shot(e.w, { x: e.o[0], z: e.o[2] });
      break;
    }
    case 'hit': {
      const pos = S.interp.get(e.v);
      if (pos) fx.burst({ x: pos.x, y: pos.y + (e.z ? 1.6 : 1.1), z: pos.z }, e.z ? 14 : 8, [0.55, 0.03, 0.02], 2.2, 0.45);
      if (e.v === S.myId) { hud.hurt(); sfx.hurt(); }
      if (e.a === S.myId) { hud.hit(e.z); sfx.hitMark(e.z); }
      break;
    }
    case 'kill': {
      hud.kill(e.k && e.k !== e.v ? nameOf(e.k) : '', teamOf(e.k), nameOf(e.v), teamOf(e.v), e.w, e.hs, e.k === S.myId || e.v === S.myId);
      if (e.v === S.myId) hud.center(`Вас убил ${esc(nameOf(e.k))}${e.hs ? ' — в голову' : ''}<small>Ждите следующего раунда. ЛКМ — смена наблюдаемого</small>`, 4);
      if (e.k === S.myId && e.v !== S.myId) sfx.kill();
      break;
    }
    case 'round':
      hud.center(`Раунд ${e.n}<small>Закупка: B. Пять секунд на подготовку</small>`, 3.5);
      sfx.round(true); fx.clearDecals();
      break;
    case 'go': hud.center('Вперёд!', 1.5); break;
    case 'end':
      hud.center(e.w >= 0 ? `<span class="c${e.w}">Победа: ${esc(S.teamNames[e.w])}</span><small>${esc(e.reason)}. Счёт ${e.sc[0]} : ${e.sc[1]}</small>` : `Ничья<small>${esc(e.reason)}</small>`, 5);
      sfx.round(false);
      break;
    case 'over': hud.center(`Матч окончен!<small>Победили ${esc(S.teamNames[e.w])}, ${e.sc[0]} : ${e.sc[1]}. Новый матч через 10 секунд</small>`, 9); break;
    case 'msg': hud.note(e.text); break;
  }
}
const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));

// ---------- ввод ----------
const KEYMAP = { KeyW: K.F, ArrowUp: K.F, KeyS: K.B, ArrowDown: K.B, KeyA: K.L, ArrowLeft: K.L, KeyD: K.R, ArrowRight: K.R,
  Space: K.JUMP, KeyC: K.CROUCH, ControlLeft: K.CROUCH, ControlRight: K.CROUCH, ShiftLeft: K.WALK, ShiftRight: K.WALK, KeyR: K.RELOAD };
window.addEventListener('keydown', (e) => {
  if (!S.playing) return;
  if (e.code === 'Tab') { e.preventDefault(); S.keys.add('Tab'); return; }
  if (!S.locked && !TEST) return;
  if (KEYMAP[e.code] !== undefined || e.code === 'Space') e.preventDefault();
  if (e.code === 'KeyB') { toggleBuy(!S.buy); return; }
  if (S.buy && /^Digit[1-5]$/.test(e.code)) {
    const it = BUY_LIST[+e.code.slice(5) - 1];
    if (it) { send({ t: 'b', i: it.item }); sfx.buy(); }
    return;
  }
  if (e.code === 'Digit1') S.impulse |= K.W1;
  if (e.code === 'Digit2') S.impulse |= K.W2;
  if (e.code === 'KeyQ') S.impulse |= S.me.inv.cur === 'p' ? K.W2 : K.W1;
  S.keys.add(e.code);
});
window.addEventListener('keyup', (e) => { S.keys.delete(e.code); });
window.addEventListener('blur', () => { S.keys.clear(); S.mouse = [false, false, false]; });
document.addEventListener('mousemove', (e) => {
  if (!S.playing || (!S.locked && !TEST)) return;
  let mx = e.movementX || 0, my = e.movementY || 0;
  if (Math.abs(mx) > 400 || Math.abs(my) > 400) return; // выброс некоторых браузеров при захвате мыши
  const scoped = S.me.inv.sc;
  const k = 0.0022 * settings.sens * (scoped ? 0.3 : 1);
  S.yaw -= mx * k; S.pitch -= my * k;
  S.pitch = Math.max(-1.5, Math.min(1.5, S.pitch));
  S.mdx += mx; S.mdy += my;
});
document.addEventListener('mousedown', (e) => {
  if (!S.playing || (!S.locked && !TEST)) return;
  S.mouse[e.button] = true;
  if (e.button === 0 && !S.alive) cycleSpec();
});
document.addEventListener('mouseup', (e) => { S.mouse[e.button] = false; });
document.addEventListener('contextmenu', (e) => e.preventDefault());
document.addEventListener('wheel', (e) => { if (S.playing && S.locked) S.impulse |= S.me.inv.cur === 'p' ? K.W2 : K.W1; }, { passive: true });

function toggleBuy(on) {
  if (on && !S.canBuy) { hud.note('Покупать можно только в начале раунда на своей базе'); return; }
  S.buy = on;
  hud.toggleBuy(on, S, (it) => { send({ t: 'b', i: it }); sfx.buy(); });
}

function inputBits() {
  let k = S.testKeys;
  for (const code of S.keys) if (KEYMAP[code]) k |= KEYMAP[code];
  if (S.mouse[0]) k |= K.FIRE;
  if (S.mouse[2]) k |= K.ALT;
  k |= S.impulse; S.impulse = 0;
  return k;
}

// ---------- стрельба (своё предсказание) ----------
function onLocalFire(p, cmd, dir, def) {
  const b = p.body;
  const ox = b.x, oy = b.y + eyeHeight(b), oz = b.z;
  const hit = world.raycast(ox, oy, oz, dir[0], dir[1], dir[2], 160);
  const t = hit ? hit.t : 160;
  const end = { x: ox + dir[0] * t, y: oy + dir[1] * t, z: oz + dir[2] * t };
  const cy = Math.cos(S.yaw), sy = Math.sin(S.yaw);
  const from = { x: ox + dir[0] * 0.6 + cy * 0.12, y: oy - 0.1 + dir[1] * 0.6, z: oz + dir[2] * 0.6 - sy * 0.12 };
  fx.tracer(from, end, 0.6);
  if (hit) { const n = [hit.nx, hit.ny, hit.nz]; fx.decal(end, n); fx.burst(end, 5, [0.9, 0.8, 0.5], 2.5, 0.25, n); }
  const w = ['pistol', 'smg', 'rifle', 'sniper'].indexOf(def.id);
  sfx.shot(w, null);
  vm.fire(w);
  S.pitch = Math.min(1.5, S.pitch + def.kick * (0.75 + Math.random() * 0.5));
  S.yaw += (Math.random() - 0.5) * def.kick * 0.6;
}

// ---------- наблюдение ----------
function cycleSpec() {
  const alive = [...S.interp.entries()].filter(([id, s]) => s.alive && id !== S.myId);
  const mine = alive.filter(([id]) => teamOf(id) === S.team);
  const list = mine.length ? mine : alive;
  if (!list.length) { S.specId = 0; return; }
  const i = list.findIndex(([id]) => id === S.specId);
  S.specId = list[(i + 1) % list.length][0];
}

// ---------- интерполяция чужих игроков ----------
function updateInterp(now) {
  const rt = now + (S.offset || 0) - INTERP;
  const sn = S.snaps;
  if (!sn.length) return;
  let a = sn[sn.length - 1], b = a, f = 0;
  for (let i = sn.length - 1; i > 0; i--) {
    if (sn[i - 1].t <= rt) { a = sn[i - 1]; b = sn[i]; f = Math.max(0, Math.min(1, (rt - a.t) / Math.max(1, b.t - a.t))); break; }
    if (i === 1) { a = b = sn[0]; f = 0; }
  }
  const seen = new Set();
  for (const [id, B] of b.pl) {
    const A = a.pl.get(id) || B;
    seen.add(id);
    let dyaw = B[4] - A[4];
    if (dyaw > Math.PI) dyaw -= Math.PI * 2; if (dyaw < -Math.PI) dyaw += Math.PI * 2;
    const dt = Math.max(0.001, (b.t - a.t) / 1000);
    const s = S.interp.get(id) || {};
    s.x = A[1] + (B[1] - A[1]) * f; s.y = A[2] + (B[2] - A[2]) * f; s.z = A[3] + (B[3] - A[3]) * f;
    s.yaw = A[4] + dyaw * f; s.pitch = A[5] + (B[5] - A[5]) * f;
    s.alive = !!(B[6] & 1); s.c = !!(B[6] & 2); s.g = !!(B[6] & 4); s.sc = !!(B[6] & 8); s.w = B[7]; s.team = B[8];
    s.speed = a === b ? 0 : Math.hypot(B[1] - A[1], B[3] - A[3]) / dt;
    S.interp.set(id, s);
  }
  for (const id of [...S.interp.keys()]) if (!seen.has(id)) S.interp.delete(id);
}

// ---------- главный цикл ----------
let lastT = performance.now(), fpsAcc = 0, fpsN = 0, fpsWin = 0, lightT = 0;
const myLight = { v: 1 };

function frame() {
  const now = performance.now();
  let dt = Math.min(0.1, (now - lastT) / 1000); lastT = now;
  fpsAcc += dt; fpsN++; fpsWin += dt;
  if (fpsWin >= 2) {
    const avg = fpsAcc / fpsN;
    hud.fps(`${Math.round(1 / avg)} к/с · ${Math.round(renderScale * 100)}%`);
    if (settings.quality === 'auto' && avg > 0.021 && renderScale > 0.5) { renderScale = Math.max(0.5, renderScale - 0.125); applySize(); }
    fpsAcc = 0; fpsN = 0; fpsWin = 0;
  }

  if (S.playing) {
    // фиксированные шаги ввода/движения
    S.acc += dt;
    let steps = 0;
    while (S.acc >= DT && steps < 8) {
      S.acc -= DT; steps++;
      const b = S.me.body;
      S.prev = { x: b.x, y: b.y, z: b.z };
      const yaw = Math.round(S.yaw * 1e4) / 1e4, pitch = Math.round(S.pitch * 1e4) / 1e4;
      const cmd = { seq: ++S.seq, k: inputBits(), yaw, pitch, rt: Math.round(now + (S.offset || 0) - INTERP) };
      if (S.alive) {
        const inv = S.me.inv, w = inv[inv.cur];
        if ((cmd.k & K.FIRE) && w && w.mag === 0 && inv.rl <= 0 && now - S.clickT > 250) { S.clickT = now; sfx.click(); }
        simCmd(world, S.me, cmd, onLocalFire);
        S.pending.push(cmd);
        if (S.pending.length > 120) S.pending.shift();
      }
      S.outbox.push([cmd.seq, cmd.k, cmd.yaw, cmd.pitch, cmd.rt]);
    }
    if (steps >= 8) S.acc = 0;
    if (S.outbox.length) { send({ t: 'c', c: S.outbox }); S.outbox = []; }
  }

  updateInterp(now);
  const sd = Math.exp(-dt * 12);
  S.smooth.x *= sd; S.smooth.y *= sd; S.smooth.z *= sd;

  // камера
  const b = S.me.body;
  const alpha = Math.min(1, S.acc / DT);
  let camX, camY, camZ, camYaw = S.yaw, camPitch = S.pitch;
  let specName = '';
  if (S.alive || !S.playing) {
    S.eye += (eyeHeight(b) - S.eye) * Math.min(1, dt * 14);
    camX = S.prev.x + (b.x - S.prev.x) * alpha + S.smooth.x;
    camY = S.prev.y + (b.y - S.prev.y) * alpha + S.smooth.y + S.eye;
    camZ = S.prev.z + (b.z - S.prev.z) * alpha + S.smooth.z;
    if (!S.playing) { camX = 0; camY = 6; camZ = -30; camYaw = Math.PI + Math.sin(now / 9000) * 0.5; camPitch = -0.05; }
  } else {
    let t = S.interp.get(S.specId);
    if (!t || !t.alive) { cycleSpec(); t = S.interp.get(S.specId); }
    if (t && t.alive) {
      camX = t.x; camY = t.y + (t.c ? 1.04 : 1.62); camZ = t.z; camYaw = t.yaw; camPitch = t.pitch;
      specName = `Наблюдение: ${nameOf(S.specId)} · ЛКМ — следующий`;
    } else { camX = 0; camY = 14; camZ = -34; camYaw = Math.PI; camPitch = -0.35; specName = 'Наблюдение'; }
  }
  camera.position.set(camX, camY, camZ);
  fx.cam[0] = camX; fx.cam[1] = camY; fx.cam[2] = camZ;
  camera.rotation.set(camPitch, camYaw, 0);
  const inv = S.me.inv;
  const scoped = S.alive && inv.sc && inv[inv.cur] && WEAPONS[inv[inv.cur].id].scope;
  const fov = scoped ? 20 : 72;
  if (camera.fov !== fov) { camera.fov = fov; camera.updateProjectionMatrix(); }
  sfx.listener(camX, camZ, camYaw);

  // свет для персонажей и оружия
  lightT -= dt;
  const relight = lightT <= 0;
  if (relight) {
    lightT = 0.2;
    myLight.v = lightLevel(MAP, world, camX, camY - 0.3, camZ, 0, 1, 0);
  }

  // чужие игроки
  const seen = new Set();
  for (const [id, s] of S.interp) {
    if (id === S.myId) continue;
    seen.add(id);
    let a = S.actors.get(id);
    if (a && a.team !== s.team) { a.dispose(scene); a = null; }
    if (!a) { a = new Actor(scene, s.team); a.stepT = 0; S.actors.set(id, a); }
    if (relight) {
      a.light = lightLevel(MAP, world, s.x, s.y + 1.3, s.z, 0, 1, 0);
    }
    a.update(s, dt);
    a.group.visible = !(id === S.specId && !S.alive);
    if (s.alive && s.g && s.speed > 3.3) {
      a.stepT -= dt;
      if (a.stepT <= 0) { a.stepT = 0.36; sfx.step(s, false); }
    }
  }
  for (const [id, a] of S.actors) if (!seen.has(id)) { a.dispose(scene); S.actors.delete(id); }

  // свои шаги и перезарядка
  if (S.alive) {
    const sp = Math.hypot(b.vx, b.vz);
    if (b.g && sp > 3.3) { S.stepT -= dt; if (S.stepT <= 0) { S.stepT = 0.36; sfx.step(null, true); } }
    const rl = inv.rl > 0;
    if (rl && !S.wasRl) sfx.reload();
    S.wasRl = rl;
  }

  fx.update(dt);

  // оружие в руках
  const w = inv[inv.cur];
  const wcode = w ? ['pistol', 'smg', 'rifle', 'sniper'].indexOf(w.id) : 0;
  const def = w ? WEAPONS[w.id] : WEAPONS.pistol;
  vm.update(dt, wcode, Math.hypot(b.vx, b.vz) > 1 && b.g, inv.rl > 0 ? 1 - inv.rl / def.reload : 0, scoped, S.mdx, S.mdy, myLight.v);
  S.mdx = 0; S.mdy = 0;

  // интерфейс
  if (S.playing) {
    let a0 = 0, a1 = 0;
    for (const [, s] of S.interp) { if (s.alive) { if (s.team === 0) a0++; else a1++; } }
    hud.frame(dt, {
      alive: S.alive, hp: S.hp, armor: S.armor, money: S.money, inv, phase: S.phase,
      phaseT: Math.max(0, S.phaseT - (now - (S.phaseT0 || now)) / 1000), score: S.score, alive0: a0, alive1: a1,
      canBuy: S.canBuy && S.alive, spread: S.alive ? currentSpread(S.me) : 0, scoped, spectating: !S.alive,
    });
    hud.spec(S.alive ? '' : specName);
    hud.board(S.keys.has('Tab') || S.forceBoard, S.roster, S.myId, S.teamNames, S.score);
  }

  renderer.clear();
  renderer.render(scene, camera);
  if (S.alive && S.playing) { renderer.clearDepth(); renderer.render(vm.scene, vm.cam); }
}

// ---------- для автоматических проверок ----------
window.__LAN__ = {
  S, world, renderer, scene, camera,
  get ready() { return !!worldInfo; },
  info: () => ({ world: worldInfo && { verts: worldInfo.verts, ms: worldInfo.ms }, calls: renderer.info.render.calls, tris: renderer.info.render.triangles, scale: renderScale,
    myId: S.myId, team: S.team, alive: S.alive, hp: S.hp, phase: S.phase, round: S.round, score: S.score, players: S.interp.size,
    pos: [S.me.body.x, S.me.body.y, S.me.body.z] }),
  keys: (k) => { S.testKeys = k; },
  look: (yaw, pitch) => { S.yaw = yaw; S.pitch = pitch; },
  board: (on) => { S.forceBoard = on; },
  send,
};
