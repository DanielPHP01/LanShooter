// Игра без сервера, для страницы на GitHub Pages. Матч ведёт вкладка хозяина (host.js), друзья подключаются к ней напрямую
// по WebRTC. Посредника, который познакомил бы два браузера, нет, поэтому люди сами передают друг другу ссылку и ответ.
const $ = (id) => document.getElementById(id);
// Эти серверы только подсказывают браузеру его внешний адрес; игра через них не идёт.
const RTC = { iceServers: [{ urls: ['stun:stun.l.google.com:19302', 'stun:stun.cloudflare.com:3478'] }] };
const MAX = 65536; // длиннее сообщений в игре не бывает; столько же терпим неотправленного

// ---------- матч в фоновом потоке ----------
let game, worker = null, count = 0;
const conns = new Map(); // номер соединения → { text, end }
function connect(own, on) {
  if (!worker) {
    worker = new Worker(new URL('host.js', import.meta.url));
    const stop = () => { worker?.terminate(); worker = null; const all = [...conns.values()]; conns.clear(); all.forEach((c) => c.end()); };
    worker.onmessage = ({ data }) => { if (data) conns.get(data[0])?.text(data[1]); else stop(); };
    worker.onerror = stop;
    worker.postMessage(['start', game]);
  }
  const id = ++count, w = worker;
  conns.set(id, on);
  w.postMessage(['open', id, own]);
  return {
    send: (s) => { if (conns.has(id)) w.postMessage(['text', id, s]); },
    close: () => { if (conns.delete(id)) w.postMessage(['close', id]); },
  };
}

// Снаружи всё выглядит как WebSocket: boot.js не знает, куда подключён.
const socket = () => ({ readyState: 0, onopen: null, onmessage: null, onclose: null });
function own() {
  const s = socket();
  const c = connect(true, { text: (data) => s.onmessage?.({ data }), end: () => { s.readyState = 3; s.onclose?.(); } });
  s.send = c.send;
  s.close = () => { s.readyState = 3; c.close(); };
  setTimeout(() => { s.readyState = 1; s.onopen?.(); });
  return s;
}

// ---------- приглашение: описание соединения, сжатое в строку для ссылки ----------
const through = async (data, stream) => new Uint8Array(await new Response(new Blob([data]).stream().pipeThrough(stream)).arrayBuffer());
async function pack(id, sdp) {
  const lines = sdp.split('\r\n').filter((l) => l && !/^a=candidate:\S+ \d+ tcp/i.test(l) && !/^a=(extmap-allow-mixed|msid-semantic)/.test(l));
  const b = await through([id, ...lines].join('\n'), new CompressionStream('deflate-raw'));
  return btoa(String.fromCharCode(...b)).replaceAll('+', '-').replaceAll('/', '_').replaceAll('=', '');
}
async function unpack(code) {
  const b = Uint8Array.from(atob(code.replaceAll('-', '+').replaceAll('_', '/')), (c) => c.charCodeAt(0));
  const [id, ...lines] = new TextDecoder().decode(await through(b, new DecompressionStream('deflate-raw'))).split('\n');
  if (lines[0] !== 'v=0') throw new Error('не приглашение');
  return [id, lines.join('\r\n') + '\r\n'];
}
// Ждём все адреса сразу, потому что дослать их потом нечем. Если подсказка внешнего адреса не отвечает, хватит и местных.
const gathered = (pc) => new Promise((done) => {
  const check = () => { if (pc.iceGatheringState === 'complete') done(); };
  pc.addEventListener('icegatheringstatechange', check);
  check();
  setTimeout(done, 3000);
});
const links = new Set();
function peer(lost) {
  const pc = new RTCPeerConnection(RTC);
  let over = false;
  const end = () => { if (!over) { over = true; links.delete(pc); pc.close(); lost(); } };
  links.add(pc);
  return [pc, end];
}
addEventListener('pagehide', () => links.forEach((pc) => pc.close()));

