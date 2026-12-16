// Звуки синтезируются WebAudio на лету: выстрелы, шаги, попадания, сигналы раунда. Файлов нет.
export class Sfx {
  constructor() { this.ctx = null; this.vol = 0.6; this.lx = 0; this.lz = 0; this.lyaw = 0; }
  init() {
    if (this.ctx) { if (this.ctx.state === 'suspended') this.ctx.resume(); return; }
    const AC = window.AudioContext || window.webkitAudioContext;
    if (!AC) return;
    this.ctx = new AC();
    this.master = this.ctx.createGain(); this.master.gain.value = this.vol; this.master.connect(this.ctx.destination);
    const n = this.ctx.sampleRate;
    this.noise = this.ctx.createBuffer(1, n, n);
    const d = this.noise.getChannelData(0);
    for (let i = 0; i < n; i++) d[i] = Math.random() * 2 - 1;
  }
  setVolume(v) { this.vol = v; if (this.master) this.master.gain.value = v; }
  listener(x, z, yaw) { this.lx = x; this.lz = z; this.lyaw = yaw; }

  // громкость и панорама по позиции источника
  out(pos, range = 40, gain = 1) {
    const c = this.ctx;
    const g = c.createGain();
    let vol = gain;
    let node = g;
    if (pos) {
      const dx = pos.x - this.lx, dz = pos.z - this.lz, d = Math.hypot(dx, dz);
      vol *= 1 / (1 + (d / (range * 0.25)) ** 1.6);
      if (vol < 0.01) return null;
      if (c.createStereoPanner) {
        const p = c.createStereoPanner();
        const rx = Math.cos(this.lyaw), rz = -Math.sin(this.lyaw);
        p.pan.value = d > 0.5 ? Math.max(-0.85, Math.min(0.85, (dx * rx + dz * rz) / d)) : 0;
        g.connect(p); p.connect(this.master);
      } else g.connect(this.master);
    } else g.connect(this.master);
    g.gain.value = vol;
    void node;
    return g;
  }
  noiseHit(dst, t, dur, f0, f1, q, type = 'bandpass', gain = 1) {
    const c = this.ctx, s = c.createBufferSource(); s.buffer = this.noise;
    s.playbackRate.value = 0.7 + Math.random() * 0.6;
    const f = c.createBiquadFilter(); f.type = type; f.Q.value = q;
    f.frequency.setValueAtTime(f0, t); f.frequency.exponentialRampToValueAtTime(Math.max(40, f1), t + dur);
    const g = c.createGain(); g.gain.setValueAtTime(gain, t); g.gain.exponentialRampToValueAtTime(0.001, t + dur);
    s.connect(f); f.connect(g); g.connect(dst);
    s.start(t, Math.random() * 0.5); s.stop(t + dur + 0.02);
  }
  tone(dst, t, dur, f0, f1, type = 'sine', gain = 1) {
    const c = this.ctx, o = c.createOscillator(); o.type = type;
    o.frequency.setValueAtTime(f0, t); o.frequency.exponentialRampToValueAtTime(Math.max(20, f1), t + dur);
    const g = c.createGain(); g.gain.setValueAtTime(gain, t); g.gain.exponentialRampToValueAtTime(0.001, t + dur);
    o.connect(g); g.connect(dst); o.start(t); o.stop(t + dur + 0.02);
  }

  shot(w, pos) {
    if (!this.ctx) return;
    const dst = this.out(pos, w === 3 ? 120 : 70, pos ? 0.9 : 0.55); if (!dst) return;
    const t = this.ctx.currentTime;
    const P = [
      [0.16, 2400, 500, 160, 0.9], [0.12, 2800, 700, 200, 0.7], [0.22, 2000, 300, 110, 1.0], [0.5, 1500, 120, 70, 1.3],
    ][w] || [0.15, 2000, 400, 120, 1];
    this.noiseHit(dst, t, P[0], P[1], P[2], 0.7, 'lowpass', P[4]);
    this.noiseHit(dst, t, P[0] * 0.4, 5000, 2000, 1.2, 'bandpass', 0.5);
    this.tone(dst, t, P[0] * 0.7, P[3] * 2, P[3] * 0.5, 'triangle', 0.8);
  }
  step(pos, soft) {
    if (!this.ctx) return;
    const dst = this.out(pos, 22, soft ? 0.25 : 0.5); if (!dst) return;
    const t = this.ctx.currentTime;
    this.noiseHit(dst, t, 0.07, 900 + Math.random() * 300, 200, 1.5, 'bandpass', 0.9);
  }
  impact(pos) {
    if (!this.ctx) return;
    const dst = this.out(pos, 25, 0.35); if (!dst) return;
    this.noiseHit(dst, this.ctx.currentTime, 0.05, 3500, 1500, 2, 'bandpass', 0.8);
  }
  hitMark(head) {
    if (!this.ctx) return;
    const dst = this.out(null, 0, 0.35), t = this.ctx.currentTime;
    if (head) { this.tone(dst, t, 0.18, 1900, 1500, 'square', 0.35); this.tone(dst, t, 0.12, 2900, 2600, 'sine', 0.4); }
    else this.tone(dst, t, 0.06, 1200, 900, 'square', 0.4);
  }
  hurt() {
    if (!this.ctx) return;
    const dst = this.out(null, 0, 0.6), t = this.ctx.currentTime;
    this.noiseHit(dst, t, 0.15, 600, 120, 0.8, 'lowpass', 1);
    this.tone(dst, t, 0.12, 140, 60, 'sine', 0.8);
  }
  click() { if (!this.ctx) return; const dst = this.out(null, 0, 0.3); this.tone(dst, this.ctx.currentTime, 0.03, 2200, 1800, 'square', 0.4); }
  reload() {
    if (!this.ctx) return;
    const dst = this.out(null, 0, 0.35), t = this.ctx.currentTime;
    this.noiseHit(dst, t + 0.15, 0.04, 3000, 2000, 3, 'bandpass', 1);
    this.noiseHit(dst, t + 0.55, 0.05, 2500, 1500, 3, 'bandpass', 1);
  }
  buy() { if (!this.ctx) return; const dst = this.out(null, 0, 0.3), t = this.ctx.currentTime; this.tone(dst, t, 0.08, 900, 900, 'square', 0.3); this.tone(dst, t + 0.08, 0.1, 1350, 1350, 'square', 0.3); }
  round(start) {
    if (!this.ctx) return;
    const dst = this.out(null, 0, 0.35), t = this.ctx.currentTime;
    const seq = start ? [523, 659, 784] : [784, 659, 523, 392];
    seq.forEach((f, i) => this.tone(dst, t + i * 0.13, 0.22, f, f, 'triangle', 0.6));
  }
  kill() { if (!this.ctx) return; const dst = this.out(null, 0, 0.3); this.tone(dst, this.ctx.currentTime, 0.25, 300, 120, 'sawtooth', 0.4); }
}
