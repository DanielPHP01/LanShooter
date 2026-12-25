//! Всё, что игра просит у браузера. Единственное место с внешними вызовами: остальной код — обычный Rust.
mod raw {
    #[link(wasm_import_module = "env")]
    extern "C" {
        pub fn gl_program(v: *const u8, vn: usize, f: *const u8, fn_: usize) -> i32;
        pub fn gl_check(p: i32);
        pub fn gl_uniform(p: i32, n: *const u8, l: usize) -> i32;
        pub fn gl_buffer() -> i32;
        pub fn gl_buffer_data(b: i32, index: i32, p: *const u8, n: usize, dynamic: i32);
        pub fn gl_vao() -> i32;
        pub fn gl_attr(vao: i32, b: i32, loc: i32, size: i32, ty: i32, norm: i32, stride: i32, off: i32);
        pub fn gl_index(vao: i32, b: i32);
        pub fn gl_texture_array(size: i32, layers: i32, p: *const u8, n: usize) -> i32;
        pub fn gl_light_texture(w: i32, h: i32, p: *const u8, n: usize);
        pub fn gl_sampler(l: i32, unit: i32);
        pub fn gl_use(p: i32);
        pub fn gl_bind_vao(v: i32);
        pub fn gl_bind_texture(t: i32);
        pub fn gl_u1(l: i32, x: f32);
        pub fn gl_u3(l: i32, x: f32, y: f32, z: f32);
        pub fn gl_m4(l: i32, p: *const f32);
        pub fn gl_draw(first: i32, n: i32, indexed: i32);
        pub fn gl_begin(w: i32, h: i32, samples: i32);
        pub fn gl_end();
        pub fn gl_ms() -> f64;
        pub fn gl_clear_depth();
        pub fn gl_state(blend: i32, write: i32, cull: i32, offset: i32);

        pub fn au_init(vol: f64);
        pub fn au_volume(v: f64);
        pub fn au_ready() -> i32;
        pub fn au_bus(vol: f64, pan: f64, cutoff: f64, wet: f64);
        pub fn au_noise(delay: f64, dur: f64, f0: f64, f1: f64, q: f64, ty: i32, gain: f64);
        pub fn au_tone(delay: f64, dur: f64, f0: f64, f1: f64, wave: i32, gain: f64);

        pub fn ui_text(i: *const u8, n: usize, p: *const u8, l: usize);
        pub fn ui_html(i: *const u8, n: usize, p: *const u8, l: usize);
        pub fn ui_class(i: *const u8, n: usize, p: *const u8, l: usize, on: i32);
        pub fn ui_style(i: *const u8, n: usize, k: *const u8, kl: usize, p: *const u8, l: usize);
        pub fn ui_value(i: *const u8, n: usize, p: *const u8, l: usize);
        pub fn ui_focus(i: *const u8, n: usize, on: i32);
        pub fn ov_clear();
        pub fn ov_rect(x: f64, y: f64, w: f64, h: f64, c: u32);
        pub fn ov_circle(x: f64, y: f64, r: f64, c: u32);
        pub fn ov_arc(x: f64, y: f64, r: f64, a: f64, b: f64, w: f64, c: u32);
        pub fn ov_line(x0: f64, y0: f64, x1: f64, y1: f64, w: f64, c: u32);
        pub fn ov_text(p: *const u8, n: usize, x: f64, y: f64, size: f64, c: u32);
        pub fn ov_new_image(w: i32, h: i32, p: *const u8, n: usize) -> i32;
        pub fn ov_image(i: i32, x: f64, y: f64, w: f64, h: f64, alpha: f64);

        pub fn log(p: *const u8, n: usize);
        pub fn panic(p: *const u8, n: usize);
        pub fn now() -> f64;
        pub fn random() -> f64;
        pub fn ret(p: *const u8, n: usize);
        pub fn save(p: *const u8, n: usize);
        pub fn net_connect();
        pub fn net_send(p: *const u8, n: usize);
        pub fn mouse_lock(on: i32);
        pub fn host_send(c: u32, p: *const u8, n: usize);
    }
}

// SAFETY для всего файла: функции моста читают переданную память только во время вызова,
// а указатели и длины всегда берутся из живых срезов.
macro_rules! bridge {
    ($($name:ident($($a:ident: $t:ty),*) $(-> $r:ty)?;)*) => {
        $(pub fn $name($($a: $t),*) $(-> $r)? { unsafe { raw::$name($($a),*) } })*
    };
}
bridge! {
    gl_check(p: i32);
    gl_buffer() -> i32;
    gl_vao() -> i32;
    gl_attr(vao: i32, b: i32, loc: i32, size: i32, ty: i32, norm: i32, stride: i32, off: i32);
    gl_index(vao: i32, b: i32);
    gl_use(p: i32);
    gl_bind_vao(v: i32);
    gl_bind_texture(t: i32);
    gl_u1(l: i32, x: f32);
    gl_u3(l: i32, x: f32, y: f32, z: f32);
    gl_draw(first: i32, n: i32, indexed: i32);
    gl_sampler(l: i32, unit: i32);
    gl_begin(w: i32, h: i32, samples: i32);
    gl_end();
    gl_ms() -> f64;
    gl_clear_depth();
    gl_state(blend: i32, write: i32, cull: i32, offset: i32);
    au_init(vol: f64);
    au_volume(v: f64);
    au_bus(vol: f64, pan: f64, cutoff: f64, wet: f64);
    au_noise(delay: f64, dur: f64, f0: f64, f1: f64, q: f64, ty: i32, gain: f64);
    au_tone(delay: f64, dur: f64, f0: f64, f1: f64, wave: i32, gain: f64);
    ov_clear();
    ov_rect(x: f64, y: f64, w: f64, h: f64, c: u32);
    ov_circle(x: f64, y: f64, r: f64, c: u32);
    ov_arc(x: f64, y: f64, r: f64, a: f64, b: f64, w: f64, c: u32);
    ov_line(x0: f64, y0: f64, x1: f64, y1: f64, w: f64, c: u32);
    ov_image(i: i32, x: f64, y: f64, w: f64, h: f64, alpha: f64);
    now() -> f64;
    random() -> f64;
    net_connect();
}

