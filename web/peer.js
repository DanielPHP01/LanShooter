// Игра без сервера, для страницы на GitHub Pages. Матч ведёт вкладка хозяина (host.js), друзья подключаются к ней напрямую
// по WebRTC. Знакомят браузеры записки через relay.js. Хозяин придумывает пароль, один на всех друзей: кто его ввёл, тот и вошёл.
// Если серверы записок недоступны, остаётся старый способ: люди сами передают друг другу ссылку и ответный код.
import { mailbox, randomId, through } from './relay.js';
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

// ---------- соединение ----------
// Описание соединения без лишних строк.
const slim = (sdp) => sdp.split('\r\n').filter((l) => l && !/^a=candidate:\S+ \d+ tcp/i.test(l) && !/^a=(extmap-allow-mixed|msid-semantic)/.test(l));
// Оно же строкой, которую человек может переслать.
async function pack(id, sdp) {
  const b = await through([id, ...slim(sdp)].join('\n'), new CompressionStream('deflate-raw'));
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
  setTimeout(done, 2500);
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
let friends = 0;
function say(text, good) { $('peerMsg').textContent = text; $('peerMsg').classList.toggle('good', !!good); }
const saying = (e, text) => { console.error(e); say(text); };
// Канал с другом открыт: пускаем его в матч.
function serve(dc, end) {
  let c = null;
  dc.onmessage = ({ data }) => {
    if (data === 'hi') { // друг нажал «Играть»; если не в первый раз, прежнее соединение с матчем закрываем
      c?.close();
      c = connect(false, { text: (s) => { if (dc.readyState === 'open' && dc.bufferedAmount < MAX) dc.send(s); }, end });
    } else if (typeof data === 'string' && data.length < MAX) c?.send(data);
  };
  friends++;
  show();
  return () => { c?.close(); friends--; show(); };
}

// Пароль: без похожих знаков (0 и O, 1, I и L), чтобы его можно было продиктовать.
const SIGNS = '23456789ABCDEFGHJKMNPQRSTUVWXYZ', SHORT = 6;
function newPass() {
  let s = '';
  while (s.length < 8) for (const b of crypto.getRandomValues(new Uint8Array(16))) if (b < 248 && s.length < 8) s += SIGNS[b % 31];
  return `${s.slice(0, 4)}-${s.slice(4)}`;
}
// Как ни введи — с пробелами, маленькими буквами или русскими «К» и «Е» вместо таких же латинских — пароль тот же.
const same = (s) => s.normalize('NFKC').toUpperCase().replace(/[^\p{L}\p{N}]/gu, '').replace(/[АВЕКМНОРСТУХ]/g, (c) => 'ABEKMHOPCTYX'['АВЕКМНОРСТУХ'.indexOf(c)]);

// Комната. Пока вкладка открыта, по паролю заходят сколько угодно раз.
const ROOM = 'osobnyak.room', LAST = 'osobnyak.pass', MANY = 16;
let room = null, saved = null;
const guests = new Map(); // друг и номер его попытки → { reply }
const store = () => { try { localStorage.setItem(ROOM, JSON.stringify(saved)); } catch { /* пароль проживёт до перезагрузки */ } };
async function knocked({ from, n, sdp }) {
  if (!/^[0-9a-f]{8,40}$/.test(from) || typeof sdp !== 'string') return;
  const id = `${from}/${+n}`, old = guests.get(id), box = room?.box;
  if (!box) return;
  if (old) { if (old.reply) box.send(from, old.reply); return; }
  if (guests.size >= MANY) return;
  const g = {};
  guests.set(id, g);
  let leave = null;
  const [pc, end] = peer(() => { guests.delete(id); leave?.(); });
  setTimeout(() => { if (!leave) end(); }, 45000);
  pc.onconnectionstatechange = () => { if (pc.connectionState === 'failed') end(); };
  pc.ondatachannel = ({ channel: dc }) => {
    dc.onclose = end;
    const start = () => { leave ||= serve(dc, end); };
    if (dc.readyState === 'open') start(); else dc.onopen = start;
  };
  try {
    await pc.setRemoteDescription({ type: 'offer', sdp });
    await pc.setLocalDescription();
    await gathered(pc);
    g.reply = { n, sdp: slim(pc.localDescription.sdp).join('\r\n') + '\r\n' };
    box.send(from, g.reply);
  } catch (e) { console.error(e); end(); }
}
async function openRoom(pass) {
  if (room && !pass) return;
  await closeRoom();
  if (pass || !saved?.pass) saved = { pass: pass || newPass() };
  saved.open = true;
  store();
  const me = room = { box: null, up: false, tried: false };
  // в двух вкладках один пароль вёл бы то в одну, то в другую игру
  const alone = await new Promise((ok) => {
    if (!navigator.locks) return ok(true);
    me.gone = navigator.locks.request(ROOM, { ifAvailable: true }, (lock) => { ok(!!lock); return lock && new Promise((free) => { me.free = free; }); });
  });
  if (room !== me) return me.free?.();
  if (!alone) { room = null; show(); return say('Вход уже открыт в другой вкладке с игрой.'); }
  const box = await mailbox(same(saved.pass), 'host', knocked, (up) => { me.up = up; if (up) me.tried = true; show(); });
  if (room !== me) { box.close(); return; }
  me.box = box;
  setTimeout(() => { me.tried = true; if (room === me) show(); }, 8000);
  show();
}
function closeRoom() {
  const old = room;
  room = null;
  old?.box?.close();
  old?.free?.();
  return old?.gone; // замок отпускается не сразу
}
function show() {
  const open = !!room;
  const count = friends ? `Друзей в игре: ${friends}. Не закрывайте вкладку: матч идёт в ней.` : open ? `Вход открыт, пароль ${saved.pass}. Не закрывайте вкладку: матч идёт в ней.` : '';
  for (const e of document.querySelectorAll('.friends')) e.textContent = count;
  if ($('roomPass')) {
    if (document.activeElement !== $('roomPass')) $('roomPass').value = saved?.pass || '';
    $('roomShut').textContent = open ? 'Закрыть вход' : 'Открыть вход';
    const bad = open && !room.up && room.tried;
    $('byCode').classList.toggle('hidden', !bad);
    if ($('codeWay').classList.contains('hidden')) {
      if (bad) say('Серверы, которые знакомят браузеры, не отвечают. Пробую ещё, а пока можно соединиться по коду.');
      else say(!open ? 'Вход закрыт: по паролю никто не зайдёт.' : !room.up ? 'Открываю вход…' : friends ? `Друзей в игре: ${friends}.` : 'Вход открыт. Ждём друзей.', open);
    }
  }
}

// Запасной способ, по коду.
let offer = null; // приглашение, на которое ещё не ответили
async function invite() {
  $('codeWay').classList.remove('hidden');
  if (offer) return;
  $('peerOut').value = ''; $('peerIn').value = '';
  say('Готовлю ссылку…', true);
  const me = offer = { id: randomId(4), used: false };
  let leave = null;
  const [pc, end] = peer(() => {
    if (leave) leave(); else say('Не соединилось. Обоим лучше выключить VPN; потом нажмите «Другая ссылка».');
    if (offer === me) offer = null;
  });
  me.pc = pc;
  const dc = pc.createDataChannel('game');
  dc.onopen = () => { leave = serve(dc, end); if (offer === me) offer = null; say('Друг подключился. Чтобы позвать ещё одного, нажмите «Другая ссылка».', true); };
  dc.onclose = end;
  pc.onconnectionstatechange = () => { if (pc.connectionState === 'failed') end(); };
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

// ---------- друг ----------
let channel = null, waiting = null, gone = false; // gone — связи нет и сама она не вернётся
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
function linked(dc) {
  channel = dc;
  dc.onmessage = ({ data }) => waiting?.onmessage?.({ data });
  $('invite').classList.add('hidden');
  $('menuMsg').textContent = 'Вы подключены к игре друга. Нажмите «Играть».';
}
function unlinked() {
  channel = null;
  $('invite').classList.remove('hidden');
  if (waiting) { waiting.readyState = 3; waiting.onclose?.(); }
}
// По паролю: предлагаем соединение и повторяем, пока хозяин не ответит. Если связь пропала, всё сначала.
async function seek(pass) {
  const me = randomId(), sleep = (ms) => new Promise((ok) => setTimeout(ok, ms));
  let n = 0, onReply = null, poke = null;
  $('invite').classList.remove('hidden');
  say('Ищу игру друга…', true);
  const box = await mailbox(same(pass), me, (note) => { if (note.n === n) onReply?.(note.sdp); }, (up) => { if (up) poke?.(); });
  for (;;) {
    n++;
    let lost;
    const over = new Promise((ok) => { lost = ok; });
    const [pc, end] = peer(() => lost());
    const dc = pc.createDataChannel('game');
    const opened = new Promise((ok) => { dc.onopen = () => ok(true); });
    dc.onclose = end;
    pc.onconnectionstatechange = () => { if (pc.connectionState === 'failed') end(); };
    await pc.setLocalDescription();
    await gathered(pc);
    const reply = new Promise((ok) => { onReply = ok; });
    const hello = { from: me, n, sdp: slim(pc.localDescription.sdp).join('\r\n') + '\r\n' };
    let sdp = null;
    const since = performance.now();
    for (let k = 0; !sdp; k++) {
      box.send('host', hello);
      sdp = await Promise.race([reply, sleep(k < 5 ? 1500 : 4000), new Promise((ok) => { poke = () => ok(null); })]);
      if (!sdp && performance.now() - since > 4000) {
        if (box.ready()) say('Игры с таким паролем пока нет. Проверьте пароль. Если он верный, ждите: когда друг откроет игру, вы войдёте сами.', true);
        else say('Серверы, которые знакомят браузеры, не отвечают. Проверьте интернет или попросите у друга ссылку с кодом.');
      }
    }
    say('Друг найден, соединяюсь…', true);
    await pc.setRemoteDescription({ type: 'answer', sdp }).catch(end);
    if (await Promise.race([opened, over, sleep(25000)])) {
      linked(dc);
      await over;
      unlinked();
      say('Связь с другом пропала. Подключаюсь снова…');
    } else {
      end();
      say('Напрямую соединиться не вышло. Выключите VPN на обоих компьютерах. Пробую ещё раз…');
    }
    await sleep(3000);
  }
}
async function answer(code) {
  $('codeWay').classList.remove('hidden');
  $('invite').classList.remove('hidden');
  say('Готовлю ответ…', true);
  let id, sdp;
  try { [id, sdp] = await unpack(code); } catch { return say('Ссылка повреждена. Попросите друга прислать новую.'); }
  const [pc, end] = peer(() => {
    gone = true;
    say('Связь с хозяином игры пропала. Попросите у него новую ссылку.');
    unlinked();
  });
  pc.ondatachannel = ({ channel: dc }) => {
    dc.onopen = () => linked(dc);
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
async function copy(text, button) {
  try { await navigator.clipboard.writeText(text); } catch {
    const t = document.body.appendChild(document.createElement('textarea'));
    t.value = text; t.select(); document.execCommand('copy'); t.remove();
  }
  const was = button.textContent;
  button.textContent = 'Скопировано';
  setTimeout(() => { button.textContent = was; }, 1500);
}
const HOST = `<h2>Позвать друзей</h2>
  <label>Пароль, один на всех. Друзья открывают эту же страницу и вводят его в меню.
    <input id="roomPass" class="pass" maxlength="40" autocomplete="off" spellcheck="false"></label>
  <button id="roomCopy" class="play">Скопировать пароль</button>
  <div class="teams"><button id="roomNew" class="team">Новый пароль</button><button id="roomLink" class="team">Скопировать ссылку</button><button id="roomShut" class="team">Закрыть вход</button></div>
  <button id="byCode" class="team wide hidden">Соединиться по коду</button>
  <div id="codeWay" class="hidden">
    <label>1. Отправьте другу эту ссылку. Она на одного человека.<textarea id="peerOut" readonly rows="3"></textarea></label>
    <div class="teams"><button id="peerCopy" class="team">Скопировать</button><button id="peerNew" class="team">Другая ссылка</button></div>
    <label>2. Друг пришлёт в ответ код. Вставьте его сюда.<textarea id="peerIn" rows="3"></textarea></label>
  </div>
  <div id="peerMsg" class="msg"></div>
  <button id="peerClose" class="team wide">Готово</button>
  <p class="sub">Можно вписать свой пароль, от ${SHORT} знаков. Ссылка открывает игру сразу с паролем. После смены пароля старый не работает.</p>`;
const JOIN = `<div class="join"><input id="pass" class="pass" maxlength="40" autocomplete="off" spellcheck="false" placeholder="Пароль от друга"><button id="passGo" class="team">Войти к другу</button></div>`;
const GUEST = `<h2>Игра с другом</h2>
  <p id="passNow" class="sub"></p>
  <div id="codeWay" class="hidden">
    <label>Отправьте этот код тому, кто прислал ссылку. Когда он вставит код у себя, это окно закроется само.<textarea id="peerOut" readonly rows="3"></textarea></label>
    <button id="peerCopy" class="play">Скопировать</button>
    <p class="sub">В коде есть сетевой адрес вашего компьютера: отправляйте его только другу.</p>
  </div>
  <div id="peerMsg" class="msg"></div>
  <div class="teams"><button id="peerAlone" class="team">Играть без друга</button></div>`;

// Выключатель: файл switch.txt в репозитории. Проверяем при входе и раз в минуту; если его не достать, игра включена.
async function off() {
  try {
    const r = await fetch('switch.txt', { cache: 'no-store' });
    return r.ok && /^\s*off\b/i.test(await r.text());
  } catch { return false; }
}
async function watch() {
  if (!await off()) return false;
  closeRoom();
  [...conns.values()].forEach((c) => c.end()); // матч закончен у всех, и страница уходит без вопроса «покинуть сайт?»
  worker?.terminate();
  if (waiting) { waiting.readyState = 3; waiting.onclose?.(); }
  location.replace('off.html' + location.hash);
  return true;
}

export async function setup(module) {
  game = module;
  if (await watch()) await new Promise(() => {}); // страница уже уходит
  setInterval(watch, 60000);
  addEventListener('hashchange', () => location.reload());
  const [, kind, code] = /^#([ir])=(.+)/.exec(location.hash) || [];
  document.body.insertAdjacentHTML('beforeend', `<div id="invite" class="screen hidden"><div class="panel">${code ? GUEST : HOST}</div></div>`);
  $('peerCopy').onclick = (e) => copy($('peerOut').value, e.target);
  if (code) {
    $('bots').classList.add('hidden'); // это решает хозяин игры
    $('peerAlone').onclick = () => { location.hash = ''; };
    let pass = code;
    if (kind === 'r') {
      try { pass = decodeURIComponent(code); } catch { /* в самом пароле был знак % */ }
      $('passNow').textContent = `Пароль: ${pass}`;
      try { localStorage.setItem(LAST, pass); } catch { /* в следующий раз введут заново */ }
    }
    (kind === 'r' ? seek : answer)(pass).catch((e) => saying(e, 'Браузер не смог создать соединение.'));
    return guest;
  }
  try { saved = JSON.parse(localStorage.getItem(ROOM)); } catch { /* начнём с нового пароля */ }
  const failed = (e) => saying(e, 'Браузер не смог создать соединение.');
  for (const at of ['lan', 'host']) $(at).insertAdjacentHTML('afterend', '<button class="team wide" data-friend>Позвать друзей</button><div class="friends"></div>');
  document.querySelectorAll('[data-friend]').forEach((b) => { b.onclick = () => { $('invite').classList.remove('hidden'); openRoom().catch(failed); show(); }; });
  $('lan').insertAdjacentHTML('afterend', JOIN);
  try { $('pass').value = localStorage.getItem(LAST) || ''; } catch { /* поле останется пустым */ }
  const enter = () => {
    const pass = $('pass').value.trim();
    if (same(pass).length < SHORT) $('menuMsg').textContent = `Введите пароль от друга: в нём не меньше ${SHORT} знаков.`;
    else location.hash = `r=${encodeURIComponent(pass)}`; // дальше страница откроется заново, уже как гость
  };
  $('passGo').onclick = enter;
  $('pass').onkeydown = (e) => { if (e.key === 'Enter') enter(); };
  $('roomCopy').onclick = (e) => copy(saved.pass, e.target);
  $('roomLink').onclick = (e) => copy(`${location.origin}${location.pathname}#r=${encodeURIComponent(saved.pass)}`, e.target);
  $('roomNew').onclick = () => openRoom(newPass()).catch(failed);
  $('roomPass').onkeydown = (e) => { if (e.key === 'Enter') e.target.blur(); };
  $('roomPass').onchange = ({ target }) => {
    const pass = target.value.trim();
    if (same(pass).length >= SHORT) return openRoom(pass).catch(failed);
    target.value = saved.pass;
    say(`Пароль слишком короткий: нужно не меньше ${SHORT} букв и цифр.`);
  };
  $('roomShut').onclick = () => {
    if (!room) return openRoom().catch(failed);
    closeRoom();
    saved.open = false;
    store();
    show();
  };
  $('byCode').onclick = () => invite().catch((e) => { offer = null; failed(e); });
  $('peerNew').onclick = () => { offer?.pc.close(); offer = null; invite().catch(failed); };
  $('peerIn').oninput = (e) => accept(e.target.value);
  $('peerClose').onclick = () => { $('codeWay').classList.add('hidden'); $('invite').classList.add('hidden'); };
  if (saved?.open) openRoom().catch(failed); // страницу перезагрузили: пароль снова работает
  return own;
}
