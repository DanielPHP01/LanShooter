//! Адреса этого компьютера в локальной сети и запуск браузера.
use std::net::{IpAddr, Ipv4Addr, UdpSocket};

/// Адреса, по которым могут зайти друзья: сначала тот, через который компьютер выходит в сеть.
/// VPN и точка-точка идут в конец и помечаются: по ним соседи обычно не достучатся.
pub fn addresses() -> Vec<(Ipv4Addr, bool)> {
    let main = main_address();
    let mut list = interfaces();
    if let Some(m) = main {
        if !list.iter().any(|a| a.0 == m) {
            list.push((m, false));
        }
    }
    list.retain(|(a, _)| !a.is_loopback() && !a.is_link_local() && !a.is_unspecified());
    list.sort_by_key(|&(a, vpn)| (vpn, Some(a) != main, a.octets()[0] != 192));
    list.dedup_by_key(|a| a.0);
    list
}

/// Адрес, с которого система пошла бы наружу. connect у UDP ничего не отправляет, только выбирает маршрут.
fn main_address() -> Option<Ipv4Addr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    match s.local_addr().ok()?.ip() {
        IpAddr::V4(a) => Some(a),
        _ => None,
    }
}

#[cfg(unix)]
fn interfaces() -> Vec<(Ipv4Addr, bool)> {
    use std::ffi::{c_char, c_int, c_uint, c_void};
    // Начало структуры одинаково в macOS и Linux; дальше addr ничего не читаем.
    #[repr(C)]
    struct IfAddrs {
        next: *mut IfAddrs,
        name: *mut c_char,
        flags: c_uint,
        addr: *mut u8,
    }
    extern "C" {
        fn getifaddrs(out: *mut *mut IfAddrs) -> c_int;
        fn freeifaddrs(p: *mut c_void);
    }
    const IFF_UP: c_uint = 1;
    const IFF_POINTOPOINT: c_uint = 0x10;
    const AF_INET: u8 = 2;
    let mut out = Vec::new();
    let mut head: *mut IfAddrs = std::ptr::null_mut();
    // SAFETY: getifaddrs отдаёт связный список до freeifaddrs; addr проверяем на null и на семейство,
    // у sockaddr_in четыре байта адреса лежат по смещению 4.
    unsafe {
        if getifaddrs(&mut head) != 0 {
            return out;
        }
        let mut p = head;
        while let Some(i) = p.as_ref() {
            if !i.addr.is_null() && i.flags & IFF_UP != 0 {
                // в macOS первый байт — длина, второй — семейство; в Linux семейство занимает оба
                let family = if cfg!(target_os = "linux") { *i.addr } else { *i.addr.add(1) };
                if family == AF_INET {
                    let a = std::slice::from_raw_parts(i.addr.add(4), 4);
                    out.push((Ipv4Addr::new(a[0], a[1], a[2], a[3]), i.flags & IFF_POINTOPOINT != 0));
                }
            }
            p = i.next;
        }
        freeifaddrs(head.cast());
    }
    out
}
#[cfg(not(unix))]
fn interfaces() -> Vec<(Ipv4Addr, bool)> {
    // Windows по своему имени отдаёт адреса всех сетевых карт
    use std::net::ToSocketAddrs;
    let host = std::env::var("COMPUTERNAME").unwrap_or_default();
    let found = (host.as_str(), 0).to_socket_addrs().map(|l| l.collect::<Vec<_>>()).unwrap_or_default();
    found.into_iter().filter_map(|a| if let IpAddr::V4(v) = a.ip() { Some((v, false)) } else { None }).collect()
}

pub fn open_browser(url: &str) {
    let (cmd, args): (&str, &[&str]) = if cfg!(windows) {
        ("cmd", &["/C", "start", ""])
    } else if cfg!(target_os = "macos") {
        ("open", &[])
    } else {
        ("xdg-open", &[])
    };
    let _ = std::process::Command::new(cmd).args(args).arg(url).spawn();
}
