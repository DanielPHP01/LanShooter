// Мост между браузером и игрой. Вся игра — в game.wasm (Rust); здесь только то, что WebAssembly не умеет сам:
// WebGL, звук, страница, мышь с клавиатурой и WebSocket.
'use strict';
const $ = (id) => document.getElementById(id);
const canvas = $('view'), overlay = $('overlay'), ctx2d = overlay.getContext('2d');
const gl = canvas.getContext('webgl2', { antialias: false, alpha: false, stencil: false, powerPreference: 'high-performance' });
const params = Object.fromEntries(new URLSearchParams(location.search));
const TEST = 'test' in params;
const STORE = 'osobnyak.settings';
let wasm, mem, ws = null, returned = '';

const dec = new TextDecoder(), enc = new TextEncoder();
const bytes = (p, n) => new Uint8Array(mem.buffer, p, n);
const str = (p, n) => dec.decode(bytes(p, n));
// Передаёт байты или строку в игру: память под них выделяет сама игра.
function pass(fn, data, ...rest) {
  const b = typeof data === 'string' ? enc.encode(data) : new Uint8Array(data);
  const p = wasm.alloc(b.length);
  bytes(p, b.length).set(b);
  return fn(p, b.length, ...rest);
}
// Без видеокарты браузер рисует процессором: SwiftShader в Chrome, Basic Render в Windows, llvmpipe в Linux.
if (gl) {
  const info = gl.getExtension('WEBGL_debug_renderer_info');
  const card = String(gl.getParameter(info ? info.UNMASKED_RENDERER_WEBGL : gl.RENDERER));
  $('gpu').classList.toggle('hidden', !/swiftshader|basic render|llvmpipe|softpipe/i.test(card));
}
const fail = (text) => { $('loading').classList.remove('hidden'); $('loadMsg').textContent = text; };

