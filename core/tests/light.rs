//! Запечённый свет: отражения от стен, независимость от числа потоков, разбор файла.
use osobnyak_core::map::{mansion, Mat, MATS};
use osobnyak_core::mapgeom::{albedo, bake_colors, build_geometry, read_bake, write_bake, Lighter, CELL, PACK};
use osobnyak_core::textures;
use osobnyak_core::world::World;

#[test]
fn albedo_matches_textures() {
    for m in MATS {
        let px = textures::paint(m);
        let n = px.len() as f64 / 4.0;
        for (k, a) in albedo(m).into_iter().enumerate() {
            let avg = px.iter().skip(k).step_by(4).map(|&v| v as f64).sum::<f64>() / n / 255.0;
            assert!((avg - a as f64).abs() < 0.02, "{m:?}: {avg} вместо {a}");
        }
    }
}

#[test]
fn bake_bounces_and_does_not_depend_on_threads() {
    let map = mansion();
    let w = World::new(&map.boxes);
    let g = build_geometry(&map, &w, CELL);
    let t = std::thread::available_parallelism().map_or(4, |n| n.get());
    let (a, b) = (bake_colors(&map, &w, &g, t), bake_colors(&map, &w, &g, 1));
    assert!(a == b, "свет зависит от числа потоков");
    assert_eq!(read_bake(&map, &g, &write_bake(&map, &g, &a)).as_deref(), Some(&a[..]));
    assert!(read_bake(&map, &g, &write_bake(&map, &g, &a[3..])).is_none());

    // ни одной чёрной или пересвеченной вершины
    assert!(a.iter().all(|&c| c > (0.01 * PACK) as u16 && (c as f64) < 1.55 * PACK));

    // потолок над красными обоями теплее неба: отражённый свет красный
    let mut base = 0;
    let (mut warm, mut n) = (0.0, 0);
    for q in &g.groups {
        if q.mat == Mat::Wallpaper {
            for i in base..base + q.pos.len() {
                warm += a[i * 3] as f64 / a[i * 3 + 2] as f64;
                n += 1;
            }
        }
        base += q.pos.len();
    }
    assert!(warm / n as f64 > 1.1, "стены с обоями освещены теплом: {}", warm / n as f64);

    // проба для бойца: на улице есть солнце, в подвальной тени его нет, числа разумные
    let l = Lighter::new(&map);
    for p in [[0.0, 1.3, -30.0], [0.0, 1.3, 0.0], [20.0, 1.3, 5.0]] {
        let q = l.probe(&map, &w, &g.faces, &a, p);
        for v in q.up.iter().chain(&q.down).chain(&q.sun) {
            assert!((0.0..3.0).contains(v), "{p:?}: {q:?}");
        }
    }
    let (out, inside) = (l.probe(&map, &w, &g.faces, &a, [0.0, 1.3, -30.0]), l.probe(&map, &w, &g.faces, &a, [0.0, 1.3, 0.0]));
    assert!(out.sun[0] > 0.8 && inside.sun[0] < 0.1, "солнце: {out:?} {inside:?}");
}
