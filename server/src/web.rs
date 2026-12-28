//! The web server: the two pages, and the API described in docs/api.md.
use std::borrow::Cow;
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, TcpListener, TcpStream};
use std::os::windows::io::FromRawSocket;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Networking::WinSock::{
    bind, closesocket, listen, setsockopt, WSAGetLastError, WSASocketW, AF_INET, IPPROTO_TCP, SOCKADDR, SOCKADDR_IN,
    SOCK_STREAM, SOL_SOCKET, SO_EXCLUSIVEADDRUSE, WSA_FLAG_NO_HANDLE_INHERIT, WSA_FLAG_OVERLAPPED,
};

use crate::{api, config, name};

const MAX_HEAD: usize = 16 * 1024;
const MAX_BODY: usize = 200_000;
/// A phone that walks out of Wi-Fi range should not hold a thread for long.
const PATIENCE: Duration = Duration::from_secs(5);
const WHOLE_REQUEST: Duration = Duration::from_secs(15);
const MAX_GUESTS: usize = 64;

pub struct Request {
    pub method: String,
    pub path: String,
    /// After the "?".
    pub query: String,
    /// None when the caller did not send the header at all.
    pub key: Option<String>,
    pub host: String,
    pub body: Vec<u8>,
    /// Sent from this PC.
    pub local: bool,
}

pub struct Reply {
    pub code: u16,
    pub kind: &'static str,
    pub body: Cow<'static, [u8]>,
}

impl Reply {
    fn page(kind: &'static str, body: &'static [u8]) -> Reply {
        Reply { code: 200, kind, body: body.into() }
    }

    pub fn json(value: &serde_json::Value) -> Reply {
        Reply { code: 200, kind: "application/json; charset=utf-8", body: value.to_string().into_bytes().into() }
    }

    pub fn text(code: u16, text: &'static str) -> Reply {
        Reply { code, kind: "text/plain; charset=utf-8", body: text.as_bytes().into() }
    }
}

/// Opens a port that no other program can share. `local`: only for this PC.
pub fn open(port: u16, local: bool) -> io::Result<TcpListener> {
    TcpListener::bind("127.0.0.1:0")?; // has Windows' networking set up for this program
    unsafe {
        // Not for programs this one starts: the port would stay taken for as long as they run.
        let flags = WSA_FLAG_OVERLAPPED | WSA_FLAG_NO_HANDLE_INHERIT;
        let raw = WSASocketW(i32::from(AF_INET.0), SOCK_STREAM.0, IPPROTO_TCP.0, None, 0, flags).map_err(io::Error::other)?;
        let mut here = SOCKADDR_IN { sin_family: AF_INET, sin_port: port.to_be(), ..Default::default() };
        if local {
            here.sin_addr.S_un.S_addr = u32::from(Ipv4Addr::LOCALHOST).to_be();
        }
        let good = setsockopt(raw, SOL_SOCKET, SO_EXCLUSIVEADDRUSE, Some(&1i32.to_ne_bytes())) == 0
            && bind(raw, (&raw const here).cast::<SOCKADDR>(), size_of::<SOCKADDR_IN>() as i32) == 0
            && listen(raw, 64) == 0;
        if !good {
            let problem = io::Error::from_raw_os_error(WSAGetLastError().0);
            closesocket(raw);
            return Err(problem);
        }
        Ok(TcpListener::from_raw_socket(raw.0 as _))
    }
}

/// The same, but gives a program that is just closing a moment to let go of the port.
pub fn open_soon(port: u16, time: Duration) -> io::Result<TcpListener> {
    let start = Instant::now();
    loop {
        match open(port, false) {
            Err(_) if start.elapsed() < time => thread::sleep(Duration::from_millis(100)),
            done => return done,
        }
    }
}

