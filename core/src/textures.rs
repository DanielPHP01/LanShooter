//! Процедурные текстуры 128×128: рисуются кодом при загрузке, картинок в игре нет.
//! Шум периодический, поэтому повторяется без швов.
use crate::map::Mat;

pub const N: usize = 128;
const NF: f64 = 128.0;
type Rgb = [f64; 3];

/// Хэш координат в [0, 1].
fn hash(x: i32, y: i32, s: i32) -> f64 {
    let mut h = (x.wrapping_mul(374761393)).wrapping_add(y.wrapping_mul(668265263)).wrapping_add(s.wrapping_mul(982451653)) as u32;
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    h ^= h >> 16;
    h as f64 / 4294967295.0
}

/// Периодический шум; px, py — период в ячейках решётки.
fn vn(x: f64, y: f64, px: i32, py: i32, s: i32) -> f64 {
    let (xi, yi) = (x.floor(), y.floor());
    let (xf, yf) = (x - xi, y - yi);
    let (u, v) = (xf * xf * (3.0 - 2.0 * xf), yf * yf * (3.0 - 2.0 * yf));
    let (x0, y0) = ((xi as i32).rem_euclid(px), (yi as i32).rem_euclid(py));
    let (x1, y1) = ((x0 + 1) % px, (y0 + 1) % py);
    let (a, b, c, d) = (hash(x0, y0, s), hash(x1, y0, s), hash(x0, y1, s), hash(x1, y1, s));
    a + (b - a) * u + (c - a) * v + (a - b - c + d) * u * v
}
/// Несколько октав шума. px, py — сколько «пятен» по осям на всю текстуру.
fn fbm_o(x: i32, y: i32, px: i32, py: i32, s: i32, oct: i32) -> f64 {
    let (mut sum, mut amp, mut tot, mut f) = (0.0, 0.5, 0.0, 1);
    for i in 0..oct {
        sum += amp * vn(x as f64 / NF * (px * f) as f64, y as f64 / NF * (py * f) as f64, px * f, py * f, s + i * 17);
        tot += amp;
        amp *= 0.5;
        f *= 2;
    }
    sum / tot
}
fn fbm(x: i32, y: i32, px: i32, py: i32, s: i32) -> f64 {
    fbm_o(x, y, px, py, s, 4)
}
fn grain(x: i32, y: i32, s: i32, a: f64) -> f64 {
    (hash(x, y, s) - 0.5) * a
}
fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}
/// Тёплый оттенок серого (камень, штукатурка).
fn tint(v: f64, w: f64) -> Rgb {
    [v, v * (1.0 - 0.04 * w), v * (1.0 - 0.1 * w)]
}
fn min4(a: i32, b: i32, c: i32, d: i32) -> i32 {
    a.min(b).min(c).min(d)
}

