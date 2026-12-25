//! «Особняк 5×5»: сервер одним файлом. Раздаёт клиент (он встроен в программу) и ведёт матч.
//!
//! osobnyak [порт] [--local] [--no-open] [--dev] [--www ПАПКА]
mod bots;
mod game;
mod lan;
mod net;
mod rng;

use game::Game;
use net::{Event, Files};
use osobnyak_core::json::quote;
use osobnyak_core::map::mansion;
use osobnyak_core::mapgeom::{bake_colors, build_geometry, write_bake, CELL};
use osobnyak_core::movement::DT;
use osobnyak_core::world::World;
use std::collections::HashMap;
use std::io::Write;
use std::net::TcpListener;
use std::sync::mpsc::{channel, sync_channel, SyncSender};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const DEFAULT_PORT: u16 = 8090;
const HELP: &str = "Особняк 5×5 — сервер игры (Ilbirs Games)

  osobnyak [порт]     порт по умолчанию 8090; если занят, берётся следующий свободный
  --local             пускать только с этого компьютера
  --no-open           не открывать браузер
  --dev               команды для проверок (телепорт, неуязвимость)
  --www ПАПКА         брать страницу и клиент из папки, а не из программы";

/// Строка журнала со временем по Гринвичу: местный пояс std не знает.
/// Печатает отдельный поток. Щелчок мышью в окне консоли Windows останавливает вывод, и печать из потока игры
/// останавливала бы матч у всех. Если очередь полна, строка теряется: журнал не важнее игры.
pub fn log(s: &str) {
    static OUT: OnceLock<SyncSender<String>> = OnceLock::new();
    let t = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()) % 86400;
    let line = format!("{:02}:{:02}:{:02} {s}", t / 3600, t / 60 % 60, t % 60);
    let out = OUT.get_or_init(|| {
        let (tx, rx) = sync_channel::<String>(256);
        std::thread::spawn(move || rx.into_iter().for_each(|l| drop(writeln!(std::io::stdout(), "{l}"))));
        tx
    });
    let _ = out.try_send(line);
}

struct Args {
    port: Option<u16>,
    local: bool,
    open: bool,
    dev: bool,
    www: Option<std::path::PathBuf>,
}
fn args() -> Result<Args, String> {
    let mut a = Args { port: None, local: false, open: true, dev: false, www: None };
    let mut it = std::env::args().skip(1);
    while let Some(s) = it.next() {
        match s.as_str() {
            "--local" => a.local = true,
            "--no-open" => a.open = false,
            "--dev" => a.dev = true,
            "--www" => a.www = Some(it.next().ok_or("после --www нужна папка")?.into()),
            "--help" | "-h" => {
                println!("{HELP}");
                std::process::exit(0);
            }
            _ => a.port = Some(s.trim_start_matches("--port=").parse().map_err(|_| format!("не понимаю «{s}»\n\n{HELP}"))?),
        }
    }
    Ok(a)
}

/// Порт указан явно — берём только его. Иначе пробуем десять подряд.
fn listen(a: &Args) -> Result<TcpListener, String> {
    let host = if a.local { "127.0.0.1" } else { "0.0.0.0" };
    let ports = match a.port {
        Some(p) => p..=p,
        None => DEFAULT_PORT..=DEFAULT_PORT + 9,
    };
    let mut err = String::new();
    for p in ports {
        match TcpListener::bind((host, p)) {
            Ok(l) => return Ok(l),
            Err(e) => err = format!("порт {p} не открылся: {e}"),
        }
    }
    Err(err)
}

fn bake() -> Vec<u8> {
    let t0 = Instant::now();
    let map = mansion();
    let w = World::new(&map.boxes);
    let g = build_geometry(&map, &w, CELL);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(16);
    let out = write_bake(&map, &g, &bake_colors(&map, &w, &g, threads));
    log(&format!("свет запечён: {} вершин за {} мс", g.verts, t0.elapsed().as_millis()));
    out
}

