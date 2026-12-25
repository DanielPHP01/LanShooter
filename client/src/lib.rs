//! «Особняк 5×5»: клиент на Rust, собирается в WebAssembly. Здесь только входы из браузера (их зовёт web/boot.js).
mod actor;
mod app;
mod audio;
mod fx;
mod gfx;
mod guns;
mod host;
mod hud;
mod lightmap;
mod m4;
mod models;
mod overlay;
mod sys;

use app::{App, Files};
use osobnyak_core::json::Json;
use std::cell::RefCell;

thread_local! {
    static FILES: RefCell<Files> = RefCell::default();
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}
fn app<R: Default>(f: impl FnOnce(&mut App) -> R) -> R {
    APP.with_borrow_mut(|a| a.as_mut().map(f).unwrap_or_default())
}

/// Память под данные от браузера. Забирает её take().
#[no_mangle]
pub extern "C" fn alloc(n: usize) -> *mut u8 {
    Box::into_raw(vec![0u8; n].into_boxed_slice()).cast()
}
/// SAFETY: p и n — ровно то, что вернул и получил alloc; мост передаёт их один раз.
unsafe fn take(p: *mut u8, n: usize) -> Vec<u8> {
    Box::from_raw(std::ptr::slice_from_raw_parts_mut(p, n)).into_vec()
}
unsafe fn take_str(p: *mut u8, n: usize) -> String {
    String::from_utf8_lossy(&take(p, n)).into_owned()
}

#[no_mangle]
pub unsafe extern "C" fn file(p: *mut u8, n: usize, which: i32) {
    let d = take(p, n);
    FILES.with_borrow_mut(|f| match which {
        0 => f.bake = d,
        _ => f.actors = d,
    });
}
#[no_mangle]
pub unsafe extern "C" fn start(p: *mut u8, n: usize) {
    std::panic::set_hook(Box::new(|i| sys::panic(&i.to_string())));
    let cfg = Json::parse(&take_str(p, n)).unwrap_or(Json::Null);
    let a = App::new(FILES.take(), &cfg);
    APP.set(Some(a));
}
#[no_mangle]
pub extern "C" fn frame() {
    app(|a| a.frame());
}
#[no_mangle]
pub extern "C" fn resize(w: f64, h: f64, dpr: f64) {
    app(|a| a.resize(w, h, dpr));
}
#[no_mangle]
pub extern "C" fn playing() -> i32 {
    app(|a| a.playing as i32)
}
#[no_mangle]
pub extern "C" fn net_open() {
    app(|a| a.net_open());
}
#[no_mangle]
pub extern "C" fn net_close() {
    app(|a| a.net_close());
}
#[no_mangle]
pub unsafe extern "C" fn net_message(p: *mut u8, n: usize) {
    if let Some(m) = Json::parse(&take_str(p, n)) {
        app(|a| a.net_message(&m));
    }
}
#[no_mangle]
pub unsafe extern "C" fn key(p: *mut u8, n: usize, down: i32, repeat: i32) -> i32 {
    let code = take_str(p, n);
    app(|a| a.key(&code, down != 0, repeat != 0) as i32)
}
#[no_mangle]
pub unsafe extern "C" fn ui_event(p: *mut u8, n: usize) {
    let ev = take_str(p, n);
    app(|a| a.ui(&ev));
}
#[no_mangle]
pub extern "C" fn focus_lost() {
    app(|a| a.release());
}
#[no_mangle]
pub extern "C" fn mouse_move(dx: f64, dy: f64, x: f64, y: f64) {
    app(|a| a.mouse_move(dx, dy, x, y));
}
#[no_mangle]
pub extern "C" fn mouse_button(b: i32, down: i32) {
    app(|a| a.mouse_button(b as usize, down != 0));
}
#[no_mangle]
pub extern "C" fn wheel(dir: f64) {
    app(|a| a.wheel(dir > 0.0));
}
#[no_mangle]
pub extern "C" fn lock_changed(on: i32) {
    app(|a| a.lock_changed(on));
}
#[no_mangle]
pub extern "C" fn debug_info() {
    sys::ret(&app(|a| a.debug_info()));
}
#[no_mangle]
pub extern "C" fn debug_keys(k: i32) {
    app(|a| a.debug_keys(k as u32));
}
#[no_mangle]
pub extern "C" fn debug_look(yaw: f64, pitch: f64) {
    app(|a| a.debug_look(yaw, pitch));
}
