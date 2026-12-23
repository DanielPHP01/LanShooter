//! Интерфейс поверх игры: здоровье, патроны, деньги, счёт, лента убийств, таблица, закупка.
//! Страница меняется, только когда значение действительно изменилось.
use crate::sys::*;
use osobnyak_core::weapons::*;
use std::collections::HashMap;
use std::fmt::Write;

/// Игрок в таблице счёта.
#[derive(Clone, Default)]
pub struct Row {
    pub id: i32,
    pub name: String,
    pub team: usize,
    pub bot: bool,
    pub kills: i32,
    pub deaths: i32,
    pub ping: i32,
    pub alive: bool,
    pub money: i32,
}

/// Что показать в этом кадре.
pub struct View<'a> {
    pub alive: bool,
    pub hp: i32,
    pub armor: i32,
    pub money: i32,
    pub inv: &'a Inventory,
    pub phase: &'a str,
    pub phase_t: f64,
    pub score: [i32; 2],
    pub count: [usize; 2],
    pub can_buy: bool,
    pub spread: f64,
    pub scoped: bool,
    pub team: usize,
    /// Несёт заряд.
    pub carry: bool,
    /// Доля закладки или обезвреживания.
    pub using: f64,
    pub hint: &'a str,
}

/// Имена приходят от других игроков: в HTML только обезвреженными.
pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&#39;"),
            _ => o.push(c),
        }
    }
    o
}

pub struct BuyItem {
    pub id: &'static str,
    pub name: &'static str,
    pub price: i32,
}
pub fn buy_list(team: usize) -> Vec<BuyItem> {
    let gun = |w: Wpn| BuyItem { id: w.def().id, name: w.def().name, price: w.def().price };
    let item = |id, name, price| BuyItem { id, name, price };
    let mut l = vec![
        gun(Wpn::Smg), gun(Wpn::Shotgun), gun(Wpn::Rifle), gun(Wpn::Sniper), item("armor", "Бронежилет с каской", ARMOR_PRICE),
        item("ammo", "Запасные патроны", AMMO_PRICE), item("frag", "Граната (G)", FRAG_PRICE), item("smoke", "Дымовая шашка (F)", SMOKE_PRICE),
    ];
    if team == 1 {
        l.push(item("kit", "Набор для разминирования", KIT_PRICE));
    }
    l
}
/// Чем убили: оружие или то, что взорвалось.
fn weapon_name(code: i32) -> &'static str {
    match code {
        6 => "граната",
        7 => "заряд",
        _ => Wpn::from_code(code).map_or("?", |w| w.def().short),
    }
}

#[derive(Default)]
pub struct Hud {
    last: HashMap<String, String>,
    center_t: f64,
    hit_t: f64,
    hurt_t: f64,
    feed: Vec<(String, f64)>,
    notes: Vec<(String, f64)>,
    pub buy_open: bool,
}

impl Hud {
    /// true — значение новое, страницу надо обновить.
    fn changed(&mut self, key: &str, v: &str) -> bool {
        match self.last.get_mut(key) {
            Some(o) if o == v => false,
            Some(o) => {
                v.clone_into(o);
                true
            }
            None => {
                self.last.insert(key.into(), v.into());
                true
            }
        }
    }
    pub fn text(&mut self, id: &str, v: &str) {
        if self.changed(id, v) {
            ui_text(id, v);
        }
    }
    pub fn value(&mut self, id: &str, v: &str) {
        if self.changed(&format!("{id}="), v) {
            ui_value(id, v);
        }
    }
    fn html(&mut self, id: &str, v: &str) {
        if self.changed(id, v) {
            ui_html(id, v);
        }
    }
    fn style(&mut self, id: &str, key: &str, v: &str) {
        if self.changed(&format!("{id}.{key}"), v) {
            ui_style(id, key, v);
        }
    }
    pub fn class(&mut self, id: &str, class: &str, on: bool) {
        if self.changed(&format!("{id} {class}"), if on { "1" } else { "0" }) {
            ui_class(id, class, on);
        }
    }

