// Сервер игры: раздаёт клиент по HTTP и ведёт матч по WebSocket. Запуск: node server/server.js [порт]
import http from 'http';
import fs from 'fs';
import path from 'path';
import os from 'os';
import { fileURLToPath } from 'url';
import { attachWs } from './ws.js';
import { Game } from './game.js';
import { DT } from '../shared/movement.js';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const PORT = +(process.argv[2] || process.env.PORT || 8090);
const ALLOWED = ['client', 'shared', 'vendor'];
const MIME = { '.html': 'text/html; charset=utf-8', '.js': 'text/javascript; charset=utf-8', '.css': 'text/css; charset=utf-8',
  '.png': 'image/png', '.json': 'application/json', '.txt': 'text/plain; charset=utf-8', '.ico': 'image/x-icon' };

const server = http.createServer((req, res) => {
  let url = decodeURIComponent((req.url || '/').split('?')[0]);
  if (url === '/' || url === '/index.html') url = '/client/index.html';
  const rel = path.normalize(url).replace(/^([/\\])+/, '');
  const top = rel.split(/[/\\]/)[0];
  const file = path.join(ROOT, rel);
  if (!ALLOWED.includes(top) || !file.startsWith(ROOT + path.sep)) { res.writeHead(404); res.end('not found'); return; }
  fs.readFile(file, (err, data) => {
    if (err) { res.writeHead(404); res.end('not found'); return; }
    res.writeHead(200, { 'Content-Type': MIME[path.extname(file)] || 'application/octet-stream', 'Cache-Control': 'no-cache' });
    res.end(data);
  });
});

const game = new Game((s) => console.log(new Date().toLocaleTimeString('ru-RU'), s), process.env.LAN_DEV === '1');

attachWs(server, (conn) => {
  let player = null;
  conn.on('message', (m) => {
    if (!player) {
      if (m.t !== 'join') return;
      player = game.join(conn, m.name, m.team);
      if (!player) { conn.send({ t: 'full' }); conn.close(); return; }
      conn.send({ t: 'w', id: player.id, team: player.team });
      return;
    }
    game.onMessage(player, m);
  });
  conn.on('close', () => { if (player) game.leave(player); });
});

// Цикл 60 Гц с накоплением времени: setInterval в Windows и macOS неточен, поэтому догоняем пропущенные такты.
let last = process.hrtime.bigint(), acc = 0;
setInterval(() => {
  const now = process.hrtime.bigint();
  acc += Number(now - last) / 1e9; last = now;
  let n = 0;
  while (acc >= DT && n < 10) { game.tick(); acc -= DT; n++; }
  if (n >= 10) acc = 0;
}, 4);

server.listen(PORT, '0.0.0.0', () => {
  const ips = Object.values(os.networkInterfaces()).flat().filter((i) => i && i.family === 'IPv4' && !i.internal).map((i) => i.address);
  console.log('──────────────────────────────────────────────');
  console.log(' Особняк 5×5 — сервер запущен (Ilbirs Games)');
  console.log(` На этом компьютере:  http://localhost:${PORT}`);
  for (const ip of ips) console.log(` Другим в сети:       http://${ip}:${PORT}`);
  console.log(' Остановить: Ctrl+C');
  console.log('──────────────────────────────────────────────');
});
server.on('error', (e) => {
  if (e.code === 'EADDRINUSE') console.error(`Порт ${PORT} занят. Запустите с другим портом: node server/server.js 8091`);
  else console.error(e);
  process.exit(1);
});
