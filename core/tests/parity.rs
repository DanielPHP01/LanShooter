//! Сверка с эталоном, снятым с версии на JavaScript: карта, лучи, свет, движение, оружие, навигация, текстуры.
use osobnyak_core::json::Json;
use osobnyak_core::map::{mansion, Map, Mat, MATS};
use osobnyak_core::mapgeom::{build_geometry, tone, Lighter, CELL};
use osobnyak_core::movement::{sim_cmd, Body, Cmd, Sim};
use osobnyak_core::nav::Nav;
use osobnyak_core::weapons::{Ammo, Inventory, Slot, Wpn};
use osobnyak_core::world::World;
use osobnyak_core::{hypot3, textures};

fn reference() -> Json {
    Json::parse(include_str!("js_reference.json")).expect("эталон читается")
}
fn setup() -> (Map, World) {
    let m = mansion();
    let w = World::new(&m.boxes);
    (m, w)
}
fn v3(j: &Json, i: usize) -> [f64; 3] {
    [j.at(i).num(), j.at(i + 1).num(), j.at(i + 2).num()]
}
#[track_caller]
fn near(a: f64, b: f64, eps: f64, what: &str) {
    assert!((a - b).abs() <= eps, "{what}: {a} вместо {b}");
}

#[test]
fn map_and_geometry() {
    let r = reference();
    let (m, w) = setup();
    assert_eq!(m.boxes.len() as f64, r.get("boxes").num());
    let sum: f64 = m.boxes.iter().map(|b| b.x0 + 2.0 * b.y0 + 3.0 * b.z0 + 5.0 * b.x1 + 7.0 * b.y1 + 11.0 * b.z1).sum();
    near(sum, r.get("boxSum").num(), 1e-6, "сумма координат");
    let g = build_geometry(&m, &w, CELL);
    assert_eq!((g.verts as f64, g.culled as f64), (r.get("verts").num(), r.get("culled").num()));
    assert_eq!(g.groups.len(), r.get("groups").arr().len());
    for (g, e) in g.groups.iter().zip(r.get("groups").arr()) {
        assert_eq!(g.mat.name(), e.at(0).str());
        assert_eq!((g.pos.len() as f64, g.idx.len() as f64), (e.at(1).num(), e.at(2).num()), "{}", g.mat.name());
        near(g.pos.iter().flatten().sum(), e.at(3).num(), 1e-4, "сумма вершин");
        near(g.uv.iter().flatten().sum(), e.at(4).num(), 1e-4, "сумма uv");
    }
}

#[test]
fn rays() {
    let (_, w) = setup();
    for e in reference().get("rays").arr() {
        let h = w.raycast(v3(e, 0), v3(e, 3), 160.0);
        near(h.map_or(-1.0, |h| h.t), e.at(6).num(), 1e-5, "длина луча");
        if let Some(h) = h {
            assert_eq!(h.n.map(|v| v + 0.0), v3(e, 7).map(|v| v + 0.0));
        }
    }
}

#[test]
fn light() {
    let r = reference();
    let (m, w) = setup();
    let l = Lighter::new(&m);
    let g = build_geometry(&m, &w, CELL);
    for e in r.get("light").arr() {
        // в эталоне координаты округлены до 1e-9; на стыке коробок этого хватает, чтобы луч ушёл в другую сторону,
        // поэтому берём точную вершину из геометрии
        let (rp, n) = (v3(e, 0), v3(e, 3));
        let p = g.groups.iter().flat_map(|g| g.pos.iter().zip(&g.nrm)).find(|(p, q)| **q == n && (0..3).all(|i| (p[i] - rp[i]).abs() < 2e-9));
        let c = l.at(&m, &w, *p.expect("вершина есть").0, n);
        for (k, c) in c.into_iter().enumerate() {
            near(tone(c), e.at(6 + k).num(), 1e-6, "свет");
        }
    }
    for e in r.get("levels").arr() {
        near(l.level(&m, &w, v3(e, 0)), e.at(3).num(), 1e-6, "яркость персонажа");
    }
}

#[test]
fn movement_and_weapons() {
    let (_, w) = setup();
    for (run, e) in reference().get("moves").arr().iter().enumerate() {
        let st = e.get("st");
        let inv = Inventory { p: Some(Ammo::full(Wpn::Rifle)), ..Inventory::default() };
        let mut p = Sim { id: 7, body: Body::new(st.at(0).num(), st.at(1).num(), st.at(2).num(), st.at(3).num()), inv, frozen: false };
        let mut shots = Vec::new();
        let mut trace = e.get("tr").arr().iter();
        for (i, c) in e.get("cmds").arr().iter().enumerate() {
            let seq = i as i32 + 1;
            let cmd = Cmd { seq, k: c.at(0).int() as u32, yaw: c.at(1).num(), pitch: c.at(2).num(), rt: 0.0 };
            if let Some(f) = sim_cmd(&w, &mut p, &cmd) {
                shots.push((seq, f.dirs[0]));
            }
            if seq % 30 == 0 {
                let t = trace.next().unwrap();
                let (b, v) = (&p.body, &p.inv);
                let bit = |b: bool| b as i32 as f64;
                let got = [
                    b.x, b.y, b.z, b.vx, b.vy, b.vz, bit(b.g), bit(b.c), bit(v.cur == Slot::P),
                    v.p.unwrap().mag as f64, v.p.unwrap().res as f64, v.s.unwrap().mag as f64, v.cd, v.rl, v.sa,
                ];
                for (k, g) in got.into_iter().enumerate() {
                    near(g, t.at(k).num(), 1e-6, &format!("серия {run}, такт {seq}, поле {k}"));
                }
            }
        }
        assert_eq!(shots.len() as f64, e.get("shots").num());
        for (s, e) in shots.iter().zip(e.get("sd").arr()) {
            assert_eq!(s.0, e.at(0).int());
            for k in 0..3 {
                near(s.1[k], e.at(1 + k).num(), 1e-8, "направление пули");
            }
        }
    }
}

#[test]
fn navigation() {
    let r = reference();
    let (m, w) = setup();
    let seeds: Vec<_> = m.spawns.iter().flatten().copied().collect();
    let mut nav = Nav::new(&w, &m.bounds, &seeds);
    assert_eq!(nav.nodes.len() as f64, r.get("nav").num());
    assert_eq!(nav.nodes.iter().map(|n| n.links.len()).sum::<usize>() as f64, r.get("links").num());
    for e in r.get("paths").arr() {
        let (a, b) = (nav.nearest(v3(e, 0)), nav.nearest(v3(e, 3)));
        let p = nav.path(a, b).expect("путь есть");
        let len: f64 = p.windows(2).map(|s| hypot3(s[1][0] - s[0][0], (s[1][1] - s[0][1]) * 2.0, s[1][2] - s[0][2])).sum();
        near(len, e.at(7).num(), 1e-3, "длина пути");
    }
}

#[test]
fn textures_match() {
    let r = reference();
    for m in MATS.into_iter().filter(|&m| m != Mat::Clip) {
        let (img, e) = (textures::paint(m), r.get("tex").get(m.name()));
        near(img.iter().map(|&v| v as f64).sum(), e.get("sum").num(), 40.0, m.name());
        for i in 0..200 {
            let o = (i * 811 % 16384) * 4;
            for k in 0..3 {
                near(img[o + k] as f64, e.get("px").at(i * 3 + k).num(), 1.0, m.name());
            }
        }
    }
}
