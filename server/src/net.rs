//! HTTP и WebSocket (RFC 6455) поверх std: два потока на игрока, без внешних библиотек.
use osobnyak_core::json::Json;
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, Sender, SyncSender};
use std::sync::Arc;
use std::time::{Duration, Instant};

const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
/// Сколько неотправленных сообщений терпим: около двух секунд игры. Дальше снимки пропускаются.
const QUEUE: usize = 64;
const MAX_CONNS: usize = 80;
const MAX_FRAME: usize = 64 * 1024;
/// Клиент раз в секунду отвечает на ping, так что тишина дольше этого — обрыв сети.
const SILENCE: Duration = Duration::from_secs(20);

pub enum Event {
    Open(u64, Out),
    Msg(u64, Json),
    Close(u64),
}

/// Очередь на отправку одному игроку.
pub struct Out {
    tx: SyncSender<Vec<u8>>,
    pub ip: String,
}
impl Out {
    /// Если игрок не успевает принимать, сообщение теряется: свежий снимок важнее старого.
    pub fn text(&self, s: &str) {
        let _ = self.tx.try_send(frame(1, s.as_bytes()));
    }
    #[cfg(test)]
    pub fn sink() -> (Out, Receiver<Vec<u8>>) {
        let (tx, rx) = sync_channel(QUEUE);
        (Out { tx, ip: "тест".into() }, rx)
    }
}

pub struct Files {
    /// Путь, тип и содержимое; всё лежит внутри exe.
    pub embedded: Vec<(&'static str, &'static str, Arc<[u8]>)>,
    /// Папка для разработки клиента: файлы оттуда важнее встроенных.
    pub www: Option<PathBuf>,
    /// Ответ на /info.json: адреса сервера на этот момент.
    pub info: Box<dyn Fn() -> String + Send + Sync>,
}
impl Files {
    fn get(&self, path: &str) -> Option<(&'static str, Arc<[u8]>)> {
        let path = if path == "/" { "/index.html" } else { path };
        if path == "/info.json" {
            return Some((mime(path), (self.info)().into_bytes().into()));
        }
        if let Some(root) = &self.www {
            // только простые имена: ни «..», ни дисков, ни обратных косых
            let safe = path.split('/').skip(1).all(|s| !s.is_empty() && !s.starts_with('.') && !s.contains(['\\', ':']));
            if safe {
                if let Ok(d) = std::fs::read(root.join(&path[1..])) {
                    return Some((mime(path), d.into()));
                }
            }
        }
        self.embedded.iter().find(|f| f.0 == path).map(|f| (f.1, f.2.clone()))
    }
}
pub fn mime(path: &str) -> &'static str {
    match path.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json",
        Some("wasm") => "application/wasm",
        _ => "application/octet-stream",
    }
}