/// Answers on this port from now on, each caller on a thread of its own.
pub fn serve(listener: TcpListener) {
    static GUESTS: AtomicUsize = AtomicUsize::new(0);
    struct Guest;
    impl Drop for Guest {
        fn drop(&mut self) {
            GUESTS.fetch_sub(1, Ordering::Relaxed);
        }
    }
    thread::spawn(move || loop {
        match listener.accept() {
            Ok((stream, from)) => {
                let guest = Guest;
                if GUESTS.fetch_add(1, Ordering::Relaxed) >= MAX_GUESTS {
                    continue;
                }
                let _ = thread::Builder::new().spawn(move || {
                    let _guest = guest;
                    let _ = handle(stream, from.ip().is_loopback());
                });
            }
            // A caller that hung up, or the network coming back after sleep.
            Err(_) => thread::sleep(Duration::from_millis(200)),
        }
    });
}

fn handle(mut stream: TcpStream, local: bool) -> io::Result<()> {
    stream.set_read_timeout(Some(PATIENCE))?;
    stream.set_write_timeout(Some(PATIENCE))?;
    let (reply, unread) = match read(&mut stream, local) {
        Ok(request) => (route(&request, &config::get().key), false),
        Err(Refusal::Say(reply)) => (reply, true),
        Err(Refusal::HangUp) => return Ok(()),
    };
    write(&mut stream, &reply)?;
    stream.shutdown(Shutdown::Write)?;
    if unread {
        // Closing with something unread would throw the reply away before the caller sees it.
        let start = Instant::now();
        let mut rest = [0u8; 8192];
        while start.elapsed() < PATIENCE && matches!(stream.read(&mut rest), Ok(n) if n > 0) {}
    }
    Ok(())
}

enum Refusal {
    Say(Reply),
    HangUp,
}

impl From<io::Error> for Refusal {
    fn from(_: io::Error) -> Self {
        Refusal::HangUp
    }
}

