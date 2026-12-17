// Эффекты одним вызовом отрисовки на тип: трассеры, искры, кровь, следы пуль на стенах.
import * as THREE from 'three';

// круглый спрайт для частиц: без него точки рисуются квадратами
let dotTex = null;
function dotTexture() {
  if (dotTex) return dotTex;
  const c = document.createElement('canvas');
  c.width = c.height = 32;
  const g = c.getContext('2d');
  const gr = g.createRadialGradient(16, 16, 1, 16, 16, 16);
  gr.addColorStop(0, 'rgba(255,255,255,1)');
  gr.addColorStop(0.6, 'rgba(255,255,255,0.9)');
  gr.addColorStop(1, 'rgba(255,255,255,0)');
  g.fillStyle = gr;
  g.fillRect(0, 0, 32, 32);
  dotTex = new THREE.CanvasTexture(c);
  dotTex.colorSpace = THREE.NoColorSpace;
  return dotTex;
}

export class Fx {
  constructor(scene) {
    // трассеры
    this.TN = 48;
    const tg = new THREE.BufferGeometry();
    this.tPos = new Float32Array(this.TN * 6); this.tCol = new Float32Array(this.TN * 6); this.tLife = new Float32Array(this.TN);
    tg.setAttribute('position', new THREE.BufferAttribute(this.tPos, 3));
    tg.setAttribute('color', new THREE.BufferAttribute(this.tCol, 3));
    this.tracers = new THREE.LineSegments(tg, new THREE.LineBasicMaterial({ vertexColors: true, transparent: true, blending: THREE.AdditiveBlending, depthWrite: false }));
    this.tracers.frustumCulled = false;
    this.ti = 0;
    scene.add(this.tracers);
    // частицы (искры и кровь): точки
    this.PN = 256;
    const pg = new THREE.BufferGeometry();
    this.pPos = new Float32Array(this.PN * 3); this.pCol = new Float32Array(this.PN * 3);
    this.pVel = new Float32Array(this.PN * 3); this.pLife = new Float32Array(this.PN); this.pBase = new Float32Array(this.PN * 3);
    pg.setAttribute('position', new THREE.BufferAttribute(this.pPos, 3));
    pg.setAttribute('color', new THREE.BufferAttribute(this.pCol, 3));
    this.points = new THREE.Points(pg, new THREE.PointsMaterial({ size: 0.07, vertexColors: true, sizeAttenuation: true, map: dotTexture(), transparent: true, depthWrite: false }));
    this.points.frustumCulled = false;
    this.pi = 0;
    this.cam = [0, 0, 0];   // камера: брызги прямо у неё не рисуем
    for (let i = 0; i < this.PN; i++) this.pPos[i * 3 + 1] = -999;
    scene.add(this.points);
    // следы пуль
    this.DN = 160;
    const dg = new THREE.BufferGeometry();
    this.dPos = new Float32Array(this.DN * 4 * 3);
    for (let i = 0; i < this.dPos.length; i += 3) this.dPos[i + 1] = -999;
    const idx = [];
    for (let i = 0; i < this.DN; i++) idx.push(i * 4, i * 4 + 1, i * 4 + 2, i * 4, i * 4 + 2, i * 4 + 3);
    dg.setAttribute('position', new THREE.BufferAttribute(this.dPos, 3));
    dg.setIndex(idx);
    this.decals = new THREE.Mesh(dg, new THREE.MeshBasicMaterial({ color: 0x151210, polygonOffset: true, polygonOffsetFactor: -2, polygonOffsetUnits: -2, side: THREE.DoubleSide }));
    this.decals.frustumCulled = false;
    this.di = 0;
    scene.add(this.decals);
  }

