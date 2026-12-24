//! Ощущение от движения и стрельбы: числа, которыми задумано управление.
use osobnyak_core::map::{mansion, BBox, Mat};
use osobnyak_core::movement::{key, sim_cmd, Body, Cmd, Sim, DT, RUN_SPEED, STEADY, TUCK};
use osobnyak_core::weapons::{current_spread, Ammo, Inventory, Slot, Wpn, ALL_WPN};
use osobnyak_core::world::World;

fn floor() -> Vec<BBox> {
    vec![block(-200.0, -1.0, -200.0, 200.0, 0.0, 200.0)]
}
fn block(x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64) -> BBox {
    BBox { x0, y0, z0, x1, y1, z1, m: Mat::Concrete, clip: false, decor: false, fm: None }
}
fn man(w: Wpn) -> Sim {
    let mut inv = Inventory::default();
    if !matches!(w, Wpn::Pistol | Wpn::Poker) {
        inv.p = Some(Ammo::full(w));
        inv.cur = Slot::P;
    } else if w == Wpn::Poker {
        inv.cur = Slot::K;
    }
    Sim { id: 3, body: Body::new(0.0, 0.0, 0.0, 0.0), inv, frozen: false }
}
struct Run {
    w: World,
    p: Sim,
    seq: i32,
}
impl Run {
    fn new(boxes: Vec<BBox>, wpn: Wpn) -> Run {
        Run { w: World::new(&boxes), p: man(wpn), seq: 0 }
    }
    fn go(&mut self, k: u32, yaw: f64) -> Option<[f64; 3]> {
        self.seq += 1;
        sim_cmd(&self.w, &mut self.p, &Cmd { seq: self.seq, k, yaw, pitch: 0.0, rt: 0.0 }).map(|f| f.dirs[0])
    }
    fn hold(&mut self, k: u32, secs: f64) {
        for _ in 0..(secs / DT).round() as i32 {
            self.go(k, 0.0);
        }
    }
}

#[test]
fn run_walk_and_stop() {
    let mut r = Run::new(floor(), Wpn::Pistol);
    r.hold(key::F, 2.0);
    assert!((r.p.body.speed() - RUN_SPEED).abs() < 0.05, "бег {}", r.p.body.speed());
    // отпустил кнопку — ещё катится, но через треть секунды уже точен; встречный шаг останавливает быстрее
    let still = |r: &mut Run, k: u32| (1..60).find(|_| { r.go(k, 0.0); r.p.body.speed() < STEADY }).unwrap();
    let mut q = Run::new(floor(), Wpn::Pistol);
    q.hold(key::F, 2.0);
    let (roll, tap) = (still(&mut r, 0), still(&mut q, key::B));
    assert!(tap * 3 < roll * 2 && (6..14).contains(&roll), "катится {roll} тактов, со встречным шагом {tap}");
    for (k, top) in [(key::WALK, 0.52), (key::CROUCH, 0.333)] {
        let mut r = Run::new(floor(), Wpn::Pistol);
        r.hold(key::F | k, 2.0);
        assert!((r.p.body.speed() / RUN_SPEED - top).abs() < 0.02 && r.p.body.speed() < STEADY);
    }
}

#[test]
fn jump_height_and_boxes() {
    let mut r = Run::new(floor(), Wpn::Pistol);
    let mut top = 0.0f64;
    for i in 0..60 {
        r.go(if i == 0 { key::JUMP } else { 0 }, 0.0);
        top = top.max(r.p.body.y);
    }
    assert!((top - 1.143).abs() < 0.02, "прыжок {top} м");
    // на ящик 1,1 м запрыгивают просто так, на 1,5 м — только поджав ноги
    for (h, tuck, ok) in [(1.1, false, true), (1.5, false, false), (1.5, true, true), (1.65, true, false)] {
        let mut b = floor();
        b.push(block(-3.0, 0.0, -9.0, 3.0, h, -2.2));
        let mut r = Run::new(b, Wpn::Pistol);
        r.hold(key::F, 0.2);
        for i in 0..90 {
            r.go(key::F | if i == 0 { key::JUMP } else { 0 } | if tuck && i > 4 { key::CROUCH } else { 0 }, 0.0);
        }
        assert_eq!(r.p.body.y > h - 0.01, ok, "ящик {h} м, поджал ноги: {tuck}, высота {}", r.p.body.y);
    }
    // ноги поджимаются и опускаются на одно и то же, выше прыгнуть этим нельзя
    let mut r = Run::new(floor(), Wpn::Pistol);
    let mut top = 0.0f64;
    r.go(key::JUMP, 0.0);
    for i in 0..60 {
        r.go(if i % 2 == 0 { key::CROUCH } else { 0 }, 0.0);
        top = top.max(r.p.body.y);
    }
    assert!(top < 1.143 + TUCK + 0.02, "накрутил высоту {top}");
}

