// Держит соединение с сервером N секунд как обычный игрок и сообщает, если сервер его закрыл.
const port = process.argv[2] || 8090, secs = +(process.argv[3] || 75);
const ws = new WebSocket(`ws://127.0.0.1:${port}/ws`);
let seq = 0, snaps = 0, t0 = Date.now(), timer;
ws.onopen = () => {
  ws.send(JSON.stringify({ t: 'join', name: 'Тест', team: -1 }));
  timer = setInterval(() => ws.send(JSON.stringify({ t: 'c', c: [[++seq, 0, 0, 0, 0]] })), 16);
};
ws.onmessage = (e) => { const m = JSON.parse(e.data); if (m.t === 's') snaps++; if (m.t === 'p') ws.send(JSON.stringify({ t: 'p', s: m.s })); };
ws.onclose = (e) => { console.log(`закрыто через ${((Date.now() - t0) / 1000).toFixed(1)} с, код ${e.code}, снапшотов ${snaps}`); process.exit(1); };
setTimeout(() => { console.log(`держится ${secs} с, снапшотов ${snaps}`); clearInterval(timer); ws.close(); process.exit(0); }, secs * 1000);
