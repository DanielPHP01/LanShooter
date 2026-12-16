// Проверка в браузере (запускать на Mac mini): две вкладки заходят в одну игру, видят друг друга,
// раунд с ботами доигрывается до конца. Скриншоты в tools/out/. Сервер должен быть запущен с LAN_DEV=1.
const path = require('path');
const fs = require('fs');
const { chromium } = require(process.env.PW || path.join(process.env.HOME, 'skisim-worker/tools/node_modules/playwright'));
const PORT = process.env.PORT || 8090;
const BASE = `http://127.0.0.1:${PORT}/`;
const OUT = path.join(__dirname, 'out');
fs.mkdirSync(OUT, { recursive: true });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const log = (...a) => console.log(new Date().toISOString().slice(11, 19), ...a);

(async () => {
  const browser = await chromium.launch({ headless: true, args: ['--use-angle=metal', '--ignore-gpu-blocklist', '--enable-webgl', '--autoplay-policy=no-user-gesture-required'] });
  const errors = [];
  async function open(name, team) {
    const ctx = await browser.newContext({ viewport: { width: 1280, height: 720 } });
    const page = await ctx.newPage();
    page.on('pageerror', (e) => errors.push(`${name}: ${e}`));
    page.on('console', (m) => { if (m.type() === 'error') errors.push(`${name}: ${m.text()}`); });
    await page.goto(`${BASE}?test=1&auto=1&name=${encodeURIComponent(name)}&team=${team}`);
    await page.waitForFunction(() => window.__LAN__ && window.__LAN__.S.connected, null, { timeout: 60000 });
    return page;
  }
  const info = (p) => p.evaluate(() => window.__LAN__.info());
  const shot = async (p, n) => { await p.screenshot({ path: path.join(OUT, n) }); log('снимок', n); };

  const A = await open('Алия', 0);
  log('A вошла', JSON.stringify(await info(A)));
  const B = await open('Бек', 1);
  log('B вошёл', JSON.stringify(await info(B)));
  await sleep(1200);
  await shot(A, '01_spawn_attackers.png');
  await shot(B, '02_spawn_defenders.png');

  // ставим обоих в холл лицом друг к другу (бессмертие только на время снимков)
  const ax = 0, az = -6, bx = 3, bz = -1.5;
  await A.evaluate(([x, z]) => window.__LAN__.send({ t: 'dev', x, y: 0, z, god: 1 }), [ax, az]);
  await B.evaluate(([x, z]) => window.__LAN__.send({ t: 'dev', x, y: 0, z, god: 1 }), [bx, bz]);
  await A.evaluate(([y]) => window.__LAN__.look(y, 0.02), [Math.atan2(-(bx - ax), -(bz - az))]);
  await B.evaluate(([y]) => window.__LAN__.look(y, 0.0), [Math.atan2(-(ax - bx), -(az - bz))]);
  await sleep(1500);
  const ia = await info(A), ib = await info(B);
  log('A', JSON.stringify(ia)); log('B', JSON.stringify(ib));
  await shot(A, '03_A_sees_B.png');
  await shot(B, '04_B_sees_A.png');
  // вид на холл и лестницу
  await A.evaluate(() => window.__LAN__.look(Math.PI, 0.25));
  await sleep(400);
  await shot(A, '05_foyer_stairs.png');

  // снимаем бессмертие: дальше играют боты, ждём конца раунда
  await A.evaluate(() => window.__LAN__.send({ t: 'dev', god: 0 }));
  await B.evaluate(() => window.__LAN__.send({ t: 'dev', god: 0 }));
  const r0 = ia.round;
  let midShot = false, endInfo = null;
  const t0 = Date.now();
  while (Date.now() - t0 < 170000) {
    await sleep(1000);
    const i = await info(A);
    if (!midShot && !i.alive && i.phase === 'live') { midShot = true; await shot(A, '06_spectating.png'); }
    if (i.phase === 'end' || i.round > r0) { endInfo = i; break; }
  }
  log('конец раунда', JSON.stringify(endInfo));
  await sleep(800);
  await shot(A, '07_round_end.png');
  await A.evaluate(() => window.__LAN__.board(true));
  await sleep(300);
  await shot(A, '08_scoreboard.png');
  await A.evaluate(() => window.__LAN__.board(false));
  log('ошибки страниц:', errors.length ? errors.slice(0, 10) : 'нет');
  await browser.close();
  process.exit(endInfo ? 0 : 1);
})().catch((e) => { console.error(e); process.exit(2); });
