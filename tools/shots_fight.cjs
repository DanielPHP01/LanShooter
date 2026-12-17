// Проверка боя: А стоит напротив Б, стреляет и идёт вперёд, Б смотрит на него. Скриншоты в tools/out/.
// Нужен сервер с LAN_DEV=1 (телепорт и бессмертие для снимков).
const path = require('path');
const fs = require('fs');
const { chromium } = require(process.env.PW || path.join(process.env.HOME, 'skisim-worker/tools/node_modules/playwright'));
const PORT = process.env.PORT || 8090;
const BASE = `http://127.0.0.1:${PORT}/`;
const OUT = path.join(__dirname, 'out');
fs.mkdirSync(OUT, { recursive: true });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const log = (...a) => console.log(new Date().toISOString().slice(11, 19), ...a);
const FWD = 1, FIRE = 128;

(async () => {
  const browser = await chromium.launch({ headless: true, args: ['--use-angle=metal', '--ignore-gpu-blocklist', '--enable-webgl'] });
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
  const shot = async (p, n) => { await p.screenshot({ path: path.join(OUT, n) }); log('снимок', n); };

  const A = await open('Алия', 0);
  const B = await open('Бек', 1);
  await A.waitForFunction(() => window.__LAN__.info().phase === 'live', null, { timeout: 90000 });
  log('раунд идёт');
  const ax = 0, az = -6, bx = 3, bz = -1.5;
  await A.evaluate(([x, z]) => window.__LAN__.send({ t: 'dev', x, y: 0, z, god: 1 }), [ax, az]);
  await B.evaluate(([x, z]) => window.__LAN__.send({ t: 'dev', x, y: 0, z, god: 1 }), [bx, bz]);
  await sleep(500);
  await A.evaluate(([y]) => window.__LAN__.look(y, 0.02), [Math.atan2(-(bx - ax), -(bz - az))]);
  await B.evaluate(([y]) => window.__LAN__.look(y, 0.02), [Math.atan2(-(ax - bx), -(az - bz))]);
  await sleep(500);

  // стрельба: держим огонь и снимаем кадр во время выстрелов
  await A.evaluate((k) => window.__LAN__.keys(k), FIRE);
  await sleep(120);
  await shot(A, 'f1_fire_viewmodel.png');
  await shot(B, 'f2_B_sees_A_firing.png');
  await A.evaluate(() => window.__LAN__.keys(0));

  // ходьба: А идёт вперёд, Б смотрит
  await A.evaluate((k) => window.__LAN__.keys(k), FWD);
  await sleep(350);
  await shot(B, 'f3_B_sees_A_walking.png');
  await shot(A, 'f4_vm_walking.png');
  await A.evaluate(() => window.__LAN__.keys(0));

  log('ошибки страниц:', errors.length ? errors.join(' | ') : 'нет');
  await browser.close();
})().catch((e) => { console.error(e); process.exit(1); });