fn main() {
    let r = args().and_then(run);
    if let Err(e) = r {
        eprintln!("{e}");
        if cfg!(windows) {
            // окно, открытое двойным щелчком, иначе закроется раньше, чем успеют прочитать
            eprintln!("\nНажмите Enter, чтобы закрыть.");
            let _ = std::io::stdin().read_line(&mut String::new());
        }
        std::process::exit(1);
    }
}

fn run(a: Args) -> Result<(), String> {
    let listener = listen(&a)?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    // адрес меняется вместе с сетью (другой Wi-Fi, вставили кабель), поэтому каждый раз спрашиваем заново
    let local = a.local;
    let urls = move || -> Vec<(String, bool)> {
        let list = if local { vec![] } else { lan::addresses() };
        list.iter().map(|(ip, vpn)| (format!("http://{ip}:{port}"), *vpn)).collect()
    };
    let info = move || format!("{{\"urls\":[{}]}}", urls().iter().filter(|u| !u.1).map(|u| quote(&u.0)).collect::<Vec<_>>().join(","));

    macro_rules! web {
        ($($f:literal),*) => { vec![$((concat!("/", $f), net::mime($f), Arc::from(&include_bytes!(concat!("../../web/", $f))[..]))),*] };
    }
    let mut embedded = web!["index.html", "style.css", "boot.js", "game.wasm", "actors.glb"];
    embedded.push(("/bake.bin", "application/octet-stream", bake().into()));
    let files = Arc::new(Files { embedded, www: a.www.clone(), info: Box::new(info) });
    let mut game = Game::new(rng::Rng::from_os(), a.dev, false);
    let (tx, rx) = channel();
    std::thread::spawn(move || net::serve(listener, files, tx));

    println!("──────────────────────────────────────────────");
    println!(" Особняк 5×5 — сервер запущен (Ilbirs Games)");
    println!(" На этом компьютере:  http://localhost:{port}");
    let show = |list: &[(String, bool)]| {
        for (u, vpn) in list {
            println!(" Другим в сети:       {u}{}", if *vpn { "  (VPN, соседям обычно не виден)" } else { "" });
        }
    };
    let mut shown = urls();
    show(&shown);
    println!(" Остановить: Ctrl+C");
    println!("──────────────────────────────────────────────");
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(5));
        let now = urls();
        if now != shown {
            println!(" Адрес в сети изменился:");
            show(&now);
            shown = now;
        }
    });
    if a.open {
        lan::open_browser(&format!("http://localhost:{port}"));
    }

    // Соединение без игрока ждёт сообщения join; после него номер соединения ведёт к номеру игрока.
    let mut waiting = HashMap::new();
    let mut joined: HashMap<u64, i32> = HashMap::new();
    let (mut last, mut acc) = (Instant::now(), 0.0);
    loop {
        for e in rx.try_iter() {
            match e {
                Event::Open(c, out) => {
                    waiting.insert(c, out);
                }
                Event::Msg(c, m) => {
                    if let Some(&id) = joined.get(&c) {
                        game.on_message(id, &m);
                    } else if m.get("t").str() == "join" {
                        if let Some(out) = waiting.remove(&c) {
                            let full = game.is_full();
                            if full {
                                out.text("{\"t\":\"full\"}");
                            } else if let Some(id) = game.join(out, m.get("name").str(), m.get("team").opt_num().map_or(-1, |t| t as i32)) {
                                joined.insert(c, id);
                            }
                        }
                    }
                }
                Event::Close(c) => {
                    waiting.remove(&c);
                    if let Some(id) = joined.remove(&c) {
                        game.leave(id);
                    }
                }
            }
        }
        let now = Instant::now();
        acc += (now - last).as_secs_f64();
        last = now;
        let mut n = 0;
        while acc >= DT && n < 10 {
            game.tick();
            acc -= DT;
            n += 1;
        }
        if n == 10 {
            // компьютер спал или завис: не догоняем пропущенное
            acc = 0.0;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}