  tracer(a, b, bright = 1) {
    const i = this.ti++ % this.TN, o = i * 6;
    // начинаем чуть впереди ствола и рисуем не весь путь, а «пулю» с хвостом
    this.tPos.set([a.x, a.y, a.z, b.x, b.y, b.z], o);
    this.tLife[i] = 0.09;
    const c = 0.9 * bright;
    this.tCol.set([c * 0.5, c * 0.42, c * 0.2, c, c * 0.85, c * 0.5], o);
  }

  burst(p, n, color, speed, life, normal) {
    for (let k = 0; k < n; k++) {
      const dx = p.x - this.cam[0], dy = p.y - this.cam[1], dz = p.z - this.cam[2];
      if (dx * dx + dy * dy + dz * dz < 0.5) continue;
      const i = this.pi++ % this.PN, o = i * 3;
      this.pPos[o] = p.x; this.pPos[o + 1] = p.y; this.pPos[o + 2] = p.z;
      let vx = (Math.random() - 0.5) * speed, vy = Math.random() * speed * 0.8, vz = (Math.random() - 0.5) * speed;
      if (normal) { vx += normal[0] * speed * 0.6; vy += normal[1] * speed * 0.6; vz += normal[2] * speed * 0.6; }
      this.pVel[o] = vx; this.pVel[o + 1] = vy; this.pVel[o + 2] = vz;
      this.pLife[i] = life * (0.6 + Math.random() * 0.6);
      this.pBase.set(color, o);
      this.pCol.set(color, o);
    }
  }

  decal(p, n) {
    const i = this.di++ % this.DN, o = i * 12;
    const s = 0.05;
    let ux, uy, uz, vx, vy, vz;
    if (Math.abs(n[1]) > 0.5) { ux = s; uy = 0; uz = 0; vx = 0; vy = 0; vz = s; }
    else if (Math.abs(n[0]) > 0.5) { ux = 0; uy = 0; uz = s; vx = 0; vy = s; vz = 0; }
    else { ux = s; uy = 0; uz = 0; vx = 0; vy = s; vz = 0; }
    const cx = p.x + n[0] * 0.004, cy = p.y + n[1] * 0.004, cz = p.z + n[2] * 0.004;
    this.dPos.set([cx - ux - vx, cy - uy - vy, cz - uz - vz, cx + ux - vx, cy + uy - vy, cz + uz - vz,
      cx + ux + vx, cy + uy + vy, cz + uz + vz, cx - ux + vx, cy - uy + vy, cz - uz + vz], o);
    this.decals.geometry.attributes.position.needsUpdate = true;
  }

  clearDecals() {
    for (let i = 0; i < this.dPos.length; i += 3) this.dPos[i + 1] = -999;
    this.decals.geometry.attributes.position.needsUpdate = true;
  }

  update(dt) {
    let tu = false;
    for (let i = 0; i < this.TN; i++) {
      if (this.tLife[i] <= 0) continue;
      this.tLife[i] -= dt;
      const k = Math.max(0, this.tLife[i] / 0.09), o = i * 6;
      for (let j = 0; j < 6; j++) this.tCol[o + j] *= k > 0 ? Math.pow(k, dt * 8) : 0;
      if (this.tLife[i] <= 0) this.tCol.fill(0, o, o + 6);
      tu = true;
    }
    if (tu) this.tracers.geometry.attributes.color.needsUpdate = true;
    let pu = false;
    for (let i = 0; i < this.PN; i++) {
      if (this.pLife[i] <= 0) continue;
      const o = i * 3;
      this.pLife[i] -= dt;
      this.pVel[o + 1] -= 9 * dt;
      this.pPos[o] += this.pVel[o] * dt; this.pPos[o + 1] += this.pVel[o + 1] * dt; this.pPos[o + 2] += this.pVel[o + 2] * dt;
      if (this.pLife[i] <= 0) this.pPos[o + 1] = -999;
      pu = true;
    }
    if (pu) { this.points.geometry.attributes.position.needsUpdate = true; this.points.geometry.attributes.color.needsUpdate = true; }
  }
}