fn read(stream: &mut impl Read, local: bool) -> Result<Request, Refusal> {
    let refuse = |code, text| Err(Refusal::Say(Reply::text(code, text)));
    let start = Instant::now();
    let mut data = Vec::new();
    let mut more = |data: &mut Vec<u8>| -> Result<(), Refusal> {
        let mut part = [0u8; 4096];
        match stream.read(&mut part)? {
            n if n > 0 && start.elapsed() < WHOLE_REQUEST => data.extend(&part[..n]),
            _ => return Err(Refusal::HangUp),
        }
        Ok(())
    };
    let end = loop {
        if let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            break end;
        }
        if data.len() > MAX_HEAD {
            return refuse(431, "Too large");
        }
        more(&mut data)?;
    };
    let head = String::from_utf8_lossy(&data[..end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or_default().split(' ');
    let (Some(method), Some(target)) = (first.next(), first.next()) else { return refuse(400, "Not understood") };
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut request = Request {
        method: method.into(),
        path: path.into(),
        query: query.into(),
        key: None,
        host: String::new(),
        body: Vec::new(),
        local,
    };
    let mut length = 0;
    let mut hosts = 0;
    for line in lines {
        let Some((header, value)) = line.split_once(':') else { continue };
        let value = value.trim();
        match header.trim().to_ascii_lowercase().as_str() {
            "content-length" => match value.parse::<usize>() {
                Ok(n) if n <= MAX_BODY => length = n,
                Ok(_) => return refuse(413, "Too large"),
                Err(_) => return refuse(400, "Not understood"),
            },
            "transfer-encoding" => return refuse(411, "Say how long it is"),
            "x-key" => request.key = Some(value.into()),
            "host" => {
                hosts += 1;
                request.host = value.into();
            }
            _ => {}
        }
    }
    if hosts != 1 {
        return refuse(400, "Not understood");
    }
    // Known before the body arrives, so nobody has to send one for nothing.
    if !host_is_ours(&request.host) {
        return refuse(403, "Open this page by its own address");
    }
    data.drain(..end + 4);
    while data.len() < length {
        more(&mut data)?;
    }
    data.truncate(length);
    request.body = data;
    Ok(request)
}

/// Another website can point its own name at this PC and have its visitors' browsers call here. Those calls carry that
/// website's name, so only addresses in numbers and our own name are let in.
fn host_is_ours(host: &str) -> bool {
    let bare = if let Some(rest) = host.strip_prefix('[') {
        let Some((inside, _)) = rest.split_once(']') else { return false };
        return inside.parse::<Ipv6Addr>().is_ok();
    } else {
        host.split_once(':').map_or(host, |(name, _port)| name)
    };
    let bare = bare.strip_suffix('.').unwrap_or(bare);
    bare.parse::<IpAddr>().is_ok()
        || bare.eq_ignore_ascii_case("localhost")
        || bare.eq_ignore_ascii_case(&name::host())
}

/// Takes the same time wherever the first difference is.
fn key_is_right(given: &str, real: &str) -> bool {
    given.len() == real.len()
        && !real.is_empty()
        && given.bytes().zip(real.bytes()).fold(0, |different, (a, b)| different | (a ^ b)) == 0
}

const HTML: &str = "text/html; charset=utf-8";

fn route(request: &Request, key: &str) -> Reply {
    let get = request.method == "GET";
    match (get, request.path.as_str()) {
        (true, "/") => return Reply::page(HTML, include_bytes!("../assets/panel.html")),
        (true, "/setup") if request.local => return Reply::page(HTML, include_bytes!("../assets/setup.html")),
        (true, "/outfit.woff2") => return Reply::page("font/woff2", include_bytes!("../assets/outfit.woff2")),
        (true, "/home-icon.png") => return Reply::page("image/png", include_bytes!("../assets/home-icon.png")),
        (true, "/icon.ico") => return Reply::page("image/x-icon", include_bytes!("../assets/icon.ico")),
        _ => {}
    }
    let Some(call) = request.path.strip_prefix("/api/") else { return Reply::text(404, "Not found") };
    // The dashboard is open to the whole network, but not to other websites open in somebody's browser there. Those can
    // send requests here, only not with this header: the browser asks first whether it may, and nothing here says yes.
    let Some(given) = &request.key else { return Reply::text(401, "Missing header") };
    if call == "setup" || call.starts_with("setup/") {
        // Choosing which programs a phone may start is only possible from this PC, with the key.
        if !request.local {
            return Reply::text(404, "Not found");
        }
        if !key_is_right(given, key) {
            return Reply::text(401, "Wrong key");
        }
    }
    api::call(call, request).unwrap_or(Reply::text(404, "Not found"))
}

fn write(stream: &mut impl Write, reply: &Reply) -> io::Result<()> {
    let word = if reply.code == 200 { "OK" } else { "Error" };
    let head = format!(
        "HTTP/1.1 {} {word}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\
         X-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\n\
         Connection: close\r\n\r\n",
        reply.code,
        reply.kind,
        reply.body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(&reply.body)?;
    stream.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(raw: &[u8]) -> u16 {
        match read(&mut &raw[..], true) {
            Ok(_) => 200,
            Err(Refusal::Say(reply)) => reply.code,
            Err(Refusal::HangUp) => 0,
        }
    }

    #[test]
    fn reads_requests() {
        let raw = b"POST /api/do?x=1 HTTP/1.1\r\nHost: 192.168.1.20:8765\r\nx-KEY:  abc \r\nContent-Length: 4\r\n\r\nbodyand more";
        let request = read(&mut &raw[..], false).ok().unwrap();
        assert_eq!((request.method.as_str(), request.path.as_str(), request.query.as_str()), ("POST", "/api/do", "x=1"));
        assert_eq!((request.key.as_deref(), request.body.as_slice(), request.local), (Some("abc"), &b"body"[..], false));
    }

    #[test]
    fn refuses_bad_requests() {
        assert_eq!(code(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n"), 200);
        assert_eq!(code(b"GET / HTTP/1.1\r\n\r\n"), 400);
        assert_eq!(code(b"GET / HTTP/1.1\r\nHost: localhost\r\nHost: evil.example\r\n\r\n"), 400);
        assert_eq!(code(b"nonsense\r\n\r\n"), 400);
        assert_eq!(code(b"GET / HTTP/1.1\r\nHost: evil.example\r\n\r\n"), 403);
        assert_eq!(code(b"POST / HTTP/1.1\r\nHost: localhost\r\nContent-Length: 200001\r\n\r\n"), 413);
        assert_eq!(code(b"POST / HTTP/1.1\r\nHost: localhost\r\nContent-Length: -1\r\n\r\n"), 400);
        assert_eq!(code(b"POST / HTTP/1.1\r\nHost: localhost\r\nTransfer-Encoding: chunked\r\n\r\n"), 411);
        assert_eq!(code(b"GET / HTTP/1.1\r\nHost: loc"), 0);
        assert_eq!(code(b"POST / HTTP/1.1\r\nHost: localhost\r\nContent-Length: 9\r\n\r\nshort"), 0);
        assert_eq!(code(&[b'a'; 30_000]), 431);
    }

    #[test]
    fn knows_its_own_names() {
        for good in ["192.168.1.20", "127.0.0.1:8765", "[::1]:80", "localhost:80", "Panel.local", "panel.local.:8765"] {
            assert!(host_is_ours(good), "{good}");
        }
        for bad in ["", "evil.example", "panel.local.evil.example", "192.168.1.20.evil.example", "[evil]", "[::1"] {
            assert!(!host_is_ours(bad), "{bad}");
        }
    }

    #[test]
    fn keeps_setup_to_this_pc_and_other_websites_out() {
        let send = |method: &str, path: &str, key: Option<&str>, local| {
            let request = Request {
                method: method.into(),
                path: path.into(),
                query: String::new(),
                key: key.map(str::to_string),
                host: "192.168.1.20".into(),
                body: Vec::new(),
                local,
            };
            route(&request, "secret").code
        };
        let ask = |path: &str, key: &str, local| send("GET", path, Some(key), local);
        assert_eq!((ask("/", "", false), ask("/icon.ico", "", false)), (200, 200));
        assert_eq!((ask("/setup", "", true), ask("/setup", "", false)), (200, 404));
        // No key, an old one from when it was needed, or anything else: only the header has to be there.
        assert_eq!((ask("/api/nothing", "", false), ask("/api/nothing", "wrong", false)), (404, 404));
        assert_eq!((ask("/api/setup", "wrong", true), ask("/api/setup", "", true)), (401, 401));
        for (method, path) in [("GET", "/api/state"), ("POST", "/api/do"), ("OPTIONS", "/api/do"), ("GET", "/api/icon"), ("GET", "/api/setup")] {
            assert_eq!((send(method, path, None, false), send(method, path, None, true)), (401, 401), "{method} {path}");
        }
        for path in ["/api/setup", "/api/setup/found", "/api/setup/permission", "/api/nothing", "/nothing"] {
            assert_eq!(ask(path, "secret", false), 404, "{path}");
        }
    }

    #[test]
    fn does_not_share_its_port() {
        let first = open(0, true).unwrap();
        let port = first.local_addr().unwrap().port();
        assert!(open(port, true).is_err());
        drop(first);
        assert!(open(port, true).is_ok());
    }

    /// An update starts a program while the port is open. If that program got the port too, the new version could not.
    #[test]
    fn keeps_its_port_from_programs_it_starts() {
        let door = open(0, true).unwrap();
        let port = door.local_addr().unwrap().port();
        let mut other = std::process::Command::new("ping").args(["-n", "20", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        drop(door);
        let again = open(port, true);
        let _ = other.kill();
        let _ = other.wait();
        assert!(again.is_ok(), "{again:?}");
    }

    #[test]
    fn compares_keys() {
        assert!(key_is_right("abc", "abc"));
        assert!(!key_is_right("abd", "abc") && !key_is_right("ab", "abc") && !key_is_right("", ""));
    }
}