// ---------- хозяин ----------
let offer = null, friends = 0; // offer — приглашение, на которое ещё не ответили
function say(text, good) { $('peerMsg').textContent = text; $('peerMsg').classList.toggle('good', !!good); }
async function invite() {
  $('invite').classList.remove('hidden');
  if (offer) return;
  $('peerOut').value = ''; $('peerIn').value = '';
  say('Готовлю ссылку…', true);
  const me = offer = { id: Math.random().toString(36).slice(2, 8), used: false };
  let c = null, joined = false;
  const [pc, end] = peer(() => {
    c?.close(); c = null;
    if (joined) friends--; else say('Не соединилось. Обоим лучше выключить VPN; потом нажмите «Новая ссылка».');
    if (offer === me) offer = null;
    show();
  });
  me.pc = pc;
  const dc = pc.createDataChannel('game');
  dc.onopen = () => { joined = true; friends++; if (offer === me) offer = null; say('Друг подключился. Чтобы позвать ещё одного, нажмите «Новая ссылка».', true); show(); };
  dc.onclose = end;
  pc.onconnectionstatechange = () => { if (pc.connectionState === 'failed') end(); };
  dc.onmessage = ({ data }) => {
    if (data === 'hi') { // друг нажал «Играть»; если не в первый раз, прежнее соединение с матчем закрываем
      c?.close();
      c = connect(false, { text: (s) => { if (dc.readyState === 'open' && dc.bufferedAmount < MAX) dc.send(s); }, end });
    } else if (typeof data === 'string' && data.length < MAX) c?.send(data);
  };
  await pc.setLocalDescription();
  await gathered(pc);
  $('peerOut').value = location.origin + location.pathname + '#i=' + await pack(me.id, pc.localDescription.sdp);
  say('');
}
async function accept(text) {
  const code = text.replace(/\s/g, '');
  if (!code) return say('');
  let id, sdp;
  try { [id, sdp] = await unpack(code.split('#i=').pop()); } catch { return say('Это не ответ друга. Скопируйте его целиком.'); }
  if (sdp.includes('a=setup:actpass')) return say('Это ссылка для друга, а сюда нужен его ответ.');
  if (offer?.id !== id) return say('Это ответ на другую ссылку. Отправьте другу ту, что выше.');
  if (offer.used) return;
  offer.used = true;
  say('Соединяюсь…', true);
  try { await offer.pc.setRemoteDescription({ type: 'answer', sdp }); } catch { offer.used = false; say('Ответ повреждён. Скопируйте его целиком.'); }
}
function show() {
  for (const e of document.querySelectorAll('.friends')) e.textContent = friends ? `Друзей в игре: ${friends}. Не закрывайте вкладку: матч идёт в ней.` : '';
}

// ---------- друг ----------
let channel = null, waiting = null, gone = false;
function guest() {
  const s = socket();
  s.send = (t) => { if (channel?.readyState === 'open') channel.send(t); };
  s.close = () => { s.readyState = 3; if (waiting === s) waiting = null; };
  waiting = s;
  setTimeout(() => {
    if (channel?.readyState === 'open') { channel.send('hi'); s.readyState = 1; s.onopen?.(); } else if (gone) s.onclose?.();
  });
  return s;
}
// Пока человек пересылает код, хозяин молчит. Браузер стучится к нему 15 секунд и бросает, а роутер ещё через полминуты
// закрывает проход, и вставленный код уже не помогает. Тот же адрес под новой меткой браузер считает новым и стучится дальше.
function knock(pc, sdp) {
  const list = sdp.split('\r\n').filter((l) => l.startsWith('a=candidate:'));
  let n = 1000;
  const timer = setInterval(() => {
    if (channel || pc.connectionState === 'closed') return clearInterval(timer);
    if (pc.iceConnectionState === 'connected') return;
    for (const l of list) pc.addIceCandidate({ candidate: l.slice(2).replace(/^candidate:\S+/, `candidate:${++n}`), sdpMid: '0' }).catch(() => {});
  }, 4000);
}
async function answer(code) {
  $('invite').classList.remove('hidden');
  say('Готовлю ответ…', true);
  let id, sdp;
  try { [id, sdp] = await unpack(code); } catch { return say('Ссылка повреждена. Попросите друга прислать новую.'); }
  const [pc, end] = peer(() => {
    gone = true;
    say('Связь с хозяином игры пропала. Попросите у него новую ссылку.');
    $('invite').classList.remove('hidden');
    if (waiting) { waiting.readyState = 3; waiting.onclose?.(); }
  });
  pc.ondatachannel = ({ channel: dc }) => {
    dc.onopen = () => { channel = dc; $('invite').classList.add('hidden'); $('menuMsg').textContent = 'Соединение с другом есть. Нажмите «Играть».'; };
    dc.onmessage = ({ data }) => waiting?.onmessage?.({ data });
    dc.onclose = end;
  };
  pc.onconnectionstatechange = () => { if (pc.connectionState === 'failed' && channel) end(); };
  await pc.setRemoteDescription({ type: 'offer', sdp });
  await pc.setLocalDescription();
  knock(pc, sdp);
  await gathered(pc);
  $('peerOut').value = await pack(id, pc.localDescription.sdp);
  say('');
}

