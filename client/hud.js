// Интерфейс поверх игры: здоровье, броня, патроны, деньги, таймер, счёт, килфид, таблица по Tab, меню закупки.
import { WEAPONS, BUY_LIST, ARMOR_PRICE, AMMO_PRICE } from '../shared/weapons.js';

const $ = (id) => document.getElementById(id);
const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
export const WPN_NAMES = ['«Шмель»', '«Оса»', '«Буран»', '«Сокол»'];
const WPN_BY_CODE = ['pistol', 'smg', 'rifle', 'sniper'];

export class Hud {
  constructor() {
    this.el = {};
    for (const id of ['hud', 'hp', 'ar', 'mn', 'mag', 'res', 'wname', 'timer', 'sc0', 'sc1', 'al0', 'al1', 'feed', 'notes', 'center', 'spec',
      'board', 'buy', 'cross', 'scope', 'hitmark', 'dmg', 'buyz', 'fps']) this.el[id] = $(id);
    this.centerT = 0; this.hitT = 0; this.last = {};
    this.buyOpen = false;
  }
  set(id, v) { if (this.last[id] !== v) { this.last[id] = v; this.el[id].textContent = v; } }
  show(on) { this.el.hud.classList.toggle('hidden', !on); }

  frame(dt, s) {
    this.set('hp', s.alive ? s.hp : 0);
    this.set('ar', s.armor);
    this.set('mn', s.money);
    const w = s.inv && s.inv[s.inv.cur];
    this.set('mag', w ? w.mag : '-');
    this.set('res', w ? w.res : '-');
    this.set('wname', w ? WEAPONS[w.id].name + (s.inv.rl > 0 ? ' — перезарядка' : '') : '');
    const t = Math.max(0, Math.ceil(s.phaseT));
    this.set('timer', s.phase === 'waiting' ? '—' : `${Math.floor(t / 60)}:${String(t % 60).padStart(2, '0')}`);
    this.el.timer.classList.toggle('frz', s.phase === 'freeze');
    this.set('sc0', s.score[0]); this.set('sc1', s.score[1]);
    this.set('al0', '●'.repeat(s.alive0) + '○'.repeat(Math.max(0, 5 - s.alive0)));
    this.set('al1', '●'.repeat(s.alive1) + '○'.repeat(Math.max(0, 5 - s.alive1)));
    this.el.buyz.style.display = s.canBuy ? '' : 'none';
    // прицел
    const gap = Math.round(4 + s.spread * 380);
    if (this.last.gap !== gap) {
      this.last.gap = gap;
      const c = this.el.cross.children;
      c[0].style.left = `${-gap - 8}px`; c[1].style.left = `${gap}px`; c[2].style.top = `${-gap - 8}px`; c[3].style.top = `${gap}px`;
    }
    this.el.cross.style.display = s.alive && !s.scoped && !s.spectating ? '' : 'none';
    this.el.scope.classList.toggle('hidden', !s.scoped);
    if (this.hitT > 0) { this.hitT -= dt; if (this.hitT <= 0) this.el.hitmark.classList.add('hidden'); }
    if (this.centerT > 0) { this.centerT -= dt; if (this.centerT <= 0) this.el.center.innerHTML = ''; }
    const now = performance.now();
    for (const d of [...this.el.feed.children]) if (now - d._t > 6000) d.remove();
    for (const d of [...this.el.notes.children]) if (now - d._t > 7000) d.remove();
    if (this.buyOpen && !s.canBuy) this.toggleBuy(false);
  }

  center(html, secs = 3) { this.el.center.innerHTML = html; this.centerT = secs; }
  spec(text) { this.set('spec', text || ''); }
  hit(head) { this.el.hitmark.classList.remove('hidden'); this.el.hitmark.classList.toggle('head', !!head); this.hitT = 0.18; }
  hurt() { this.el.dmg.style.transition = 'none'; this.el.dmg.style.opacity = '1'; requestAnimationFrame(() => { this.el.dmg.style.transition = 'opacity .6s'; this.el.dmg.style.opacity = '0'; }); }
  fps(v) { this.set('fps', v); }

  kill(kName, kTeam, vName, vTeam, w, hs, mine) {
    const d = document.createElement('div');
    d._t = performance.now();
    if (mine) d.className = 'me';
    d.innerHTML = (kName ? `<span class="c${kTeam}">${esc(kName)}</span>` : '') +
      `<span class="w">[${WPN_NAMES[w] || '?'}${hs ? ' ⦿' : ''}]</span><span class="c${vTeam}">${esc(vName)}</span>`;
    this.el.feed.appendChild(d);
    while (this.el.feed.children.length > 6) this.el.feed.firstChild.remove();
  }
  note(text) {
    const d = document.createElement('div');
    d._t = performance.now(); d.textContent = text;
    this.el.notes.appendChild(d);
    while (this.el.notes.children.length > 5) this.el.notes.firstChild.remove();
  }

  board(show, roster, myId, teamNames, score) {
    this.el.board.classList.toggle('hidden', !show);
    if (!show || !roster) return;
    let html = '';
    for (const t of [0, 1]) {
      const list = roster.filter((r) => r.team === t).sort((a, b) => b.k - a.k || a.d - b.d);
      html += `<h3><span class="c${t}">${esc(teamNames[t])}</span><span class="c${t}">${score[t]}</span></h3><table><tr><th>Игрок</th><th>Убийства</th><th>Смерти</th><th>Деньги</th><th>Пинг</th></tr>`;
      for (const r of list) {
        html += `<tr class="${r.alive ? '' : 'dead'} ${r.id === myId ? 'me' : ''}"><td>${esc(r.name)}${r.bot ? ' <span class="bot">бот</span>' : ''}${r.alive ? '' : ' ☠'}</td><td>${r.k}</td><td>${r.d}</td><td>$${r.money}</td><td>${r.bot ? '—' : r.ping}</td></tr>`;
      }
      html += '</table>';
    }
    if (this.last.board !== html) { this.last.board = html; this.el.board.innerHTML = html; }
  }

  toggleBuy(on, s, onPick) {
    this.buyOpen = on;
    this.el.buy.classList.toggle('hidden', !on);
    if (!on) return;
    const price = (it) => it === 'armor' ? ARMOR_PRICE : it === 'ammo' ? AMMO_PRICE : WEAPONS[it].price;
    const label = (it) => it === 'armor' ? 'Бронежилет с каской' : it === 'ammo' ? 'Запасные патроны' : WEAPONS[it].name;
    this.el.buy.innerHTML = `<h3>Закупка — $${s.money}</h3>` + BUY_LIST.map((b) =>
      `<div class="it ${s.money < price(b.item) ? 'no' : ''}" data-i="${b.item}"><span><span class="k">${b.key}</span>${label(b.item)}</span><span>$${price(b.item)}</span></div>`).join('') +
      '<div class="foot">Цифра или щелчок — купить. B или Esc — закрыть. Покупать можно в начале раунда на своей базе.</div>';
    for (const d of this.el.buy.querySelectorAll('.it')) d.onclick = () => onPick(d.dataset.i);
  }
}
export { WPN_BY_CODE };