fn pixel(m: Mat, x: i32, y: i32) -> Rgb {
    use Mat::*;
    let tau2 = std::f64::consts::PI;
    match m {
        Grass => {
            let (n, blade) = (fbm(x, y, 4, 4, 1) - 0.5, grain(x, y, 2, 30.0));
            let dirt = (fbm(x, y, 12, 12, 3) - 0.6).max(0.0) * 3.4;
            [mix(84.0 + n * 46.0 + blade * 0.5, 122.0, dirt), mix(124.0 + n * 34.0 + blade, 104.0, dirt), mix(48.0 + n * 20.0, 62.0, dirt)]
        }
        Leaves => {
            let spot = if hash(x, y, 142) > 0.92 { -26.0 } else { 0.0 };
            let v = (fbm(x, y, 12, 12, 141) - 0.5) * 100.0 + spot;
            [48.0 + v * 0.5, 98.0 + v, 40.0 + v * 0.4]
        }
        Hedge => {
            let v = (fbm(x, y, 24, 24, 151) - 0.5) * 90.0 + grain(x, y, 152, 22.0);
            [42.0 + v * 0.45, 96.0 + v, 42.0 + v * 0.35]
        }
        Cobble => {
            let (row, ly) = (y / 11, y % 11);
            let off = (row % 2) * 8;
            let (cx, lx) = ((x + off) / 16, (x + off) % 16);
            let edge = min4(lx, 15 - lx, ly, 10 - ly) as f64;
            let g = fbm(x, y, 16, 16, 9) - 0.5;
            if edge < 1.2 {
                return tint(58.0 + g * 24.0, 1.0);
            }
            tint((120.0 + hash(cx, row, 5) * 52.0) * (0.9 + (edge / 3.0).min(1.0) * 0.1) + g * 60.0 + grain(x, y, 4, 16.0), 0.8)
        }
        Path => {
            let (g, p) = (fbm(x, y, 12, 12, 161) - 0.5, hash(x, y, 162));
            let pebble = if p > 0.985 { 46.0 } else if p < 0.03 { -46.0 } else { 0.0 };
            let v = 170.0 + g * 64.0 + pebble + grain(x, y, 163, 20.0);
            [v, v * 0.9, v * 0.7]
        }
        Brick => {
            let (row, by) = (y / 12, y % 12);
            let off = (row % 2) * 16;
            let (bx, id) = ((x + off) % 32, hash((x + off) / 32, row, 7));
            let g = fbm(x, y, 16, 16, 11) - 0.5;
            if bx < 2 || by < 2 {
                return tint(164.0 + g * 40.0 + grain(x, y, 6, 20.0), 0.6);
            }
            let edge = if min4(bx, 31 - bx, by, 11 - by) < 3 { 0.82 } else { 1.0 };
            let v = (134.0 + id * 36.0) * (1.0 + g * 0.36) * edge + grain(x, y, 8, 22.0);
            [v, v * 0.42 + g * 10.0, v * 0.33]
        }
        Plaster | Clip => {
            let pit = if hash(x, y, 23) > 0.993 { -30.0 } else { 0.0 };
            tint(212.0 + (fbm(x, y, 4, 4, 21) - 0.5) * 28.0 + grain(x, y, 24, 6.0) + pit, 0.7)
        }
        Ceiling => {
            let v = 226.0 + (fbm(x, y, 4, 4, 26) - 0.5) * 14.0 + grain(x, y, 27, 5.0);
            [v, v * 0.99, v * 0.95]
        }
        Wallpaper => {
            let k = 1.0 + (fbm(x, y, 8, 8, 31) - 0.5) * 0.45 + grain(x, y, 33, 0.1);
            if ((x % 32) - 16).abs() + ((y % 32) - 16).abs() < 7 {
                return [150.0 * k, 116.0 * k, 66.0 * k];
            }
            let s = if x % 32 < 16 { 1.0 } else { 0.92 };
            [120.0 * k * s, 34.0 * k * s, 38.0 * k * s]
        }
        Wood | WoodDark => {
            // доски с длинными волокнами
            let (plank, lx) = (x / 32, x % 32);
            if m == Wood {
                let v = (fbm_o(x, y, 16, 2, 42 + plank, 3) - 0.5) * 96.0 + (hash(plank, 0, 41) - 0.5) * 24.0;
                let seam = if lx < 2 { 0.5 } else { 1.0 };
                [(170.0 + v) * seam, (116.0 + v * 0.66) * seam, (66.0 + v * 0.42) * seam]
            } else {
                let v = (fbm_o(x, y, 16, 2, 44 + plank, 3) - 0.5) * 80.0 + (hash(plank, 1, 43) - 0.5) * 20.0;
                let seam = if lx < 2 { 0.45 } else { 1.0 };
                [(100.0 + v) * seam, (62.0 + v * 0.6) * seam, (36.0 + v * 0.36) * seam]
            }
        }
        Tile => {
            let g = fbm(x, y, 4, 4, 51) - 0.5;
            if x % 32 < 2 || y % 32 < 2 {
                return tint(124.0 + g * 18.0, 0.4);
            }
            let light = (x / 32 + y / 32) % 2 == 0;
            let v = if light { 226.0 + g * 24.0 } else { 58.0 + g * 12.0 } + grain(x, y, 52, 8.0);
            if light { [v, v * 0.98, v * 0.94] } else { [v * 0.86, v * 0.92, v] }
        }
        Marble => {
            if x % 64 < 2 || y % 64 < 2 {
                return [120.0, 116.0, 108.0];
            }
            let vein = 1.0 - (fbm(x, y, 3, 3, 61) * 2.0 - 1.0).abs();
            let base = if (x / 64 + y / 64) % 2 != 0 { 222.0 } else { 202.0 };
            let v = base - vein.powi(14) * 70.0 + (fbm(x, y, 8, 8, 62) - 0.5) * 14.0;
            [v, v * 0.985, v * 0.955]
        }
        Stone => {
            let (row, by) = (y / 32, y % 32);
            let off = (row % 2) * 32;
            let bx = (x + off) % 64;
            if bx < 2 || by < 2 {
                return tint(118.0 + (fbm(x, y, 6, 6, 72) - 0.5) * 30.0, 0.6);
            }
            let id = hash((x + off) / 64, row, 71);
            tint(196.0 + (id - 0.5) * 34.0 + (fbm(x, y, 6, 6, 73) - 0.5) * 56.0 + grain(x, y, 74, 10.0), 0.8)
        }
        Concrete => {
            let seam = if y % 32 < 1 { -22.0 } else { 0.0 };
            let pit = if hash(x, y, 82) > 0.99 { -40.0 } else { 0.0 };
            let v = 134.0 + (fbm(x, y, 6, 6, 81) - 0.5) * 44.0 + grain(x, y, 83, 12.0) + seam + pit;
            [v, v * 0.99, v * 0.96]
        }
        Roof => {
            let (row, by) = (y / 12, y % 12);
            let off = (row % 2) * 8;
            let g = fbm(x, y, 8, 8, 92) - 0.5;
            if (x + off) % 16 < 1 || by > 10 {
                return [40.0 + g * 10.0, 38.0 + g * 10.0, 46.0 + g * 10.0];
            }
            let v = 74.0 + hash((x + off) / 16, row, 91) * 26.0 + g * 30.0;
            [v * 0.95, v * 0.97, v * 1.08]
        }
        Crate => {
            if x < 6 || y < 6 || x > 121 || y > 121 {
                return [92.0, 60.0, 30.0];
            }
            let mut v = 172.0 + (fbm(x, y, 2, 16, 101) - 0.5) * 60.0 + grain(x, y, 102, 14.0);
            if y % 26 < 2 {
                v *= 0.55;
            }
            if (x - y).abs() < 4 || (x + y - 127).abs() < 4 {
                v *= 0.7;
            }
            [v, v * 0.73, v * 0.4]
        }
        Metal => {
            let s = (hash(0, y, 111) - 0.5) * 16.0 + if y % 42 < 2 { -30.0 } else { 0.0 };
            let rust = ((fbm(x, y, 4, 4, 113) - 0.5) * 2.0 - 0.1).max(0.0);
            [mix(92.0 + s, 128.0, rust), mix(104.0 + s, 74.0, rust), mix(116.0 + s, 44.0, rust)]
        }
        Water => {
            let w = (x as f64 / NF * tau2 * 6.0 + (fbm(x, y, 6, 2, 121) - 0.5) * 9.0).sin();
            [40.0 + w * 8.0, 96.0 + w * 14.0, 132.0 + w * 18.0]
        }
        Shelf => {
            if y % 32 < 4 {
                return tint(96.0 + (fbm(x, y, 8, 2, 131) - 0.5) * 20.0, 0.8);
            }
            const BOOKS: [Rgb; 7] = [[124.0, 32.0, 32.0], [34.0, 64.0, 116.0], [44.0, 96.0, 44.0], [156.0, 124.0, 52.0], [96.0, 44.0, 96.0], [64.0, 54.0, 42.0], [150.0, 140.0, 120.0]];
            let c = BOOKS[(hash(x / 9, y / 32, 122) * 7.0) as usize % 7];
            let k = if x % 9 < 1 { 0.6 } else { 1.0 } * (1.0 + (fbm(x, y, 16, 4, 123) - 0.5) * 0.3);
            [c[0] * k, c[1] * k, c[2] * k]
        }
        Bark => {
            let v = 92.0 + (fbm(x, y, 16, 3, 132) - 0.5) * 80.0 + grain(x, y, 133, 10.0);
            [v * 1.05, v * 0.8, v * 0.6]
        }
        Brass => {
            let v = 196.0 + (fbm(x, y, 6, 6, 171) - 0.5) * 60.0;
            [v, v * 0.8, v * 0.36]
        }
        Bed => {
            let g = fbm(x, y, 6, 6, 181) - 0.5;
            if y < 40 {
                let v = 232.0 + g * 30.0 + grain(x, y, 182, 5.0);
                return [v, v, v * 0.96];
            }
            let k = 0.8 + g * 0.4;
            [122.0 * k, 42.0 * k, 52.0 * k]
        }
        Painting | Painting2 => {
            if x < 6 || y < 6 || x > 121 || y > 121 {
                return [170.0, 130.0, 50.0];
            }
            if m == Painting {
                let g = fbm(x, y, 4, 4, 191) - 0.5;
                if (y as f64) < 74.0 + (x as f64 / NF * tau2 * 4.0).sin() * 8.0 {
                    return [120.0 + g * 40.0, 150.0 + g * 30.0, 196.0 + g * 20.0];
                }
                if y < 100 {
                    return [70.0 + g * 40.0, 110.0 + g * 30.0, 60.0 + g * 20.0];
                }
                return [150.0 + g * 40.0, 140.0 + g * 30.0, 96.0 + g * 20.0];
            }
            let g = fbm(x, y, 4, 4, 201) - 0.5;
            if crate::hypot2(x as f64 - 64.0, y as f64 - 52.0) < 22.0 {
                return [200.0 + g * 30.0, 170.0 + g * 30.0, 140.0 + g * 20.0];
            }
            if y > 80 && (x - 64).abs() < 28 {
                return [40.0 + g * 20.0, 40.0 + g * 20.0, 70.0 + g * 20.0];
            }
            [70.0 + g * 40.0, 30.0 + g * 20.0, 30.0 + g * 20.0]
        }
    }
}

/// RGBA, строки сверху вниз.
pub fn paint(m: Mat) -> Vec<u8> {
    let mut out = Vec::with_capacity(N * N * 4);
    for y in 0..N as i32 {
        for x in 0..N as i32 {
            // как в Canvas: округление до ближайшего, половина — к чётному
            out.extend(pixel(m, x, y).map(|v| v.clamp(0.0, 255.0).round_ties_even() as u8));
            out.push(255);
        }
    }
    out
}
