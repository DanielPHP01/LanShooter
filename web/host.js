// Матч в фоновом потоке страницы: вторая копия game.wasm, в которой работают только правила и боты (client/src/host.rs).
// Поток нужен, чтобы матч шёл ровно, даже когда вкладка свёрнута или кадр рисуется долго.
'use strict';
let wasm, last = 0;
const dec = new TextDecoder(), enc = new TextEncoder();
const str = (p, n) => dec.decode(new Uint8Array(wasm.memory.buffer, p, n));
const env = {
  host_send: (c, p, n) => postMessage([c, str(p, n)]),
  log: (p, n) => console.log(str(p, n)),
  panic: (p, n) => console.error(str(p, n)),
  now: () => performance.now(),
  random: () => Math.random(),
};
const actions = {
  start(module) {
    for (const i of WebAssembly.Module.imports(module)) env[i.name] ||= () => 0; // графика и звук здесь не нужны
    wasm = new WebAssembly.Instance(module, { env }).exports;
    wasm.host_start();
    last = performance.now();
    setInterval(safe(() => { const t = performance.now(); wasm.host_advance((t - last) / 1000); last = t; }), 4);
  },
  open: (c, own) => wasm.host_open(c, own ? 1 : 0),
  text(c, s) {
    const b = enc.encode(s), p = wasm.alloc(b.length);
    new Uint8Array(wasm.memory.buffer, p, b.length).set(b);
    wasm.host_message(c, p, b.length);
  },
  close: (c) => wasm.host_close(c),
};
// После ошибки продолжать нельзя: сообщаем странице и останавливаемся.
function safe(f) {
  return (...a) => { try { f(...a); } catch (e) { console.error(e); postMessage(null); close(); } };
}
onmessage = safe(({ data: [what, ...a] }) => actions[what](...a));
