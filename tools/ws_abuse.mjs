// Шлёт серверу испорченные кадры и запросы, потом проверяет, что обычный игрок по-прежнему играет.
// Запуск: node tools/ws_abuse.mjs [порт]
import net from 'node:net';
import crypto from 'node:crypto';

const port = +(process.argv[2] || 8090);
const head = (key) => `GET /ws HTTP/1.1\r\nHost: localhost:${port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: ${key}\r\n\r\n`;
const frame = (op, body, { mask = true, fin = true, len } = {}) => {
  const n = len ?? body.length, b = [(fin ? 128 : 0) | op];
  const m = mask ? 128 : 0;
  if (n < 126) b.push(m | n);
  else if (n < 65536) b.push(m | 126, n >> 8, n & 255);
  else { b.push(m | 127); const l = Buffer.alloc(8); l.writeBigUInt64BE(BigInt(n)); b.push(...l); }
  const k = crypto.randomBytes(4);
  return mask ? Buffer.concat([Buffer.from(b), k, Buffer.from(body.map((c, i) => c ^ k[i & 3]))]) : Buffer.concat([Buffer.from(b), body]);
};
const T = (s) => Buffer.from(s);
const join = frame(1, T('{"t":"join","name":"Порча","team":-1}'));
const cases = {
  'без маски': [frame(1, T('{"t":"join"}'), { mask: false })],
  'длина 2^60': [frame(1, T('x'), { len: 2 ** 60 })],
  'длина 200 КБ': [frame(1, Buffer.alloc(200000, 97))],
  'неизвестный код': [frame(11, T('x'))],
  'продолжение без начала': [frame(0, T('x'))],
  'битый UTF-8': [join, frame(1, Buffer.from([0xff, 0xfe, 0xc0]))],
  'двоичный кадр': [join, frame(2, crypto.randomBytes(500))],
  'не JSON': [join, frame(1, T('}{')), frame(1, T('[[[[[['.repeat(3000)))],
  'числа с ума': [join, frame(1, T('{"t":"c","c":[[1e308,-1,1e400,null,"x"],[-1],{},7]}'))],
  'случайный шум': [crypto.randomBytes(5000)],
  'половина кадра и обрыв': [join, frame(1, T('{"t":"say","m":"привет"}')).subarray(0, 9)],
  'поток чата': [join, ...Array.from({ length: 400 }, () => frame(1, T('{"t":"say","m":"спам"}')))],
  'чужие настройки': [join, frame(1, T('{"t":"host","size":0}'))],
};
const run = (name, frames) => new Promise((ok) => {
  const s = net.connect(port, '127.0.0.1', () => s.write(head(crypto.randomBytes(16).toString('base64'))));
  let up = false, end = 'соединение живо';
  s.on('data', () => { if (!up) { up = true; frames.forEach((f) => s.write(f)); } });
  s.on('error', () => {});
  s.on('close', () => { end = 'сервер закрыл'; });
  setTimeout(() => { console.log(`${name}: ${up ? end : 'нет рукопожатия'}`); s.destroy(); ok(); }, 900);
});
const raw = (name, text) => new Promise((ok) => {
  let got = '';
  const s = net.connect(port, '127.0.0.1', () => s.write(text));
  s.on('data', (d) => { got += d; });
  s.on('error', () => {});
  setTimeout(() => { console.log(`${name}: ${got.split('\r\n')[0] || 'без ответа'}`); s.destroy(); ok(); }, 900);
});

// обычный игрок сидит всё это время и считает снимки
const ws = new WebSocket(`ws://127.0.0.1:${port}/ws`);
let snaps = 0, says = 0, size = 5;
ws.onopen = () => ws.send(JSON.stringify({ t: 'join', name: 'Честный', team: -1 }));
ws.onmessage = (e) => {
  const m = JSON.parse(e.data);
  if (m.t === 'p') ws.send(JSON.stringify({ t: 'p', s: m.s }));
  if (m.size !== undefined) size = m.size;
  if (m.t === 's') { snaps++; says += m.ev.filter((v) => v.e === 'say').length; }
};
await new Promise((ok, no) => { setTimeout(ok, 500); ws.onerror = no; });
const t0 = Date.now(), s0 = snaps;
await Promise.all([
  ...Object.entries(cases).map(([k, v]) => run(k, v)),
  raw('огромный заголовок', 'GET / HTTP/1.1\r\nX: ' + 'a'.repeat(300000)),
  raw('не HTTP', '\x00\x01\x02\r\n\r\n'),
  raw('выход из папки', 'GET /../../etc/passwd HTTP/1.1\r\nHost: x\r\n\r\n'),
  raw('другой метод', 'DELETE / HTTP/1.1\r\nHost: x\r\n\r\n'),
]);
await new Promise((ok) => setTimeout(ok, 1500));
const rate = (snaps - s0) / ((Date.now() - t0) / 1000);
const good = ws.readyState === 1 && rate > 27 && says <= 3 && size === 5;
console.log(`честный игрок: ${rate.toFixed(1)} снимков/с, сообщений в чате ${says}, бойцов на сторону ${size} — ${good ? 'всё в порядке' : 'ОШИБКА'}`);
process.exit(good ? 0 : 1);