    pub fn frame(&mut self, dt: f64, s: &View) {
        self.text("hp", &if s.alive { s.hp } else { 0 }.to_string());
        self.text("ar", &s.armor.to_string());
        self.text("mn", &s.money.to_string());
        let a = s.inv.ammo();
        self.text("mag", &a.map_or("-".into(), |a| a.mag.to_string()));
        self.text("res", &a.map_or("-".into(), |a| a.res.to_string()));
        self.text("wname", &format!("{}{}", s.inv.def().name, if s.inv.rl > 0.0 { " — перезарядка" } else { "" }));
        let mut gear = Vec::new();
        if s.inv.frag > 0 {
            gear.push(format!("G граната ×{}", s.inv.frag));
        }
        if s.inv.smoke > 0 {
            gear.push(format!("F дым ×{}", s.inv.smoke));
        }
        if s.inv.kit {
            gear.push("набор сапёра".into());
        }
        if s.carry {
            gear.push("ЗАРЯД".into());
        }
        self.text("gear", &gear.join(" · "));
        self.text("hint", s.hint);
        self.class("use", "hidden", s.using <= 0.0);
        self.style("use", "--p", &format!("{:.0}%", s.using * 100.0));
        let t = s.phase_t.max(0.0).ceil() as i32;
        self.class("timer", "fuse", s.phase == "planted");
        self.text("timer", &if s.phase == "warm" { "разминка".into() } else if s.phase == "waiting" { "—".into() } else { format!("{}:{:02}", t / 60, t % 60) });
        self.class("timer", "frz", s.phase == "freeze");
        for i in 0..2 {
            self.text(["sc0", "sc1"][i], &s.score[i].to_string());
            self.text(["al0", "al1"][i], &format!("{}{}", "●".repeat(s.count[i]), "○".repeat(5usize.saturating_sub(s.count[i]))));
        }
        self.class("buyz", "hidden", !s.can_buy);
        self.style("cross", "--gap", &format!("{}px", (4.0 + s.spread * 380.0).round()));
        self.class("cross", "hidden", !s.alive || s.scoped);
        self.class("scope", "hidden", !s.scoped);
        self.hit_t -= dt;
        self.class("hitmark", "hidden", self.hit_t <= 0.0);
        self.hurt_t -= dt;
        self.style("dmg", "opacity", &format!("{:.2}", (self.hurt_t / 0.6).clamp(0.0, 1.0)));
        self.center_t -= dt;
        if self.center_t <= 0.0 {
            self.html("center", "");
        }
        for (id, list) in [("feed", 0), ("notes", 1)] {
            let l = if list == 0 { &mut self.feed } else { &mut self.notes };
            l.iter_mut().for_each(|x| x.1 -= dt);
            l.retain(|x| x.1 > 0.0);
            let h: String = l.iter().map(|x| x.0.as_str()).collect();
            self.html(id, &h);
        }
        if self.buy_open && !s.can_buy {
            self.toggle_buy(false, 0, s.team);
        } else if self.buy_open {
            self.draw_buy(s.money, s.team);
        }
    }

    pub fn center(&mut self, html: &str, secs: f64) {
        self.html("center", html);
        self.center_t = secs;
    }
    pub fn hit(&mut self, head: bool) {
        self.class("hitmark", "head", head);
        self.hit_t = 0.18;
    }
    pub fn hurt(&mut self) {
        self.hurt_t = 0.6;
    }
    /// Строка ленты: кто, чем, кого. killer: None — без убийцы.
    pub fn kill(&mut self, killer: Option<(&str, usize)>, victim: (&str, usize), code: i32, hs: bool, mine: bool) {
        let mut h = format!("<div{}>", if mine { " class=\"me\"" } else { "" });
        if let Some((n, t)) = killer {
            let _ = write!(h, "<span class=\"c{t}\">{}</span>", esc(n));
        }
        let _ = write!(
            h, "<span class=\"w\">[{}{}]</span><span class=\"c{}\">{}</span></div>",
            weapon_name(code), if hs { " ⦿" } else { "" }, victim.1, esc(victim.0)
        );
        self.feed.push((h, 6.0));
        if self.feed.len() > 6 {
            self.feed.remove(0);
        }
    }
    pub fn note(&mut self, text: &str) {
        self.line(format!("<div>{}</div>", esc(text)));
    }
    pub fn say(&mut self, name: &str, team: usize, text: &str) {
        self.line(format!("<div><span class=\"c{team}\">{}:</span> {}</div>", esc(name), esc(text)));
    }
    fn line(&mut self, html: String) {
        self.notes.push((html, 9.0));
        if self.notes.len() > 6 {
            self.notes.remove(0);
        }
    }

    pub fn board(&mut self, show: bool, roster: &[Row], my_id: i32, names: &[String; 2], score: [i32; 2]) {
        self.class("board", "hidden", !show);
        if !show {
            return;
        }
        let mut h = String::new();
        for t in 0..2 {
            let mut list: Vec<&Row> = roster.iter().filter(|r| r.team == t).collect();
            list.sort_by_key(|r| (-r.kills, r.deaths));
            let _ = write!(
                h, "<h3><span class=\"c{t}\">{}</span><span class=\"c{t}\">{}</span></h3><table><tr><th>Игрок</th><th>Убийства</th><th>Смерти</th><th>Деньги</th><th>Пинг</th></tr>",
                esc(&names[t]), score[t]
            );
            for r in list {
                let _ = write!(
                    h, "<tr class=\"{} {}\"><td>{}{}{}</td><td>{}</td><td>{}</td><td>${}</td><td>{}</td></tr>",
                    if r.alive { "" } else { "dead" }, if r.id == my_id { "me" } else { "" }, esc(&r.name),
                    if r.bot { " <span class=\"bot\">бот</span>" } else { "" }, if r.alive { "" } else { " ☠" },
                    r.kills, r.deaths, r.money, if r.bot { "—".into() } else { r.ping.to_string() }
                );
            }
            h.push_str("</table>");
        }
        self.html("board", &h);
    }

    pub fn toggle_buy(&mut self, on: bool, money: i32, team: usize) {
        self.buy_open = on;
        self.class("buy", "hidden", !on);
        if on {
            self.draw_buy(money, team);
        }
    }
    fn draw_buy(&mut self, money: i32, team: usize) {
        let mut h = format!("<h3>Закупка — ${money}</h3>");
        for (n, i) in buy_list(team).iter().enumerate() {
            let _ = write!(
                h, "<div class=\"it {}\" data-ui=\"buy:{}\"><span><span class=\"k\">{}</span>{}</span><span>${}</span></div>",
                if money < i.price { "no" } else { "" }, i.id, n + 1, i.name, i.price
            );
        }
        h.push_str("<div class=\"foot\">Цифра — купить. B — закрыть. Покупать можно в начале раунда на своей базе.</div>");
        self.html("buy", &h);
    }
}