/// Типы данных WebGL.
pub const FLOAT: i32 = 0x1406;
pub const UBYTE: i32 = 0x1401;
pub const BYTE: i32 = 0x1400;

/// Простые числа, которые можно показать как байты: без полей-ссылок и дыр выравнивания.
pub trait Pod: Copy {}
impl Pod for f32 {}
impl Pod for u32 {}
impl Pod for u8 {}

pub fn gl_buffer_data<T: Pod>(b: i32, index: bool, data: &[T], dynamic: bool) {
    unsafe { raw::gl_buffer_data(b, index as i32, data.as_ptr().cast(), std::mem::size_of_val(data), dynamic as i32) }
}
pub fn gl_program(vs: &str, fs: &str) -> i32 {
    unsafe { raw::gl_program(vs.as_ptr(), vs.len(), fs.as_ptr(), fs.len()) }
}
pub fn gl_uniform(p: i32, name: &str) -> i32 {
    unsafe { raw::gl_uniform(p, name.as_ptr(), name.len()) }
}
pub fn gl_texture_array(size: i32, layers: i32, rgba: &[u8]) -> i32 {
    assert_eq!(rgba.len(), (size * size * layers * 4) as usize);
    unsafe { raw::gl_texture_array(size, layers, rgba.as_ptr(), rgba.len()) }
}
/// Свет карты: RGB по 10 бит. Привязан один раз ко второму месту, остальные текстуры его не вытесняют.
pub fn gl_light_texture(w: i32, h: i32, px: &[u32]) {
    assert_eq!(px.len(), (w * h) as usize);
    unsafe { raw::gl_light_texture(w, h, px.as_ptr().cast(), std::mem::size_of_val(px)) }
}
pub fn gl_m4(l: i32, m: &[f32; 16]) {
    unsafe { raw::gl_m4(l, m.as_ptr()) }
}
pub fn au_ready() -> bool {
    unsafe { raw::au_ready() != 0 }
}
pub fn ui_text(id: &str, v: &str) {
    unsafe { raw::ui_text(id.as_ptr(), id.len(), v.as_ptr(), v.len()) }
}
pub fn ui_html(id: &str, v: &str) {
    unsafe { raw::ui_html(id.as_ptr(), id.len(), v.as_ptr(), v.len()) }
}
pub fn ui_class(id: &str, class: &str, on: bool) {
    unsafe { raw::ui_class(id.as_ptr(), id.len(), class.as_ptr(), class.len(), on as i32) }
}
pub fn ui_style(id: &str, key: &str, v: &str) {
    unsafe { raw::ui_style(id.as_ptr(), id.len(), key.as_ptr(), key.len(), v.as_ptr(), v.len()) }
}
pub fn ui_value(id: &str, v: &str) {
    unsafe { raw::ui_value(id.as_ptr(), id.len(), v.as_ptr(), v.len()) }
}
pub fn ui_focus(id: &str, on: bool) {
    unsafe { raw::ui_focus(id.as_ptr(), id.len(), on as i32) }
}
pub fn ov_text(s: &str, x: f64, y: f64, size: f64, c: u32) {
    unsafe { raw::ov_text(s.as_ptr(), s.len(), x, y, size, c) }
}
pub fn ov_new_image(w: i32, h: i32, rgba: &[u8]) -> i32 {
    assert_eq!(rgba.len(), (w * h * 4) as usize);
    unsafe { raw::ov_new_image(w, h, rgba.as_ptr(), rgba.len()) }
}
pub fn log(s: &str) {
    unsafe { raw::log(s.as_ptr(), s.len()) }
}
pub fn panic(s: &str) {
    unsafe { raw::panic(s.as_ptr(), s.len()) }
}
pub fn ret(s: &str) {
    unsafe { raw::ret(s.as_ptr(), s.len()) }
}
pub fn save(s: &str) {
    unsafe { raw::save(s.as_ptr(), s.len()) }
}
pub fn net_send(s: &str) {
    unsafe { raw::net_send(s.as_ptr(), s.len()) }
}
/// Сообщение матча игроку с соединением c (см. host.rs).
pub fn host_send(c: u32, s: &str) {
    unsafe { raw::host_send(c, s.as_ptr(), s.len()) }
}
pub fn mouse_lock(on: bool) {
    unsafe { raw::mouse_lock(on as i32) }
}
pub fn rnd(a: f64, b: f64) -> f64 {
    a + random() * (b - a)
}
