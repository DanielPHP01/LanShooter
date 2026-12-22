//! Общая часть «Особняка 5×5». Один и тот же код собирается в сервер (exe) и в клиент (WebAssembly),
//! поэтому предсказание движения в браузере и расчёт на сервере не расходятся.
pub mod json;
pub mod map;
pub mod mapgeom;
pub mod movement;
pub mod nav;
pub mod textures;
pub mod weapons;
pub mod world;

/// Округление «как в протоколе»: половина всегда вверх, в том числе для отрицательных чисел.
pub fn round_half_up(v: f64) -> f64 {
    (v + 0.5).floor()
}
pub fn r2(v: f64) -> f64 {
    round_half_up(v * 100.0) / 100.0
}
pub fn r3(v: f64) -> f64 {
    round_half_up(v * 1000.0) / 1000.0
}
pub fn hypot2(a: f64, b: f64) -> f64 {
    (a * a + b * b).sqrt()
}
pub fn hypot3(a: f64, b: f64, c: f64) -> f64 {
    (a * a + b * b + c * c).sqrt()
}