pub fn serve(listener: TcpListener, files: Arc<Files>, tx: Sender<Event>) {
    let live = Arc::new(AtomicUsize::new(0));
    let next = Arc::new(AtomicU64::new(1));
    for s in listener.incoming() {
        let Ok(s) = s else {
            // например, закончились дескрипторы: не крутим цикл вхолостую
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
        let (files, tx, live2, next) = (files.clone(), tx.clone(), live.clone(), next.clone());
        if live.fetch_add(1, Ordering::Relaxed) >= MAX_CONNS {
            live.fetch_sub(1, Ordering::Relaxed);
            continue;
        }
        let ok = std::thread::Builder::new().stack_size(512 * 1024).spawn(move || {
            let _ = client(s, &files, &tx, &next);
            live2.fetch_sub(1, Ordering::Relaxed);
        });
        if ok.is_err() {
            live.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

struct Request {
    path: String,
    headers: Vec<(String, String)>,
    /// Байты после заголовков: первые кадры WebSocket могли прийти вместе с запросом.
    rest: Vec<u8>,
}
impl Request {
    fn header(&self, k: &str) -> &str {
        self.headers.iter().find(|h| h.0 == k).map_or("", |h| &h.1)
    }
}

fn read_request(s: &mut TcpStream) -> io::Result<Option<Request>> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 2048];
    let deadline = Instant::now() + Duration::from_secs(8);
    s.set_read_timeout(Some(Duration::from_secs(4)))?;
    let end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
        let n = s.read(&mut chunk)?;
        if n == 0 || buf.len() > 16 * 1024 || Instant::now() > deadline {
            return Ok(None);
        }
        buf.extend(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&buf[..end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    if first.next() != Some("GET") {
        return Ok(None);
    }
    let path = first.next().unwrap_or("/").split('?').next().unwrap_or("/").to_string();
    let headers = lines.filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string())).collect();
    Ok(Some(Request { path, headers, rest: buf[end + 4..].to_vec() }))
}

fn client(mut s: TcpStream, files: &Files, tx: &Sender<Event>, next: &AtomicU64) -> io::Result<()> {
    s.set_nodelay(true)?;
    s.set_write_timeout(Some(Duration::from_secs(10)))?;
    let Some(rq) = read_request(&mut s)? else { return Ok(()) };
    if rq.path == "/ws" {
        return websocket(s, rq, tx, next);
    }
    let (code, kind, body) = match files.get(&rq.path) {
        Some((k, b)) => ("200 OK", k, b),
        None => ("404 Not Found", "text/plain; charset=utf-8", Arc::from("нет такой страницы".as_bytes())),
    };
    let head = format!(
        "HTTP/1.1 {code}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-cache\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        body.len()
    );
    s.write_all(head.as_bytes())?;
    s.write_all(&body)?;
    s.shutdown(Shutdown::Write)
}

/// Чужая страница в браузере игрока не должна подключаться к серверу: сверяем Origin с адресом сервера.
fn same_origin(rq: &Request) -> bool {
    let o = rq.header("origin");
    o.is_empty() || o.split_once("://").is_some_and(|(_, h)| h.eq_ignore_ascii_case(rq.header("host")))
}

fn websocket(mut s: TcpStream, rq: Request, tx: &Sender<Event>, next: &AtomicU64) -> io::Result<()> {
    let key = rq.header("sec-websocket-key");
    if key.is_empty() || !rq.header("upgrade").eq_ignore_ascii_case("websocket") || !same_origin(&rq) {
        return s.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    }
    let accept = base64(&sha1(format!("{key}{GUID}").as_bytes()));
    s.write_all(format!("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n").as_bytes())?;
    s.set_read_timeout(Some(SILENCE))?;

    let id = next.fetch_add(1, Ordering::Relaxed);
    let ip = s.peer_addr().map_or("?".into(), |a| a.ip().to_canonical().to_string());
    let (out, queue) = sync_channel(QUEUE);
    let w = s.try_clone()?;
    std::thread::Builder::new().stack_size(128 * 1024).spawn(move || writer(w, queue))?;
    if tx.send(Event::Open(id, Out { tx: out.clone(), ip })).is_err() {
        return Ok(());
    }
    let r = reader(&mut s, rq.rest, id, &out, tx);
    let _ = tx.send(Event::Close(id));
    let _ = s.shutdown(Shutdown::Both);
    r
}

fn writer(mut s: TcpStream, queue: Receiver<Vec<u8>>) {
    while let Ok(f) = queue.recv() {
        if s.write_all(&f).is_err() {
            break;
        }
    }
    // очередь закрыта (игрок удалён) или запись не прошла: чтение в соседнем потоке тоже завершится
    let _ = s.shutdown(Shutdown::Both);
}

fn reader(s: &mut TcpStream, mut buf: Vec<u8>, id: u64, out: &SyncSender<Vec<u8>>, tx: &Sender<Event>) -> io::Result<()> {
    let mut chunk = [0u8; 8192];
    let mut msg: Vec<u8> = Vec::new();
    loop {
        while let Some((f, used)) = parse_frame(&buf)? {
            buf.drain(..used);
            match f.op {
                8 => {
                    let _ = out.try_send(frame(8, &[]));
                    return Ok(());
                }
                9 => {
                    let _ = out.try_send(frame(10, &f.data));
                }
                0..=2 => {
                    msg.extend(&f.data);
                    if msg.len() > MAX_FRAME {
                        return Err(io::ErrorKind::InvalidData.into());
                    }
                    if f.fin {
                        // непонятное сообщение просто пропускаем
                        if let Some(j) = std::str::from_utf8(&msg).ok().and_then(Json::parse) {
                            if tx.send(Event::Msg(id, j)).is_err() {
                                return Ok(());
                            }
                        }
                        msg.clear();
                    }
                }
                _ => {}
            }
        }
        let n = s.read(&mut chunk)?;
        if n == 0 {
            return Ok(());
        }
        buf.extend(&chunk[..n]);
    }
}

struct Frame {
    fin: bool,
    op: u8,
    data: Vec<u8>,
}
/// Ok(None) — кадр ещё не весь. Ошибка — кадр не по правилам (без маски или слишком большой).
fn parse_frame(b: &[u8]) -> io::Result<Option<(Frame, usize)>> {
    if b.len() < 2 {
        return Ok(None);
    }
    let (len, off) = match (b[1] & 0x7f) as usize {
        126 if b.len() >= 4 => (u16::from_be_bytes([b[2], b[3]]) as usize, 4),
        127 if b.len() >= 10 => (u64::from_be_bytes(b[2..10].try_into().unwrap()).min(usize::MAX as u64) as usize, 10),
        126 | 127 => return Ok(None),
        n => (n, 2),
    };
    if len > MAX_FRAME || b[1] & 0x80 == 0 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let end = off + 4 + len;
    if b.len() < end {
        return Ok(None);
    }
    let mask = &b[off..off + 4];
    let data = b[off + 4..end].iter().enumerate().map(|(i, v)| v ^ mask[i & 3]).collect();
    Ok(Some((Frame { fin: b[0] & 0x80 != 0, op: b[0] & 0x0f, data }, end)))
}
fn frame(op: u8, data: &[u8]) -> Vec<u8> {
    let mut f = Vec::with_capacity(data.len() + 10);
    f.push(0x80 | op);
    match data.len() {
        n @ 0..=125 => f.push(n as u8),
        n @ 126..=65535 => {
            f.push(126);
            f.extend((n as u16).to_be_bytes());
        }
        n => {
            f.push(127);
            f.extend((n as u64).to_be_bytes());
        }
    }
    f.extend(data);
    f
}

/// SHA-1 нужен только для рукопожатия WebSocket.
fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend((data.len() as u64 * 8).to_be_bytes());
    for block in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for (i, c) in block.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes(c.try_into().unwrap());
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, w) in w.iter().enumerate() {
            let (f, k) = match i / 20 {
                0 => ((b & c) | (!b & d), 0x5A827999),
                1 => (b ^ c ^ d, 0x6ED9EBA1),
                2 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let t = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*w);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, t);
        }
        for (h, v) in h.iter_mut().zip([a, b, c, d, e]) {
            *h = h.wrapping_add(v);
        }
    }
    let mut out = [0; 20];
    for (o, h) in out.chunks_exact_mut(4).zip(h) {
        o.copy_from_slice(&h.to_be_bytes());
    }
    out
}
fn base64(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            s.push(if i <= c.len() { A[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn handshake_from_rfc() {
        // пример из RFC 6455, раздел 1.3
        assert_eq!(base64(&sha1(format!("dGhlIHNhbXBsZSBub25jZQ=={GUID}").as_bytes())), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
        assert_eq!(base64(b"a"), "YQ==");
        assert_eq!(base64(b"ab"), "YWI=");
        assert_eq!(base64(&sha1(&[b'x'; 200])).len(), 28);
    }
    #[test]
    fn frames() {
        // «Hello» с маской из RFC 6455, раздел 5.7
        let raw = [0x81, 0x85, 0x37, 0xfa, 0x21, 0x3d, 0x7f, 0x9f, 0x4d, 0x51, 0x58];
        let (f, used) = parse_frame(&raw).unwrap().unwrap();
        assert_eq!((f.fin, f.op, &f.data[..], used), (true, 1, &b"Hello"[..], raw.len()));
        for n in 0..raw.len() {
            assert!(parse_frame(&raw[..n]).unwrap().is_none());
        }
        assert!(parse_frame(&[0x81, 0x05, 1, 2, 3, 4, 5]).is_err(), "без маски");
        assert!(parse_frame(&[0x81, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0]).is_err(), "огромная длина");
        assert_eq!(frame(1, &[7; 300])[..4], [0x81, 126, 1, 44]);
    }
    #[test]
    fn origin() {
        let rq = |o: &str| Request { path: "/ws".into(), rest: vec![], headers: vec![("host".into(), "192.168.1.5:8090".into()), ("origin".into(), o.into())] };
        assert!(same_origin(&rq("http://192.168.1.5:8090")) && same_origin(&rq("")));
        assert!(!same_origin(&rq("http://evil.example")) && !same_origin(&rq("null")));
    }
}
