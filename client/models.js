// Модели из коробок: бойцы двух команд, оружие в руках (вид от первого лица) и вспышки.
import * as THREE from 'three';
import { part, hasModels } from './assets.js';

const SHADE = [0.8, 0.8, 1.0, 0.55, 0.92, 0.7]; // +x -x +y -y +z -z

// Геометрия из набора коробок с цветами вершин. parts: [[w,h,d, x,y,z, [r,g,b]], ...] (x,y,z — центр)
export function boxesGeometry(parts) {
  const pos = [], col = [];
  for (const [w, h, d, x, y, z, c] of parts) {
    const x0 = x - w / 2, x1 = x + w / 2, y0 = y - h / 2, y1 = y + h / 2, z0 = z - d / 2, z1 = z + d / 2;
    const F = [
      [[x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1]],
      [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]],
      [[x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0]],
      [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
      [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
      [[x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]],
    ];
    F.forEach((q, fi) => {
      const s = SHADE[fi];
      for (const i of [0, 1, 2, 0, 2, 3]) { pos.push(...q[i]); col.push(c[0] * s, c[1] * s, c[2] * s); }
    });
  }
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', new THREE.Float32BufferAttribute(pos, 3));
  g.setAttribute('color', new THREE.Float32BufferAttribute(col, 3));
  g.computeBoundingSphere();
  return g;
}

const TEAM_LOOK = [
  { jacket: [0.42, 0.34, 0.2], pants: [0.26, 0.25, 0.22], head: [0.13, 0.13, 0.14], band: [0.78, 0.16, 0.1], boots: [0.15, 0.12, 0.1], extra: [0.3, 0.25, 0.15] },
  { jacket: [0.16, 0.24, 0.44], pants: [0.12, 0.16, 0.3], head: [0.14, 0.18, 0.3], band: [0.35, 0.65, 1.0], boots: [0.08, 0.08, 0.1], extra: [0.08, 0.1, 0.18] },
];
const SKIN = [0.82, 0.62, 0.48];
const GUN = [0.3, 0.31, 0.34], GUN2 = [0.5, 0.32, 0.17];   // вороненая сталь и приклад из дерева

// длина ствола по типу оружия: 0 пистолет, 1 ПП, 2 винтовка, 3 снайперка
const GUN_PARTS = [
  [[0.06, 0.1, 0.26, 0, 0, -0.13, GUN]],
  [[0.07, 0.12, 0.46, 0, 0, -0.23, GUN], [0.05, 0.16, 0.08, 0, -0.1, -0.24, GUN]],
  [[0.07, 0.12, 0.62, 0, 0, -0.31, GUN], [0.06, 0.1, 0.22, 0, -0.02, 0.06, GUN2], [0.05, 0.18, 0.08, 0, -0.12, -0.28, GUN], [0.03, 0.03, 0.2, 0, 0.01, -0.7, GUN]],
  [[0.07, 0.11, 0.8, 0, 0, -0.4, GUN2], [0.04, 0.04, 0.3, 0, 0.01, -0.94, GUN], [0.06, 0.06, 0.28, 0, 0.1, -0.35, GUN]],
];

const WPN_NAMES = ['wpn_pistol', 'wpn_smg', 'wpn_rifle', 'wpn_sniper'];
// Деталь из Blender (клон с общими буферами) или из коробок, если модели не загрузились
function piece(name, mat, fallback) {
  const src = hasModels() ? part(name) : null;
  if (!src) return new THREE.Mesh(fallback(), mat);
  const o = src.clone();
  o.traverse((c) => { if (c.isMesh) c.material = mat; });
  return o;
}
// Вид от первого лица: оружие и руки под него
function vmModel(w, team, mat) {
  const g = new THREE.Group();
  g.add(piece(WPN_NAMES[w], mat, null), piece(`vm_t${team}_arms_w${w}`, mat, null));
  return g;
}

// Мягкое пятно тени под ногами (дешевле настоящих теней, и выглядит естественно).
let blobTexCache = null;
function blobTex() {
  if (blobTexCache) return blobTexCache;
  const c = document.createElement('canvas');
  c.width = c.height = 64;
  const g = c.getContext('2d');
  const gr = g.createRadialGradient(32, 32, 2, 32, 32, 32);
  gr.addColorStop(0, 'rgba(0,0,0,0.8)');
  gr.addColorStop(0.45, 'rgba(0,0,0,0.5)');
  gr.addColorStop(1, 'rgba(0,0,0,0)');
  g.fillStyle = gr;
  g.fillRect(0, 0, 64, 64);
  blobTexCache = new THREE.CanvasTexture(c);
  return blobTexCache;
}

// вспышка выстрела: звезда с лучами, а не плоский квадрат
let flashTexCache = null;
function flashTexture() {
  if (flashTexCache) return flashTexCache;
  const c = document.createElement('canvas');
  c.width = c.height = 128;
  const g = c.getContext('2d');
  const gr = g.createRadialGradient(64, 64, 0, 64, 64, 64);
  gr.addColorStop(0, 'rgba(255,250,225,1)');
  gr.addColorStop(0.18, 'rgba(255,214,120,0.95)');
  gr.addColorStop(0.5, 'rgba(255,140,40,0.3)');
  gr.addColorStop(1, 'rgba(255,120,20,0)');
  g.fillStyle = gr;
  g.fillRect(0, 0, 128, 128);
  for (let i = 0; i < 7; i++) {
    const a = (i / 7) * Math.PI * 2 + 0.3 * (i % 2), len = 44 + (i % 3) * 14;
    g.save();
    g.translate(64, 64);
    g.rotate(a);
    const sg = g.createLinearGradient(0, 0, len, 0);
    sg.addColorStop(0, 'rgba(255,230,160,0.9)');
    sg.addColorStop(1, 'rgba(255,160,60,0)');
    g.fillStyle = sg;
    g.beginPath(); g.moveTo(0, -3); g.lineTo(len, 0); g.lineTo(0, 3); g.closePath(); g.fill();
    g.restore();
  }
  flashTexCache = new THREE.CanvasTexture(c);
  flashTexCache.colorSpace = THREE.NoColorSpace;
  return flashTexCache;
}
function flashMat() {
  return new THREE.MeshBasicMaterial({ map: flashTexture(), transparent: true, blending: THREE.AdditiveBlending, depthWrite: false, side: THREE.DoubleSide });
}

export class Actor {
  constructor(scene, team) {
    this.team = team;
    const L = TEAM_LOOK[team];
    this.mat = new THREE.MeshBasicMaterial({ vertexColors: true });
    this.group = new THREE.Group();
    const leg = () => boxesGeometry([[0.19, 0.73, 0.21, 0, -0.365, 0, L.pants], [0.2, 0.13, 0.26, 0, -0.79, -0.02, L.boots]]);
    this.legL = piece(`t${team}_leg`, this.mat, leg); this.legL.position.set(-0.11, 0.85, 0);
    this.legR = piece(`t${team}_leg`, this.mat, leg); this.legR.position.set(0.11, 0.85, 0);
    this.upper = new THREE.Group();
    const torsoParts = [[0.5, 0.6, 0.28, 0, 1.15, 0, L.jacket], [0.52, 0.08, 0.3, 0, 0.9, 0, L.extra]];
    if (team === 1) torsoParts.push([0.46, 0.4, 0.32, 0, 1.2, 0, L.extra]);
    torsoParts.push([0.08, 0.1, 0.3, -0.27, 1.32, 0, L.band]);
    this.torso = piece(`t${team}_torso`, this.mat, () => boxesGeometry(torsoParts));
    const headParts = [[0.26, 0.28, 0.26, 0, 0.14, 0, team === 0 ? L.head : SKIN]];
    if (team === 0) { headParts.push([0.2, 0.05, 0.02, 0, 0.17, -0.135, SKIN], [0.27, 0.05, 0.27, 0, 0.04, 0, L.band]); }
    else { headParts.push([0.3, 0.12, 0.3, 0, 0.3, 0.01, L.head], [0.2, 0.06, 0.03, 0, 0.17, -0.14, [0.1, 0.1, 0.1]]); }
    this.head = piece(`t${team}_head`, this.mat, () => boxesGeometry(headParts)); this.head.position.set(0, 1.46, 0);
    this.arms = new THREE.Group(); this.arms.position.set(0, 1.36, 0);
    this.armMesh = piece(`t${team}_arms`, this.mat, () => boxesGeometry([
      [0.12, 0.12, 0.42, 0.24, -0.04, -0.17, L.jacket], [0.11, 0.11, 0.1, 0.18, -0.08, -0.42, SKIN],
      [0.12, 0.12, 0.42, -0.2, -0.06, -0.2, L.jacket], [0.11, 0.11, 0.1, -0.06, -0.08, -0.5, SKIN],
    ]));
    this.arms.add(this.armMesh);
    this.guns = GUN_PARTS.map((p, i) => {
      const m = piece(WPN_NAMES[i], this.mat, () => boxesGeometry(p));
      m.position.set(0.1, -0.04, -0.36);
      m.visible = false;
      this.arms.add(m);
      return m;
    });
    this.flash = new THREE.Mesh(new THREE.PlaneGeometry(0.45, 0.45), flashMat());
    this.flash.visible = false;
    this.arms.add(this.flash);
    this.upper.add(this.torso, this.head, this.arms);
    this.group.add(this.legL, this.legR, this.upper);
    scene.add(this.group);
    this.shadow = new THREE.Mesh(new THREE.PlaneGeometry(1.1, 1.1), new THREE.MeshBasicMaterial({ map: blobTex(), transparent: true, depthWrite: false, polygonOffset: true, polygonOffsetFactor: -2, polygonOffsetUnits: -2 }));
    this.shadow.rotation.x = -Math.PI / 2;
    this.shadow.renderOrder = 1;
    scene.add(this.shadow);
    this.phase = 0; this.deadT = 0; this.flashT = 0; this.wpn = -1; this.crouchK = 0;
    this.light = 1;
  }
  setWeapon(w) {
    if (w === this.wpn) return;
    this.wpn = w;
    this.guns.forEach((g, i) => { g.visible = i === w; });
    const len = [0.26, 0.48, 0.84, 0.96][w] || 0.26;
    this.flash.position.set(0.1, -0.02, -0.36 - len - 0.03);
  }
  muzzle() { this.flashT = 0.06; this.flash.rotation.z = Math.random() * 3; }
  muzzleWorld(out) { this.flash.updateWorldMatrix(true, false); return out.setFromMatrixPosition(this.flash.matrixWorld); }

  update(s, dt) {
    const g = this.group;
    g.visible = true;
    g.position.set(s.x, s.y, s.z);
    this.shadow.visible = !!s.alive;
    this.shadow.position.set(s.x, s.y + 0.012, s.z);
    this.shadow.scale.setScalar(s.c ? 0.85 : 1);
    g.rotation.y = s.yaw;
    if (!s.alive) {
      this.deadT = Math.min(1, this.deadT + dt * 3);
      g.rotation.x = -Math.PI / 2 * this.deadT;
      g.position.y = s.y + 0.15 * this.deadT;
      this.flash.visible = false;
      return;
    }
    this.deadT = 0; g.rotation.x = 0;
    this.setWeapon(s.w);
    this.crouchK += ((s.c ? 1 : 0) - this.crouchK) * Math.min(1, dt * 12);
    const ck = this.crouchK;
    const sp = Math.min(1, s.speed / 4.5);
    this.phase += dt * (3 + s.speed * 1.6);
    const sw = s.g ? Math.sin(this.phase) * 0.65 * sp : 0.3;
    this.legL.rotation.x = sw - ck * 0.9; this.legR.rotation.x = -sw - ck * 0.9;
    this.legL.scale.y = this.legR.scale.y = 1 - ck * 0.15;
    this.legL.position.y = this.legR.position.y = 0.85 - ck * 0.38;
    this.legL.position.z = this.legR.position.z = ck * 0.18;
    this.upper.position.y = -ck * 0.5;
    this.arms.rotation.x = s.pitch + (s.g ? Math.sin(this.phase * 2) * 0.035 * sp : 0);   // руки покачиваются при ходьбе
    this.head.rotation.x = s.pitch * 0.5;
    this.upper.rotation.y = 0;
    if (this.flashT > 0) { this.flashT -= dt; this.flash.visible = true; } else this.flash.visible = false;
    this.mat.color.setScalar(this.light);
  }
  dispose(scene) {
    scene.remove(this.group);
    scene.remove(this.shadow);
    this.shadow.geometry.dispose(); this.shadow.material.dispose();
    this.group.traverse((o) => { if (o.geometry && !o.geometry.userData.shared) o.geometry.dispose(); });
    this.mat.dispose();
  }
}

// ---------- Вид от первого лица ----------
const HAND = SKIN;
const SLEEVE = [[0.36, 0.3, 0.18], [0.14, 0.2, 0.38]];
function vmParts(w, team) {
  const sl = SLEEVE[team];
  const arms = [[0.09, 0.09, 0.5, 0.06, -0.07, 0.2, sl], [0.08, 0.1, 0.1, 0.04, -0.06, -0.06, HAND],
    [0.09, 0.09, 0.45, -0.17, -0.11, 0.05, sl], [0.08, 0.1, 0.1, -0.05, -0.08, -0.24, HAND]];
  const G = [
    [[0.05, 0.08, 0.24, 0, 0, -0.12, GUN], [0.045, 0.12, 0.06, 0, -0.08, -0.04, GUN], [0.02, 0.02, 0.02, 0, 0.05, -0.22, [0.9, 0.9, 0.9]]],
    [[0.06, 0.09, 0.42, 0, 0, -0.2, GUN], [0.045, 0.16, 0.06, 0, -0.11, -0.18, GUN], [0.04, 0.1, 0.06, 0, -0.08, 0.0, GUN], [0.03, 0.03, 0.08, 0, 0.01, -0.45, GUN]],
    [[0.06, 0.1, 0.56, 0, 0, -0.26, GUN], [0.055, 0.09, 0.22, 0, -0.02, 0.12, GUN2], [0.045, 0.2, 0.07, 0, -0.13, -0.24, GUN], [0.025, 0.025, 0.24, 0, 0.015, -0.66, GUN], [0.05, 0.05, 0.16, 0, 0.08, -0.22, GUN]],
    [[0.06, 0.09, 0.74, 0, 0, -0.33, GUN2], [0.03, 0.03, 0.34, 0, 0.01, -0.86, GUN], [0.05, 0.05, 0.26, 0, 0.09, -0.3, [0.08, 0.08, 0.09]], [0.07, 0.07, 0.03, 0, 0.09, -0.44, GUN], [0.07, 0.07, 0.03, 0, 0.09, -0.16, GUN]],
  ];
  return [...G[w], ...arms];
}
const MUZZLE_Z = [-0.27, -0.5, -0.8, -1.05];

export class ViewModel {
  constructor() {
    this.scene = new THREE.Scene();
    this.cam = new THREE.PerspectiveCamera(54, 1, 0.01, 10);
    this.mat = new THREE.MeshBasicMaterial({ vertexColors: true });
    this.root = new THREE.Group();
    this.scene.add(this.root);
    this.models = {};
    this.team = -1;
    this.flash = new THREE.Mesh(new THREE.PlaneGeometry(0.3, 0.3), flashMat());
    this.root.add(this.flash);
    this.kick = 0; this.bob = 0; this.swayX = 0; this.swayY = 0; this.switchT = 0; this.flashT = 0; this.cur = -1;
  }
  setTeam(team) {
    if (team === this.team) return;
    this.team = team;
    for (const k in this.models) { this.root.remove(this.models[k]); if (this.models[k].geometry) this.models[k].geometry.dispose(); }
    this.models = {};
    for (let w = 0; w < 4; w++) {
      const m = hasModels() ? vmModel(w, team, this.mat) : new THREE.Mesh(boxesGeometry(vmParts(w, team)), this.mat);
      m.visible = false;
      this.root.add(m);
      this.models[w] = m;
    }
    this.cur = -1;
  }
  fire(w) { this.kick = Math.min(1.5, this.kick + (w === 3 ? 1.4 : w === 0 ? 0.7 : 0.5)); this.flashT = 0.05; this.flash.rotation.z = Math.random() * 3; }
  update(dt, w, moving, reloadK, scoped, mdx, mdy, light) {
    if (w !== this.cur) { this.cur = w; this.switchT = 0.35; for (const k in this.models) this.models[k].visible = +k === w; }
    this.root.visible = !scoped;
    this.switchT = Math.max(0, this.switchT - dt);
    this.kick *= Math.exp(-dt * 12);
    this.bob += dt * (moving ? 9 : 2);
    const ba = moving ? 0.012 : 0.003;
    this.swayX += (-mdx * 0.0006 - this.swayX) * Math.min(1, dt * 8);
    this.swayY += (mdy * 0.0006 - this.swayY) * Math.min(1, dt * 8);
    const rk = Math.sin(Math.min(1, reloadK) * Math.PI);
    this.root.position.set(0.2 + Math.sin(this.bob) * ba + this.swayX, -0.2 - Math.abs(Math.cos(this.bob)) * ba - this.switchT * 0.6 - rk * 0.12 + this.swayY, -0.42 + this.kick * 0.05);
    this.root.rotation.set(this.kick * 0.07 - rk * 0.6, rk * 0.3, rk * 0.25);
    this.flash.position.set(0, 0.0, MUZZLE_Z[w] || -0.3);
    this.flash.visible = this.flashT > 0; this.flashT -= dt;
    this.mat.color.setScalar(Math.max(0.92, light));   // оружие у камеры не темнеет в тёмной комнате
  }
}