// ---------- страница ----------
async function copy() {
  $('peerOut').select();
  try { await navigator.clipboard.writeText($('peerOut').value); } catch { document.execCommand('copy'); }
  $('peerCopy').textContent = 'Скопировано';
  setTimeout(() => { $('peerCopy').textContent = 'Скопировать'; }, 1500);
}
const HOST = `<h2>Позвать друга</h2>
  <label>1. Отправьте другу эту ссылку. Она на одного человека.<textarea id="peerOut" readonly rows="3"></textarea></label>
  <button id="peerCopy" class="team">Скопировать</button>
  <label>2. Друг пришлёт в ответ код. Вставьте его сюда.<textarea id="peerIn" rows="3"></textarea></label>
  <div id="peerMsg" class="msg"></div>
  <div class="teams"><button id="peerNew" class="team">Новая ссылка</button><button id="peerClose" class="team">Закрыть</button></div>
  <p class="sub">В ссылке и в коде есть сетевые адреса компьютеров: отправляйте их только друзьям.</p>`;
const GUEST = `<h2>Вас зовут в игру</h2>
  <label>Отправьте этот код тому, кто прислал ссылку. Когда он вставит код у себя, это окно закроется само.<textarea id="peerOut" readonly rows="3"></textarea></label>
  <button id="peerCopy" class="play">Скопировать</button>
  <div id="peerMsg" class="msg"></div>
  <div class="teams"><button id="peerAlone" class="team">Играть без друга</button></div>
  <p class="sub">В коде есть сетевой адрес вашего компьютера: отправляйте его только другу.</p>`;
export function setup(module) {
  game = module;
  const code = /^#i=(.+)/.exec(location.hash)?.[1];
  document.body.insertAdjacentHTML('beforeend', `<div id="invite" class="screen hidden"><div class="panel">${code ? GUEST : HOST}</div></div>`);
  $('peerCopy').onclick = copy;
  if (code) {
    $('peerAlone').onclick = () => { location.hash = ''; location.reload(); };
    answer(code).catch((e) => { console.error(e); say('Браузер не смог создать соединение.'); });
    return guest;
  }
  const open = () => invite().catch((e) => { console.error(e); offer = null; say('Браузер не смог создать соединение.'); });
  for (const at of ['lan', 'host']) $(at).insertAdjacentHTML('afterend', '<button class="team wide" data-friend>Позвать друга по ссылке</button><div class="friends"></div>');
  document.querySelectorAll('[data-friend]').forEach((b) => { b.onclick = open; });
  $('peerNew').onclick = () => { offer?.pc.close(); offer = null; open(); };
  $('peerClose').onclick = () => $('invite').classList.add('hidden');
  $('peerIn').oninput = (e) => accept(e.target.value);
  return own;
}
