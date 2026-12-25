//! Матч внутри браузера, для страницы без сервера. Работает во второй копии game.wasm в фоновом потоке (web/host.js):
//! правила, боты и проверки те же, что в программе-сервере, меняется только то, как доходят сообщения.
use crate::{sys, take_str};
use osobnyak_core::json::Json;
use osobnyak_game::rng::Rng;
use osobnyak_game::room::{Host, Out, Room};
use std::cell::RefCell;

thread_local! {
    static ROOM: RefCell<Option<Room>> = const { RefCell::new(None) };
}
fn room(f: impl FnOnce(&mut Room)) {
    ROOM.with_borrow_mut(|r| r.as_mut().map(f));
}

#[no_mangle]
pub extern "C" fn host_start() {
    std::panic::set_hook(Box::new(|i| sys::panic(&i.to_string())));
    let rng = Rng::new((sys::random() * (1u64 << 53) as f64) as u64);
    ROOM.set(Some(Room::new(rng, false, Host { log: sys::log, now: sys::now })));
}
/// own — соединение самого хозяина страницы: он и ведущий.
#[no_mangle]
pub extern "C" fn host_open(c: u32, own: i32) {
    let ip = if own != 0 { "127.0.0.1" } else { "друг" };
    room(|r| r.open(c.into(), Out { send: Box::new(move |s| sys::host_send(c, s)), ip: ip.into() }));
}
#[no_mangle]
pub unsafe extern "C" fn host_message(c: u32, p: *mut u8, n: usize) {
    if let Some(m) = Json::parse(&take_str(p, n)) {
        room(|r| r.message(c.into(), &m));
    }
}
#[no_mangle]
pub extern "C" fn host_close(c: u32) {
    room(|r| r.close(c.into()));
}
#[no_mangle]
pub extern "C" fn host_advance(dt: f64) {
    room(|r| r.advance(dt));
}