#[test]
fn strafe_jumps_gain_speed_but_are_capped() {
    let mut r = Run::new(floor(), Wpn::Pistol);
    r.hold(key::F, 1.5);
    let (mut yaw, mut side, mut best, mut air) = (0.0f64, 1.0f64, 0.0f64, true);
    for _ in 0..1200 {
        if r.p.body.g && !air {
            side = -side;
        }
        air = r.p.body.g;
        yaw += side * 0.022;
        let k = if side > 0.0 { key::L } else { key::R };
        let jump = if r.p.body.g { key::JUMP } else { 0 };
        r.go(k | jump, yaw);
        best = best.max(r.p.body.speed());
    }
    assert!(best > RUN_SPEED * 1.08 && best < RUN_SPEED * 1.6, "распрыжка разогнала до {best}");
    // без мыши прыжки не ускоряют, а после приземления тянет вниз усталость
    let mut r = Run::new(floor(), Wpn::Pistol);
    r.hold(key::F, 1.5);
    r.go(key::F | key::JUMP, 0.0);
    while !r.p.body.g {
        r.go(key::F, 0.0);
        assert!(r.p.body.speed() < RUN_SPEED + 0.01);
    }
    assert!(r.p.body.tired > 0.5);
    r.hold(key::F, 0.15);
    assert!(r.p.body.speed() < RUN_SPEED * 0.65, "после прыжка {}", r.p.body.speed());
    r.hold(key::F, 1.0);
    assert!(r.p.body.speed() > RUN_SPEED * 0.97);
}

#[test]
fn recoil_climbs_repeats_and_settles() {
    let spray = |id: i32, wpn: Wpn, secs: f64| {
        let mut r = Run::new(floor(), wpn);
        r.p.id = id;
        let mut up = Vec::new();
        for _ in 0..(secs / DT) as i32 {
            if let Some(d) = r.go(key::FIRE, 0.0) {
                up.push(d[1].asin().to_degrees());
            }
        }
        (r, up)
    };
    let (mut r, up) = spray(3, Wpn::Rifle, 2.0);
    assert!(up.len() >= 19 && up[0].abs() < 0.4, "первая пуля идёт в прицел: {}", up[0]);
    assert!(up[9] > 3.0 && up.iter().all(|u| *u < 7.5), "ствол уходит вверх: {up:?}");
    assert_eq!(up, spray(3, Wpn::Rifle, 2.0).1, "у одного игрока и команд рисунок один и тот же");
    r.hold(0, 0.9);
    assert!(r.p.inv.punch[0] < 0.01 && r.p.inv.streak == 0.0 && r.p.inv.sa < 1e-6);
    // короткими очередями точнее, чем одной длинной
    let mut r = Run::new(floor(), Wpn::Rifle);
    let mut worst = 0.0f64;
    for _ in 0..8 {
        for i in 0..36 {
            if let Some(d) = r.go(if i < 10 { key::FIRE } else { 0 }, 0.0) {
                worst = worst.max(d[1].asin().to_degrees());
            }
        }
    }
    assert!(worst < 2.0, "очереди по два выстрела уводят на {worst}°");
}

#[test]
fn accuracy_needs_a_stop() {
    for w in ALL_WPN.into_iter().filter(|w| *w != Wpn::Poker) {
        let mut r = Run::new(floor(), w);
        r.hold(0, 0.1);
        let still = current_spread(&r.p.inv, &r.p.body);
        r.hold(key::F | key::WALK, 1.0);
        assert_eq!(current_spread(&r.p.inv, &r.p.body), still, "шагом точность не падает");
        r.hold(key::F, 1.0);
        let run = current_spread(&r.p.inv, &r.p.body);
        r.go(key::JUMP, 0.0);
        r.go(0, 0.0);
        assert!(run > still && current_spread(&r.p.inv, &r.p.body) > run);
    }
}

#[test]
fn shotgun_loads_shell_by_shell() {
    let mut r = Run::new(floor(), Wpn::Shotgun);
    r.p.inv.p = Some(Ammo { id: Wpn::Shotgun, mag: 2, res: 10 });
    r.go(key::RELOAD, 0.0);
    r.hold(0, 1.1);
    assert_eq!(r.p.inv.p.map(|a| (a.mag, a.res)), Some((4, 8)));
    assert!(r.p.inv.rl > 0.0 && r.go(key::FIRE, 0.0).is_some(), "выстрел прерывает зарядку");
    assert_eq!((r.p.inv.rl, r.p.inv.p.unwrap().mag), (0.0, 3));
}

/// Поджав ноги, выше крыш и заборов у края карты всё равно не забраться.
#[test]
fn nobody_leaves_the_map() {
    let m = mansion();
    let w = World::new(&m.boxes);
    for (x, z) in [(-36.3, 0.0), (36.3, 0.0), (0.0, 44.7), (-20.0, -48.9), (0.0, -48.9), (20.0, -48.9)] {
        for y in 0..50 {
            let y = y as f64 * 0.5;
            assert!(w.overlaps([x - 0.4, y + 0.05, z - 0.4], [x + 0.4, y + 0.4, z + 0.4]), "дыра в границе: {x} {y} {z}");
        }
    }
}
