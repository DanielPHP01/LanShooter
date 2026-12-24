//! Рецепты звуков: шум через фильтр и тоны. Файлов нет, браузер всё синтезирует на лету.
use crate::sys::*;
use osobnyak_core::hypot2;
use osobnyak_core::weapons::Wpn;

const BAND: i32 = 0;
const LOW: i32 = 1;
const SINE: i32 = 0;
const TRI: i32 = 1;
const SQUARE: i32 = 2;
const SAW: i32 = 3;

#[derive(Default)]
pub struct Sfx {
    x: f64,
    z: f64,
    yaw: f64,
}

impl Sfx {
    pub fn listener(&mut self, x: f64, z: f64, yaw: f64) {
        (self.x, self.z, self.yaw) = (x, z, yaw);
    }
    /// Готовит шину звука: громкость и сторона по месту источника. false — не слышно.
    fn out(&self, at: Option<[f64; 2]>, range: f64, gain: f64, echo: f64) -> bool {
        if !au_ready() {
            return false;
        }
        let Some([x, z]) = at else {
            au_bus(gain, 0.0, 20000.0, echo * 0.3);
            return true;
        };
        let (dx, dz) = (x - self.x, z - self.z);
        let d = hypot2(dx, dz);
        let vol = gain / (1.0 + (d / (range * 0.25)).powf(1.6));
        if vol < 0.01 {
            return false;
        }
        let pan = if d > 0.5 { ((dx * self.yaw.cos() - dz * self.yaw.sin()) / d).clamp(-0.85, 0.85) } else { 0.0 };
        // вдаль уходят в основном низкие частоты, и слышнее эхо
        au_bus(vol, pan, (18000.0 / (1.0 + d / 14.0)).max(900.0), echo * (d / 40.0).min(1.0));
        true
    }

