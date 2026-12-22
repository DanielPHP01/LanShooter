//! Матрицы 4×4 по столбцам, как их ждёт WebGL.
pub type M4 = [f32; 16];

pub const ID: M4 = [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.];

pub fn mul(a: &M4, b: &M4) -> M4 {
    std::array::from_fn(|i| {
        let (c, r) = (i / 4, i % 4);
        (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum()
    })
}
/// Произведение цепочки слева направо.
pub fn chain(list: &[M4]) -> M4 {
    list.iter().skip(1).fold(list[0], |a, b| mul(&a, b))
}
pub fn trans(x: f64, y: f64, z: f64) -> M4 {
    let mut m = ID;
    (m[12], m[13], m[14]) = (x as f32, y as f32, z as f32);
    m
}
pub fn scale(x: f64, y: f64, z: f64) -> M4 {
    let mut m = ID;
    (m[0], m[5], m[10]) = (x as f32, y as f32, z as f32);
    m
}
pub fn rot_x(a: f64) -> M4 {
    let (s, c) = (a.sin() as f32, a.cos() as f32);
    [1., 0., 0., 0., 0., c, s, 0., 0., -s, c, 0., 0., 0., 0., 1.]
}
pub fn rot_y(a: f64) -> M4 {
    let (s, c) = (a.sin() as f32, a.cos() as f32);
    [c, 0., -s, 0., 0., 1., 0., 0., s, 0., c, 0., 0., 0., 0., 1.]
}
pub fn rot_z(a: f64) -> M4 {
    let (s, c) = (a.sin() as f32, a.cos() as f32);
    [c, s, 0., 0., -s, c, 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.]
}
/// Перспектива; fov — вертикальный угол в градусах.
pub fn persp(fov: f64, aspect: f64, near: f64, far: f64) -> M4 {
    let t = 1.0 / (fov.to_radians() / 2.0).tan();
    let mut m = [0.0; 16];
    m[0] = (t / aspect) as f32;
    m[5] = t as f32;
    m[10] = ((far + near) / (near - far)) as f32;
    m[11] = -1.0;
    m[14] = (2.0 * far * near / (near - far)) as f32;
    m
}
pub fn apply(m: &M4, p: [f64; 3]) -> [f64; 4] {
    std::array::from_fn(|r| m[r] as f64 * p[0] + m[4 + r] as f64 * p[1] + m[8 + r] as f64 * p[2] + m[12 + r] as f64)
}

/// Камера: положение, поворот и готовые матрицы. Смотрит вдоль −Z своей системы.
#[derive(Clone)]
pub struct Camera {
    pub p: [f64; 3],
    pub yaw: f64,
    pub right: [f64; 3],
    pub up: [f64; 3],
    pub fwd: [f64; 3],
    pub fov: f64,
    pub aspect: f64,
    pub vp: M4,
}
impl Camera {
    pub fn new(p: [f64; 3], yaw: f64, pitch: f64, fov: f64, aspect: f64) -> Camera {
        let r = mul(&rot_y(yaw), &rot_x(pitch));
        let col = |i: usize| -> [f64; 3] { std::array::from_fn(|k| r[i * 4 + k] as f64) };
        let (right, up, back) = (col(0), col(1), col(2));
        let dot = |a: [f64; 3]| -(a[0] * p[0] + a[1] * p[1] + a[2] * p[2]) as f32;
        let view = [
            r[0], r[4], r[8], 0., r[1], r[5], r[9], 0., r[2], r[6], r[10], 0., dot(right), dot(up), dot(back), 1.,
        ];
        let vp = mul(&persp(fov, aspect, 0.05, 600.0), &view);
        Camera { p, yaw, right, up, fwd: back.map(|v| -v), fov, aspect, vp }
    }
    /// Точка мира на экране w×h; None — за спиной.
    pub fn project(&self, p: [f64; 3], w: f64, h: f64) -> Option<(f64, f64)> {
        let c = apply(&self.vp, p);
        (c[3] > 0.1).then(|| ((c[0] / c[3] * 0.5 + 0.5) * w, (0.5 - c[1] / c[3] * 0.5) * h))
    }
    /// Видна ли коробка: отбрасываем, только если вся она за одной из плоскостей.
    pub fn sees(&self, lo: [f64; 3], hi: [f64; 3]) -> bool {
        let mut out = [true; 5];
        for i in 0..8 {
            let p = std::array::from_fn(|k| if i >> k & 1 == 0 { lo[k] } else { hi[k] });
            let c = apply(&self.vp, p);
            for (o, bad) in out.iter_mut().zip([c[0] > c[3], c[0] < -c[3], c[1] > c[3], c[1] < -c[3], c[3] < 0.0]) {
                *o &= bad;
            }
        }
        !out.contains(&true)
    }
}
