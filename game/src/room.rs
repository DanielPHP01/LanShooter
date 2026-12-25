//! Комната: соединения, вход в матч и ровный шаг 60 раз в секунду, как бы неровно ни шло время снаружи.
use crate::game::Game;
use crate::rng::Rng;
use osobnyak_core::json::Json;
use osobnyak_core::movement::DT;
use std::collections::BTreeMap;

/// Куда уходят сообщения одному игроку. Если он не успевает принимать, отправитель вправе терять их:
/// свежий снимок важнее старого.
pub struct Out {
    pub send: Box<dyn Fn(&str) + Send>,
    /// Адрес игрока. Кто играет на самом сервере (127.0.0.1), тот и ведущий.
    pub ip: String,
}

/// Что матчу нужно от того, кто его запустил: журнал и часы в миллисекундах.
#[derive(Clone, Copy)]
pub struct Host {
    pub log: fn(&str),
    pub now: fn() -> f64,
}

pub struct Room {
    game: Game,
    /// Соединение без игрока ждёт сообщения join; после него номер соединения ведёт к номеру игрока.
    waiting: BTreeMap<u64, Out>,
    joined: BTreeMap<u64, i32>,
    acc: f64,
}
impl Room {
    pub fn new(rng: Rng, dev: bool, host: Host) -> Room {
        Room { game: Game::new(rng, dev, host), waiting: BTreeMap::new(), joined: BTreeMap::new(), acc: 0.0 }
    }
    pub fn open(&mut self, c: u64, out: Out) {
        self.waiting.insert(c, out);
    }
    pub fn message(&mut self, c: u64, m: &Json) {
        if let Some(&id) = self.joined.get(&c) {
            self.game.on_message(id, m);
        } else if m.get("t").str() == "join" {
            let Some(out) = self.waiting.remove(&c) else { return };
            if self.game.is_full() {
                (out.send)("{\"t\":\"full\"}");
                return;
            }
            self.game.prefer_first(m);
            if let Some(id) = self.game.join(out, m.get("name").str(), m.get("team").opt_num().map_or(-1, |t| t as i32)) {
                self.joined.insert(c, id);
                self.game.prefer(id, m);
            }
        }
    }
    pub fn close(&mut self, c: u64) {
        self.waiting.remove(&c);
        if let Some(id) = self.joined.remove(&c) {
            self.game.leave(id);
        }
    }
    /// Прошло dt секунд.
    pub fn advance(&mut self, dt: f64) {
        self.acc += dt;
        let mut n = 0;
        while self.acc >= DT && n < 10 {
            self.game.tick();
            self.acc -= DT;
            n += 1;
        }
        if n == 10 {
            // компьютер спал или завис: не догоняем пропущенное
            self.acc = 0.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn join_play_leave() {
        let mut r = Room::new(Rng::new(5), false, Host { log: |_| {}, now: || 0.0 });
        let got = Arc::new(Mutex::new(Vec::<String>::new()));
        let g = got.clone();
        r.open(7, Out { send: Box::new(move |s| g.lock().unwrap().push(s.into())), ip: "127.0.0.1".into() });
        r.advance(0.1);
        assert!(got.lock().unwrap().is_empty(), "до входа снимков нет");
        let m = |s: &str| Json::parse(s).unwrap();
        r.message(7, &m("{\"t\":\"join\",\"name\":\"Проверка\",\"team\":1}"));
        for _ in 0..60 {
            r.advance(1.0 / 60.0);
        }
        let n = |t: &str| got.lock().unwrap().iter().filter(|s| s.starts_with(&format!("{{\"t\":\"{t}\""))).count();
        assert_eq!(n("w"), 1);
        assert!((28..=32).contains(&n("s")), "снимков за секунду: {}", n("s"));
        // после долгой паузы матч не пытается прожить её за один вызов
        let before = n("s");
        r.advance(3600.0);
        r.advance(0.0);
        assert!(n("s") - before <= 6);
        r.close(7);
        let after = got.lock().unwrap().len();
        r.advance(0.1);
        assert_eq!(got.lock().unwrap().len(), after, "вышедшему ничего не шлём");
    }
}