// ---------- WebGL: объекты живут в таблице, игра держит номера ----------
const objs = [null];
const put = (o) => objs.push(o) - 1;
function shader(type, src) {
  const s = gl.createShader(type);
  gl.shaderSource(s, '#version 300 es\nprecision highp float;\n' + src);
  gl.compileShader(s);
  return s;
}
// Сглаживание краёв: кадр рисуется в буфер с четырьмя точками на пиксель, а в конце сводится на экран.
const aa = { fbo: null, w: 0, h: 0, on: false, format: 0 };
function aaTarget(w, h, format) {
  if (aa.fbo) { gl.deleteFramebuffer(aa.fbo); gl.deleteRenderbuffer(aa.color); gl.deleteRenderbuffer(aa.depth); }
  aa.fbo = gl.createFramebuffer(); aa.color = gl.createRenderbuffer(); aa.depth = gl.createRenderbuffer();
  aa.w = w; aa.h = h;
  gl.bindFramebuffer(gl.FRAMEBUFFER, aa.fbo);
  for (const [r, f, a] of [[aa.color, format, gl.COLOR_ATTACHMENT0], [aa.depth, gl.DEPTH_COMPONENT24, gl.DEPTH_ATTACHMENT]]) {
    gl.bindRenderbuffer(gl.RENDERBUFFER, r);
    gl.renderbufferStorageMultisample(gl.RENDERBUFFER, 4, f, w, h);
    gl.framebufferRenderbuffer(gl.FRAMEBUFFER, a, gl.RENDERBUFFER, r);
  }
}
function aaResolve() {
  gl.bindFramebuffer(gl.READ_FRAMEBUFFER, aa.fbo);
  gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, null);
  gl.blitFramebuffer(0, 0, aa.w, aa.h, 0, 0, aa.w, aa.h, gl.COLOR_BUFFER_BIT, gl.NEAREST);
  gl.invalidateFramebuffer(gl.READ_FRAMEBUFFER, [gl.COLOR_ATTACHMENT0, gl.DEPTH_ATTACHMENT]);
  gl.bindFramebuffer(gl.FRAMEBUFFER, null);
}
// Формат буфера должен совпасть с форматом экрана, а он зависит от браузера: пробуем оба. Не вышло — играем без сглаживания.
function aaProbe() {
  while (gl.getError()) { /* старые ошибки не наши */ }
  for (const f of [gl.RGBA8, gl.RGB8]) {
    aaTarget(canvas.width, canvas.height, f);
    const ok = gl.checkFramebufferStatus(gl.FRAMEBUFFER) === gl.FRAMEBUFFER_COMPLETE;
    aaResolve();
    if (!gl.getError() && ok) { aa.format = f; return; }
  }
}
// Время видеокарты на кадр, мс. Замер приходит с опозданием в несколько кадров; если браузер его не даёт — ноль.
const clock = { ext: gl && gl.getExtension('EXT_disjoint_timer_query_webgl2'), wait: [], free: [], open: false, ms: 0 };
function clockRead() {
  while (clock.wait.length && gl.getQueryParameter(clock.wait[0], gl.QUERY_RESULT_AVAILABLE)) {
    const q = clock.wait.shift();
    if (!gl.getParameter(clock.ext.GPU_DISJOINT_EXT)) {
      const ms = gl.getQueryParameter(q, gl.QUERY_RESULT) / 1e6;
      clock.ms = clock.ms ? clock.ms * 0.9 + ms * 0.1 : ms;
    }
    clock.free.push(q);
  }
}
const graphics = {
  gl_program(vp, vn, fp, fn) {
    const p = gl.createProgram();
    gl.attachShader(p, shader(gl.VERTEX_SHADER, str(vp, vn)));
    gl.attachShader(p, shader(gl.FRAGMENT_SHADER, str(fp, fn)));
    gl.linkProgram(p); // результат не спрашиваем: вопрос заставил бы ждать, а так драйвер собирает всё параллельно
    return put(p);
  },
  gl_check(i) {
    const p = objs[i];
    if (gl.getProgramParameter(p, gl.LINK_STATUS)) return;
    throw new Error('шейдер: ' + [...gl.getAttachedShaders(p).map((s) => gl.getShaderInfoLog(s)), gl.getProgramInfoLog(p)].filter(Boolean).join('; '));
  },
  gl_uniform: (p, n, l) => put(gl.getUniformLocation(objs[p], str(n, l))),
  gl_buffer: () => put(gl.createBuffer()),
  gl_buffer_data(b, index, p, n, dynamic) {
    // индексы привязываются к текущему VAO, поэтому сначала отвязываем его
    gl.bindVertexArray(null);
    const t = index ? gl.ELEMENT_ARRAY_BUFFER : gl.ARRAY_BUFFER;
    gl.bindBuffer(t, objs[b]);
    gl.bufferData(t, bytes(p, n), dynamic ? gl.DYNAMIC_DRAW : gl.STATIC_DRAW);
  },
  gl_vao: () => put(gl.createVertexArray()),
  gl_attr(vao, b, loc, size, type, norm, stride, off) {
    gl.bindVertexArray(objs[vao]);
    gl.bindBuffer(gl.ARRAY_BUFFER, objs[b]);
    gl.enableVertexAttribArray(loc);
    gl.vertexAttribPointer(loc, size, type, !!norm, stride, off);
  },
  gl_index(vao, b) { gl.bindVertexArray(objs[vao]); gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, objs[b]); },
  // все материалы карты — слои одной текстуры: карта рисуется почти без переключений
  gl_texture_array(size, layers, p, n) {
    const T = gl.TEXTURE_2D_ARRAY, t = gl.createTexture();
    gl.bindTexture(T, t);
    gl.texImage3D(T, 0, gl.RGBA8, size, size, layers, 0, gl.RGBA, gl.UNSIGNED_BYTE, bytes(p, n));
    gl.generateMipmap(T);
    gl.texParameteri(T, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
    const a = gl.getExtension('EXT_texture_filter_anisotropic');
    if (a) gl.texParameterf(T, a.TEXTURE_MAX_ANISOTROPY_EXT, Math.min(8, gl.getParameter(a.MAX_TEXTURE_MAX_ANISOTROPY_EXT)));
    return put(t);
  },
  gl_light_texture(w, h, p, n) {
    const T = gl.TEXTURE_2D;
    gl.activeTexture(gl.TEXTURE1);
    gl.bindTexture(T, gl.createTexture());
    gl.texImage2D(T, 0, gl.RGB10_A2, w, h, 0, gl.RGBA, gl.UNSIGNED_INT_2_10_10_10_REV, new Uint32Array(mem.buffer, p, n / 4));
    for (const [k, v] of [[gl.TEXTURE_MIN_FILTER, gl.LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) gl.texParameteri(T, k, v);
    gl.activeTexture(gl.TEXTURE0);
  },
  gl_sampler: (l, unit) => gl.uniform1i(objs[l], unit),
  gl_use: (p) => gl.useProgram(objs[p]),
  gl_bind_vao: (v) => gl.bindVertexArray(objs[v]),
  gl_bind_texture: (t) => gl.bindTexture(gl.TEXTURE_2D_ARRAY, objs[t]),
  gl_u1: (l, x) => gl.uniform1f(objs[l], x),
  gl_u3: (l, x, y, z) => gl.uniform3f(objs[l], x, y, z),
  gl_m4: (l, p) => gl.uniformMatrix4fv(objs[l], false, new Float32Array(mem.buffer, p, 16)),
  gl_draw(first, n, indexed) {
    if (indexed) gl.drawElements(gl.TRIANGLES, n, gl.UNSIGNED_INT, first * 4); else gl.drawArrays(gl.TRIANGLES, first, n);
  },
  gl_begin(w, h, samples) {
    if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; }
    if (clock.ext) {
      clockRead();
      if (clock.wait.length < 6) {
        const q = clock.free.pop() || gl.createQuery();
        gl.beginQuery(clock.ext.TIME_ELAPSED_EXT, q);
        clock.wait.push(q); clock.open = true;
      }
    }
    if (samples && aa.format === 0) { aaProbe(); aa.format ||= -1; }
    aa.on = samples > 0 && aa.format > 0;
    if (aa.on && (aa.w !== w || aa.h !== h)) aaTarget(w, h, aa.format);
    gl.bindFramebuffer(gl.FRAMEBUFFER, aa.on ? aa.fbo : null);
    gl.viewport(0, 0, w, h);
    gl.enable(gl.DEPTH_TEST);
    gl.depthFunc(gl.LEQUAL);
    gl.depthMask(true);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
  },
  gl_end() {
    if (aa.on) aaResolve();
    if (clock.open) { gl.endQuery(clock.ext.TIME_ELAPSED_EXT); clock.open = false; }
  },
  gl_ms: () => clock.ms,
  gl_clear_depth: () => { gl.depthMask(true); gl.clear(gl.DEPTH_BUFFER_BIT); },
  // смешивание: 0 — нет, 1 — обычная прозрачность, 2 — цвет уже умножен на альфу (альфа 0 = свечение)
  gl_state(blend, write, cull, offset) {
    if (blend) { gl.enable(gl.BLEND); gl.blendFunc(blend === 1 ? gl.SRC_ALPHA : gl.ONE, gl.ONE_MINUS_SRC_ALPHA); } else gl.disable(gl.BLEND);
    gl.depthMask(!!write);
    if (cull) gl.enable(gl.CULL_FACE); else gl.disable(gl.CULL_FACE);
    if (offset) { gl.enable(gl.POLYGON_OFFSET_FILL); gl.polygonOffset(-2, -2); } else gl.disable(gl.POLYGON_OFFSET_FILL);
  },
};

// ---------- звук: файлов нет, всё синтезируется ----------
let ac = null, master, noise, reverb;
const TYPES = ['bandpass', 'lowpass', 'highpass'], WAVES = ['sine', 'triangle', 'square', 'sawtooth'];
let bus = null;
const sound = {
  au_init(vol) {
    if (ac) { if (ac.state === 'suspended') ac.resume(); return; }
    try {
      ac = new AudioContext();
    } catch { return; }
    const comp = ac.createDynamicsCompressor();
    comp.connect(ac.destination);
    master = ac.createGain(); master.gain.value = vol; master.connect(comp);
    const n = ac.sampleRate;
    noise = ac.createBuffer(1, n, n);
    const d = noise.getChannelData(0);
    for (let i = 0; i < n; i++) d[i] = Math.random() * 2 - 1;
    // эхо для далёких выстрелов: затухающий шум
    const len = Math.floor(n * 1.3), ir = ac.createBuffer(2, len, n);
    for (let c = 0; c < 2; c++) { const q = ir.getChannelData(c); for (let i = 0; i < len; i++) q[i] = (Math.random() * 2 - 1) * (1 - i / len) ** 4; }
    reverb = ac.createConvolver(); reverb.buffer = ir;
    const g = ac.createGain(); g.gain.value = 0.28; reverb.connect(g).connect(master);
  },
  au_volume: (v) => { if (master) master.gain.value = v; },
  au_ready: () => (ac && ac.state === 'running' ? 1 : 0),
  // шина одного звука: громкость, сторона, приглушение дальностью, доля эха
  au_bus(vol, pan, cutoff, wet) {
    const g = ac.createGain(), f = ac.createBiquadFilter(), p = ac.createStereoPanner();
    g.gain.value = vol; f.type = 'lowpass'; f.frequency.value = cutoff; p.pan.value = pan;
    f.connect(g).connect(p).connect(master);
    if (wet > 0) { const w = ac.createGain(); w.gain.value = wet; p.connect(w).connect(reverb); }
    bus = f;
  },
  au_noise(delay, dur, f0, f1, q, type, gain) {
    const t = ac.currentTime + delay, s = ac.createBufferSource(), f = ac.createBiquadFilter(), g = ac.createGain();
    s.buffer = noise; s.playbackRate.value = 0.7 + Math.random() * 0.6;
    f.type = TYPES[type]; f.Q.value = q;
    f.frequency.setValueAtTime(f0, t); f.frequency.exponentialRampToValueAtTime(Math.max(40, f1), t + dur);
    g.gain.setValueAtTime(gain, t); g.gain.exponentialRampToValueAtTime(0.001, t + dur);
    s.connect(f).connect(g).connect(bus);
    s.start(t, Math.random() * 0.5); s.stop(t + dur + 0.02);
  },
  au_tone(delay, dur, f0, f1, wave, gain) {
    const t = ac.currentTime + delay, o = ac.createOscillator(), g = ac.createGain();
    o.type = WAVES[wave];
    o.frequency.setValueAtTime(f0, t); o.frequency.exponentialRampToValueAtTime(Math.max(20, f1), t + dur);
    g.gain.setValueAtTime(gain, t); g.gain.exponentialRampToValueAtTime(0.001, t + dur);
    o.connect(g).connect(bus);
    o.start(t); o.stop(t + dur + 0.02);
  },
};

// ---------- страница ----------
const images = [];
const css = (c) => `rgba(${c >>> 24},${(c >>> 16) & 255},${(c >>> 8) & 255},${(c & 255) / 255})`;
const page = {
  ui_text(i, n, p, l) { $(str(i, n)).textContent = str(p, l); },
  // строку собирает игра и сама обезвреживает имена игроков (см. esc в hud.rs)
  ui_html(i, n, p, l) { $(str(i, n)).innerHTML = str(p, l); },
  ui_class(i, n, p, l, on) { $(str(i, n)).classList.toggle(str(p, l), !!on); },
  ui_style(i, n, k, kl, p, l) { $(str(i, n)).style.setProperty(str(k, kl), str(p, l)); },
  ui_value(i, n, p, l) { $(str(i, n)).value = str(p, l); },
  ui_focus(i, n, on) { const e = $(str(i, n)); if (on) { e.value = ''; e.focus(); } else e.blur(); },
  ov_clear: () => ctx2d.clearRect(0, 0, innerWidth, innerHeight),
  ov_rect(x, y, w, h, c) { ctx2d.fillStyle = css(c); ctx2d.fillRect(x, y, w, h); },
  ov_circle(x, y, r, c) { ctx2d.fillStyle = css(c); ctx2d.beginPath(); ctx2d.arc(x, y, r, 0, 7); ctx2d.fill(); },
  ov_arc(x, y, r, a, b, w, c) { ctx2d.strokeStyle = css(c); ctx2d.lineWidth = w; ctx2d.beginPath(); ctx2d.arc(x, y, r, a, b); ctx2d.stroke(); },
  ov_line(x0, y0, x1, y1, w, c) { ctx2d.strokeStyle = css(c); ctx2d.lineWidth = w; ctx2d.beginPath(); ctx2d.moveTo(x0, y0); ctx2d.lineTo(x1, y1); ctx2d.stroke(); },
  ov_text(p, n, x, y, size, c) {
    ctx2d.font = `600 ${size}px "Trebuchet MS","Segoe UI",sans-serif`; ctx2d.textAlign = 'center';
    ctx2d.lineWidth = 3; ctx2d.strokeStyle = 'rgba(0,0,0,.6)'; ctx2d.fillStyle = css(c);
    const s = str(p, n); ctx2d.strokeText(s, x, y); ctx2d.fillText(s, x, y);
  },
  ov_new_image(w, h, p, n) {
    const c = document.createElement('canvas'); c.width = w; c.height = h;
    c.getContext('2d').putImageData(new ImageData(new Uint8ClampedArray(bytes(p, n)), w, h), 0, 0);
    return images.push(c) - 1;
  },
  ov_image(i, x, y, w, h, alpha) { ctx2d.globalAlpha = alpha; ctx2d.imageSmoothingEnabled = false; ctx2d.drawImage(images[i], x, y, w, h); ctx2d.globalAlpha = 1; },
};

// Как подключиться к матчу. Обычно он в программе-сервере; если страница лежит там, где сервера нет, это заменит peer.js.
let dial = () => new WebSocket(`${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/ws`);
const system = {
  log: (p, n) => console.log(str(p, n)),
  panic: (p, n) => { const s = str(p, n); console.error(s); fail('Игра остановилась из-за ошибки. Обновите страницу.'); },
  now: () => performance.now(),
  random: () => Math.random(),
  ret: (p, n) => { returned = str(p, n); },
  save: (p, n) => { try { localStorage.setItem(STORE, str(p, n)); } catch { /* хранилище закрыто — играем без настроек */ } },
  net_connect() {
    if (ws) { ws.onclose = null; ws.close(); }
    const w = ws = dial();
    w.onopen = () => wasm.net_open();
    w.onmessage = (e) => { if (ws === w) pass(wasm.net_message, e.data); };
    w.onclose = () => { if (ws === w) { ws = null; wasm.net_close(); } };
  },
  net_send: (p, n) => { if (ws && ws.readyState === 1) ws.send(str(p, n)); },
  mouse_lock(on) {
    if (!on) { if (document.pointerLockElement) document.exitPointerLock(); return; }
    queueMicrotask(() => grab(everLocked)); // не изнутри вызова wasm: ответ может прийти сразу
  },
  host_send() { /* матч работает в другой копии игры, см. host.js */ },
};

// ---------- ввод ----------
// Захват мыши. Сначала просим без ускорения, потом обычный. Сразу после Esc браузер больше секунды отказывает,
// поэтому пробуем ещё раз. Если захват здесь не работал ни разу, играем без него: курсор всё равно скрыт.
let everLocked = false;
async function grab(again) {
  for (const opt of [{ unadjustedMovement: true }, undefined]) {
    try { await canvas.requestPointerLock(opt); return; } catch { /* пробуем следующий способ */ }
  }
  if (again) setTimeout(() => { if (!document.pointerLockElement) grab(false); }, 1300);
  else wasm.lock_changed(everLocked ? 0 : 2);
}
function listen() {
  const typing = () => document.activeElement && /^(INPUT|SELECT|TEXTAREA)$/.test(document.activeElement.tagName);
  addEventListener('keydown', (e) => {
    if (document.activeElement === $('say')) {
      if (e.repeat && e.key === 'Enter') return; // Enter, которым открыли чат, ещё не отпустили
      if (e.code === 'Enter' || e.code === 'NumpadEnter') pass(wasm.ui_event, 'say=' + $('say').value);
      else if (e.code === 'Escape') pass(wasm.ui_event, 'say=');
      return;
    }
    if (typing()) return;
    if (pass(wasm.key, e.code, 1, e.repeat ? 1 : 0)) e.preventDefault();
  });
  addEventListener('keyup', (e) => pass(wasm.key, e.code, 0, 0));
  addEventListener('blur', () => wasm.focus_lost());
  document.addEventListener('mousemove', (e) => wasm.mouse_move(e.movementX || 0, e.movementY || 0, e.clientX / innerWidth, e.clientY / innerHeight));
  document.documentElement.addEventListener('mouseleave', () => wasm.mouse_move(0, 0, -1, -1));
  document.addEventListener('mousedown', (e) => wasm.mouse_button(e.button, 1));
  document.addEventListener('mouseup', (e) => wasm.mouse_button(e.button, 0));
  document.addEventListener('contextmenu', (e) => { if (!e.target.closest('input, textarea')) e.preventDefault(); });
  document.addEventListener('wheel', (e) => wasm.wheel(Math.sign(e.deltaY)), { passive: true });
  document.addEventListener('pointerlockchange', () => {
    const on = document.pointerLockElement === canvas;
    everLocked ||= on;
    wasm.lock_changed(on ? 1 : 0);
  });
  canvas.addEventListener('click', () => pass(wasm.ui_event, 'canvas'));
  // кнопки помечены data-ui, поля — data-set
  document.addEventListener('click', (e) => { const b = e.target.closest('[data-ui]'); if (b) pass(wasm.ui_event, b.dataset.ui); });
  document.addEventListener('input', (e) => { if (e.target.dataset.set) pass(wasm.ui_event, `${e.target.dataset.set}=${e.target.value}`); });
  const size = () => {
    const d = Math.min(devicePixelRatio || 1, 2);
    overlay.width = innerWidth * d; overlay.height = innerHeight * d; ctx2d.setTransform(d, 0, 0, d, 0, 0);
    wasm.resize(innerWidth, innerHeight, devicePixelRatio || 1);
  };
  addEventListener('resize', size);
  // Ctrl+W при приседании закрывает вкладку: пусть браузер переспросит
  addEventListener('beforeunload', (e) => { if (!TEST && wasm.playing()) e.preventDefault(); });
  size();
}

async function start() {
  if (!gl) throw new Error('Браузер не поддерживает WebGL2. Обновите браузер или включите аппаратное ускорение.');
  const get = async (u) => { const r = await fetch(u, { cache: 'no-cache' }); if (!r.ok) throw new Error(`не загрузился ${u}`); return r.arrayBuffer(); };
  const [code, bake, actors, info] = await Promise.all(['game.wasm', 'bake.bin', 'actors.glb', 'info.json'].map(get));
  const { instance, module } = await WebAssembly.instantiate(code, { env: { ...graphics, ...sound, ...page, ...system } });
  wasm = instance.exports; mem = wasm.memory;
  [bake, actors].forEach((f, i) => pass(wasm.file, f, i));
  let saved = null;
  try { saved = JSON.parse(localStorage.getItem(STORE)); } catch { /* настройки испорчены — берём обычные */ }
  const site = JSON.parse(dec.decode(info));
  if (site.host === 'browser') dial = await (await import('./peer.js')).setup(module);
  pass(wasm.start, JSON.stringify({ params, saved, info: site }));
  listen();
  $('loading').classList.add('hidden');
  const loop = () => { requestAnimationFrame(loop); wasm.frame(); };
  requestAnimationFrame(loop);
  // для автоматических проверок
  window.__LAN__ = {
    info: () => { wasm.debug_info(); return JSON.parse(returned); },
    keys: (k) => wasm.debug_keys(k),
    look: (yaw, pitch) => wasm.debug_look(yaw, pitch),
    send: (o) => { if (ws) ws.send(JSON.stringify(o)); },
  };
}
start().catch((e) => { console.error(e); fail(e.message); });
