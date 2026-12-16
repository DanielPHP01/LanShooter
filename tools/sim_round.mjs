// Ускоренная симуляция без сети: один «человек» стоит на спавне, боты играют. Печатает итоги раундов.
import { Game } from '../server/game.js';
const lines = [];
const g = new Game((s) => { lines.push(s); console.log(s); });
const conn = { ip: 'sim', send() {} };
const me = g.join(conn, 'Тест', 0);
const maxRounds = +(process.argv[2] || 2);
const t0 = Date.now();
let kills = 0, shots = 0;
const origFire = g.fire.bind(g);
g.fire = (...a) => { shots++; return origFire(...a); };
const origKill = g.kill.bind(g);
g.kill = (q, a, d, hs) => { kills++; console.log(`  убийство: ${a.name} → ${q.name} (${d.id}${hs ? ', в голову' : ''}) t=${(115 - g.phaseT).toFixed(1)}s`); return origKill(q, a, d, hs); };
let ticks = 0;
while (g.round <= maxRounds && ticks < 60 * 60 * 8) {
  if (g.round === maxRounds && g.phase === 'end') break;
  g.tick(); ticks++;
}
console.log(`симуляция: ${ticks} тактов (${(ticks / 60).toFixed(0)} с игры) за ${Date.now() - t0} мс, выстрелов ${shots}, убийств ${kills}`);
// застрявшие боты: позиции живых
for (const p of g.players.values()) if (p.alive) console.log(`  жив: ${p.name} (${p.team}) ${p.body.x.toFixed(1)},${p.body.y.toFixed(1)},${p.body.z.toFixed(1)} режим ${p.bot ? p.bot.mode : '-'}`);
void me;