    pub fn shot(&self, w: Wpn, at: Option<[f64; 2]>) {
        let (dur, f0, f1, body, gain) = match w {
            Wpn::Pistol => (0.16, 2400.0, 500.0, 160.0, 0.9),
            Wpn::Smg => (0.12, 2800.0, 700.0, 200.0, 0.7),
            Wpn::Rifle => (0.22, 2000.0, 300.0, 110.0, 1.0),
            Wpn::Sniper => (0.5, 1500.0, 120.0, 70.0, 1.3),
            Wpn::Shotgun => (0.34, 1700.0, 200.0, 85.0, 1.25),
            Wpn::Poker => {
                if self.out(at, 16.0, 0.4, 0.0) {
                    au_noise(0.0, 0.16, 500.0, 1700.0, 1.4, BAND, 0.9);
                }
                return;
            }
        };
        let (range, vol) = (if w == Wpn::Sniper { 120.0 } else { 70.0 }, if at.is_some() { 0.9 } else { 0.55 });
        if self.out(at, range, vol, 1.0) {
            au_noise(0.0, dur, f0, f1, 0.7, LOW, gain);
            au_noise(0.0, dur * 0.4, 5000.0, 2000.0, 1.2, BAND, 0.5);
            au_tone(0.0, dur * 0.7, body * 2.0, body * 0.5, TRI, 0.8);
        }
    }
    pub fn boom(&self, at: [f64; 2], big: bool) {
        let (len, vol, range) = if big { (1.8, 1.0, 400.0) } else { (0.8, 1.0, 150.0) };
        if self.out(Some(at), range, vol, 1.0) {
            au_noise(0.0, len, 1200.0, 50.0, 0.6, LOW, 1.6);
            au_tone(0.0, len * 0.7, 95.0, 28.0, SINE, 1.3);
            au_noise(0.05, len * 1.3, 500.0, 90.0, 0.5, LOW, 0.6);
        }
    }
    pub fn puff(&self, at: [f64; 2]) {
        if self.out(Some(at), 35.0, 0.5, 0.0) {
            au_noise(0.0, 1.1, 5200.0, 1300.0, 0.7, BAND, 0.6);
        }
    }
    pub fn throw(&self, at: Option<[f64; 2]>) {
        if self.out(at, 18.0, 0.35, 0.0) {
            au_noise(0.0, 0.03, 4200.0, 3000.0, 4.0, BAND, 0.9);
            au_noise(0.06, 0.16, 500.0, 1300.0, 1.2, BAND, 0.7);
        }
    }
    /// Писк заложенного заряда.
    pub fn beep(&self, at: [f64; 2]) {
        if self.out(Some(at), 55.0, 0.5, 0.3) {
            au_tone(0.0, 0.09, 1250.0, 1250.0, SQUARE, 0.35);
        }
    }
    /// Возня с зарядом: закладка или обезвреживание началось.
    pub fn work(&self, at: [f64; 2]) {
        if self.out(Some(at), 22.0, 0.5, 0.0) {
            for i in 0..5 {
                au_tone(i as f64 * 0.13, 0.05, rnd(1500.0, 2100.0), 1500.0, SQUARE, 0.25);
            }
        }
    }
    pub fn alarm(&self) {
        if self.out(None, 0.0, 0.35, 0.0) {
            for i in 0..3 {
                au_tone(i as f64 * 0.28, 0.2, 640.0, 880.0, SAW, 0.35);
            }
        }
    }
    pub fn step(&self, at: Option<[f64; 2]>) {
        if self.out(at, 22.0, if at.is_none() { 0.25 } else { 0.5 }, 0.0) {
            au_noise(0.0, 0.07, rnd(900.0, 1200.0), 200.0, 1.5, BAND, 0.9);
        }
    }
    /// Приземление: чем быстрее падал, тем громче.
    pub fn land(&self, speed: f64) {
        if self.out(None, 0.0, (speed * 0.06).min(0.5), 0.0) {
            au_noise(0.0, 0.11, 420.0, 120.0, 1.0, LOW, 1.2);
        }
    }
    /// Гильза звякнула об пол.
    pub fn casing(&self, at: [f64; 2]) {
        if self.out(Some(at), 9.0, 0.16, 0.0) {
            au_tone(0.0, 0.05, rnd(4200.0, 5600.0), 3900.0, SINE, 0.5);
            au_tone(0.07, 0.03, rnd(4800.0, 6200.0), 4600.0, SINE, 0.25);
        }
    }
    /// Затвор или цевьё ходит туда-обратно через delay секунд.
    pub fn bolt(&self, delay: f64, gap: f64) {
        if self.out(None, 0.0, 0.3, 0.0) {
            au_noise(delay, 0.05, 2300.0, 1200.0, 3.0, BAND, 1.0);
            au_noise(delay + gap, 0.06, 3000.0, 1500.0, 3.0, BAND, 1.2);
        }
    }
    pub fn impact(&self, at: [f64; 2]) {
        if self.out(Some(at), 25.0, 0.35, 0.0) {
            au_noise(0.0, 0.05, 3500.0, 1500.0, 2.0, BAND, 0.8);
        }
    }
    pub fn hit_mark(&self, head: bool) {
        if self.out(None, 0.0, 0.35, 0.0) {
            if head {
                au_tone(0.0, 0.18, 1900.0, 1500.0, SQUARE, 0.35);
                au_tone(0.0, 0.12, 2900.0, 2600.0, SINE, 0.4);
            } else {
                au_tone(0.0, 0.06, 1200.0, 900.0, SQUARE, 0.4);
            }
        }
    }
    pub fn hurt(&self) {
        if self.out(None, 0.0, 0.6, 0.0) {
            au_noise(0.0, 0.15, 600.0, 120.0, 0.8, LOW, 1.0);
            au_tone(0.0, 0.12, 140.0, 60.0, SINE, 0.8);
        }
    }
    pub fn click(&self) {
        if self.out(None, 0.0, 0.3, 0.0) {
            au_tone(0.0, 0.03, 2200.0, 1800.0, SQUARE, 0.4);
        }
    }
    /// Щелчки совпадают с движением: магазин вышел, вошёл, затвор передёрнут. len — вся перезарядка, с.
    pub fn reload(&self, len: f64, shells: bool) {
        if self.out(None, 0.0, 0.35, 0.0) {
            if shells {
                au_noise(len * 0.55, 0.04, 2600.0, 1500.0, 3.0, BAND, 1.0);
                au_noise(len * 0.72, 0.03, 3600.0, 2400.0, 3.0, BAND, 0.8);
                return;
            }
            for (k, f) in [(0.2, 2600.0), (0.63, 2100.0), (0.82, 3000.0), (0.9, 3600.0)] {
                au_noise(len * k, 0.05, f, f * 0.6, 3.0, BAND, 1.1);
            }
        }
    }
    pub fn buy(&self) {
        if self.out(None, 0.0, 0.3, 0.0) {
            au_tone(0.0, 0.08, 900.0, 900.0, SQUARE, 0.3);
            au_tone(0.08, 0.1, 1350.0, 1350.0, SQUARE, 0.3);
        }
    }
    pub fn round(&self, start: bool) {
        if self.out(None, 0.0, 0.35, 0.0) {
            let seq: &[f64] = if start { &[523.0, 659.0, 784.0] } else { &[784.0, 659.0, 523.0, 392.0] };
            for (i, f) in seq.iter().enumerate() {
                au_tone(i as f64 * 0.13, 0.22, *f, *f, TRI, 0.6);
            }
        }
    }
    pub fn kill(&self) {
        if self.out(None, 0.0, 0.3, 0.0) {
            au_tone(0.0, 0.25, 300.0, 120.0, SAW, 0.4);
        }
    }
}
