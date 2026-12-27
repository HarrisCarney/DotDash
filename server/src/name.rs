//! Answers "who is panel.local?" on the home network (multicast DNS), so the dashboard has an address people can type.
//! With several PCs on one network, the next one is panel2.local, and stays that there even while the first one is off.
use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::os::windows::io::{AsRawSocket, FromRawSocket};
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use std::{io, thread};

use windows::Win32::NetworkManagement::IpHelper::{
    GetAdaptersAddresses, GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER,
    GAA_FLAG_SKIP_MULTICAST, IF_TYPE_SOFTWARE_LOOPBACK, IF_TYPE_TUNNEL, IP_ADAPTER_ADDRESSES_LH, IP_ADAPTER_NO_MULTICAST,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::{
    bind, closesocket, setsockopt, socket, WSAGetLastError, AF_INET, INVALID_SOCKET, IPPROTO_IP, IPPROTO_UDP,
    IP_ADD_MEMBERSHIP, IP_MULTICAST_IF, IP_MULTICAST_TTL, IP_MREQ, SOCKADDR, SOCKADDR_IN, SOCKET, SOCKET_ADDRESS,
    SOCK_DGRAM, SOL_SOCKET, SO_REUSEADDR,
};

use crate::{config, tray, win};

const GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
const PORT: u16 = 5353;
const A: u16 = 1;
const NSEC: u16 = 47;
const ANY: u16 = 255;

const GROUP_PORT: SocketAddrV4 = SocketAddrV4::new(GROUP, PORT);
/// More PCs than this on one network share the last name.
const MOST: u16 = 20;

static TESTING: AtomicBool = AtomicBool::new(false);
static ANSWERING: AtomicUsize = AtomicUsize::new(0);
/// Which of the PCs on this network this one is.
static NUMBER: AtomicU16 = AtomicU16::new(1);
/// Another PC says it has our name.
static CLASH: AtomicBool = AtomicBool::new(false);
/// Every address this PC has had since the start. A PC on both cable and Wi-Fi hears itself.
static OURS: Mutex<Option<HashSet<Ipv4Addr>>> = Mutex::new(None);

fn ours() -> MutexGuard<'static, Option<HashSet<Ipv4Addr>>> {
    OURS.lock().unwrap_or_else(|broken| broken.into_inner())
}

fn is_ours(who: Ipv4Addr) -> bool {
    ours().as_ref().is_some_and(|all| all.contains(&who))
}

/// The name this program goes by: panel.local, or panel2.local when another PC on the network has that already.
pub fn host() -> String {
    numbered(NUMBER.load(Ordering::Relaxed))
}

/// Test copies use another name, so that they don't answer for the real one.
fn numbered(number: u16) -> String {
    let name = if TESTING.load(Ordering::Relaxed) { "dotdash-test" } else { "panel" };
    if number <= 1 { format!("{name}.local") } else { format!("{name}{number}.local") }
}

pub fn use_test_name() {
    TESTING.store(true, Ordering::Relaxed);
}

/// True once at least one network is being answered on.
pub fn running() -> bool {
    ANSWERING.load(Ordering::Relaxed) > 0
}

pub fn start() {
    thread::spawn(watch);
}

/// This PC's address on one network.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Network {
    me: Ipv4Addr,
    /// How many bits of the address all devices on it share.
    prefix: u8,
}

impl Network {
    fn contains(&self, who: Ipv4Addr) -> bool {
        let mask = u32::MAX.checked_shl(32 - u32::from(self.prefix.min(32))).unwrap_or(0);
        (u32::from(who) ^ u32::from(self.me)) & mask == 0
    }
}

/// Networks come and go (sleep, Wi-Fi changes, VPNs), so look again every few seconds.
fn watch() {
    let mut open: HashMap<Network, (Arc<UdpSocket>, Arc<AtomicBool>)> = HashMap::new();
    let mut home = None;
    loop {
        let now = networks();
        ours().get_or_insert_default().extend(now.iter().map(|network| network.me));
        open.retain(|network, (_, alive)| {
            if !now.contains(network) {
                alive.store(false, Ordering::Relaxed);
            }
            alive.load(Ordering::Relaxed)
        });
        // Without internet for a moment, it is still the same home.
        let place = win::network_id().or(home.clone());
        let moved = place != home;
        if CLASH.swap(false, Ordering::Relaxed) || moved || now.iter().any(|network| !open.contains_key(network)) {
            home = place;
            let before = host();
            settle(&now, home.as_deref(), moved);
            if host() != before {
                for (network, (socket, _)) in &open {
                    let _ = socket.send_to(&goodbye(&before, network.me), GROUP_PORT);
                    let _ = socket.send_to(&answer(0, None, &host(), network.me, true, false), GROUP_PORT);
                }
                tray::renamed();
            }
        }
        for network in now {
            if open.contains_key(&network) {
                continue;
            }
            let Ok(socket) = join(Ipv4Addr::UNSPECIFIED, network.me).map(Arc::new) else { continue };
            // Tells everyone straight away, replacing an old address.
            let _ = socket.send_to(&answer(0, None, &host(), network.me, true, false), GROUP_PORT);
            let alive = Arc::new(AtomicBool::new(true));
            open.insert(network, (socket.clone(), alive.clone()));
            thread::spawn(move || {
                ANSWERING.fetch_add(1, Ordering::Relaxed);
                listen(&socket, network, &alive);
                ANSWERING.fetch_sub(1, Ordering::Relaxed);
                alive.store(false, Ordering::Relaxed); // `watch` opens it again
            });
        }
        thread::sleep(Duration::from_secs(5));
    }
}

/// Picks the first name that no other PC has, from the one this PC had in this home before. `moved`: just arrived there.
fn settle(networks: &[Network], home: Option<&str>, moved: bool) {
    let known = home.and_then(|home| config::get().numbers.get(home).copied()).unwrap_or(1);
    let first = if moved { known } else { NUMBER.load(Ordering::Relaxed) };
    let number = first_free(first, |name| networks.iter().any(|network| taken(name, network.me, GROUP_PORT)));
    NUMBER.store(number, Ordering::Relaxed);
    if let Some(home) = home.filter(|_| number != known) {
        // If this can't be saved, it still works for as long as the other PC is on first.
        let _ = config::change(|c| {
            c.numbers.insert(home.into(), number);
        });
    }
}

fn first_free(first: u16, taken: impl Fn(&str) -> bool) -> u16 {
    (first.clamp(1, MOST)..MOST).find(|number| !taken(&numbered(*number))).unwrap_or(MOST)
}

/// Whether another device has this name. `to`: whom to ask, which is everyone except in a test.
fn taken(name: &str, me: Ipv4Addr, to: SocketAddrV4) -> bool {
    let ask = || -> io::Result<bool> {
        // From a port of its own, so the answer comes straight back instead of to everyone.
        let socket = UdpSocket::bind((me, 0))?;
        socket.set_multicast_ttl_v4(255)?;
        let raw = SOCKET(socket.as_raw_socket() as usize);
        if unsafe { setsockopt(raw, IPPROTO_IP.0, IP_MULTICAST_IF, Some(&me.octets())) } != 0 {
            return Err(io::Error::last_os_error());
        }
        let mut packet = [0u8; 9000];
        // Wi-Fi loses some of what is sent to everyone, so ask more than once.
        for _ in 0..3 {
            socket.send_to(&question(name), to)?;
            let asked = Instant::now();
            while let Some(left) = Duration::from_millis(250).checked_sub(asked.elapsed()).filter(|left| !left.is_zero()) {
                socket.set_read_timeout(Some(left))?;
                let Ok((length, _)) = socket.recv_from(&mut packet) else { continue };
                if claims(&packet[..length], name).into_iter().any(|who| !is_ours(who)) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    };
    ask().unwrap_or(false)
}

/// Only networks with a router: VPNs and virtual machines would hand out addresses the iPad cannot reach.
fn networks() -> Vec<Network> {
    let mut found = Vec::new();
    let flags =
        GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size = 32 * 1024u32;
    for _ in 0..4 {
        // u64s, because the list has to be aligned.
        let mut buffer = vec![0u64; size.div_ceil(8) as usize];
        let list = buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        match unsafe { GetAdaptersAddresses(u32::from(AF_INET.0), flags, None, Some(list), &mut size) } {
            0 => {}
            111 => continue, // ERROR_BUFFER_OVERFLOW: `size` now says how much it takes
            _ => return found,
        }
        let mut next = list.cast_const();
        while let Some(card) = unsafe { next.as_ref() } {
            next = card.Next;
            let multicast = unsafe { card.Anonymous2.Flags } & IP_ADAPTER_NO_MULTICAST == 0;
            let real = card.IfType != IF_TYPE_SOFTWARE_LOOPBACK && card.IfType != IF_TYPE_TUNNEL;
            if card.OperStatus != IfOperStatusUp || !multicast || !real {
                continue;
            }
            let mut router = false;
            let mut gateway = card.FirstGatewayAddress;
            while let Some(entry) = unsafe { gateway.as_ref() } {
                router |= address(&entry.Address).is_some_and(|a| !a.is_unspecified());
                gateway = entry.Next;
            }
            let mut unicast = card.FirstUnicastAddress;
            while let Some(entry) = unsafe { unicast.as_ref() } {
                if let (true, Some(me)) = (router, address(&entry.Address)) {
                    found.push(Network { me, prefix: entry.OnLinkPrefixLength });
                }
                unicast = entry.Next;
            }
        }
        return found;
    }
    found
}

fn address(from: &SOCKET_ADDRESS) -> Option<Ipv4Addr> {
    unsafe {
        let any = from.lpSockaddr.as_ref()?;
        (any.sa_family == AF_INET).then(|| {
            let v4 = from.lpSockaddr.cast::<SOCKADDR_IN>().read_unaligned();
            Ipv4Addr::from(u32::from_be(v4.sin_addr.S_un.S_addr))
        })
    }
}

/// A socket on the port all multicast DNS shares: browsers and Bonjour listen there too. `at`: the address to listen on.
fn join(at: Ipv4Addr, me: Ipv4Addr) -> io::Result<UdpSocket> {
    unsafe {
        let _ = UdpSocket::bind("127.0.0.1:0")?; // has Windows' networking set up for this program
        let raw = socket(i32::from(AF_INET.0), SOCK_DGRAM, IPPROTO_UDP.0).map_err(io::Error::other)?;
        if raw == INVALID_SOCKET {
            return Err(io::Error::from_raw_os_error(WSAGetLastError().0));
        }
        let set = |level: i32, option: i32, value: &[u8]| setsockopt(raw, level, option, Some(value)) == 0;
        let mut here = SOCKADDR_IN { sin_family: AF_INET, sin_port: PORT.to_be(), ..Default::default() };
        here.sin_addr.S_un.S_addr = u32::from(at).to_be();
        let mut member = IP_MREQ::default();
        member.imr_multiaddr.S_un.S_addr = u32::from(GROUP).to_be();
        member.imr_interface.S_un.S_addr = u32::from(me).to_be();
        let member = std::slice::from_raw_parts((&raw const member).cast::<u8>(), size_of::<IP_MREQ>());
        let good = set(SOL_SOCKET, SO_REUSEADDR, &1i32.to_ne_bytes())
            && bind(raw, (&raw const here).cast::<SOCKADDR>(), size_of::<SOCKADDR_IN>() as i32) == 0
            && set(IPPROTO_IP.0, IP_ADD_MEMBERSHIP, member)
            && set(IPPROTO_IP.0, IP_MULTICAST_IF, &me.octets())
            && set(IPPROTO_IP.0, IP_MULTICAST_TTL, &255i32.to_ne_bytes());
        if !good {
            let problem = io::Error::from_raw_os_error(WSAGetLastError().0);
            closesocket(raw);
            return Err(problem);
        }
        let socket = UdpSocket::from_raw_socket(raw.0 as _);
        socket.set_read_timeout(Some(Duration::from_secs(2)))?; // to notice when the network has gone
        Ok(socket)
    }
}

fn listen(socket: &UdpSocket, network: Network, alive: &AtomicBool) {
    let mut packet = [0u8; 9000];
    while alive.load(Ordering::Relaxed) {
        let (length, from) = match socket.recv_from(&mut packet) {
            Ok(got) => got,
            Err(e) => match (e.kind(), e.raw_os_error()) {
                (io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock, _) => continue,
                // Someone hung up, or sent more than fits. Neither is our problem.
                (_, Some(10054 | 10040 | 10052)) => continue,
                _ => return,
            },
        };
        let SocketAddr::V4(who) = from else { continue };
        // Every socket hears every network. Each one gets the address that works on it.
        if !network.contains(*who.ip()) {
            continue;
        }
        let (packet, host) = (&packet[..length], host());
        for (reply, to) in replies(packet, &host, who, network.me) {
            let _ = socket.send_to(&reply, to);
        }
        // Two PCs that started at the same moment, or whose networks were joined. The lower address keeps the name.
        if let Some(other) = claims(packet, &host).into_iter().find(|who| *who != network.me && !is_ours(*who)) {
            if other < network.me {
                CLASH.store(true, Ordering::Relaxed); // `watch` finds another name
            } else {
                let _ = socket.send_to(&answer(0, None, &host, network.me, true, false), GROUP_PORT);
            }
        }
    }
}

/// What to send back for a packet, and where to.
fn replies(packet: &[u8], host: &str, who: SocketAddrV4, me: Ipv4Addr) -> Vec<(Vec<u8>, SocketAddrV4)> {
    let Some(asked) = asks(packet, host) else { return Vec::new() };
    if who.port() != PORT {
        // A plain DNS client: reply to it alone, in ordinary DNS form.
        let id = u16::from_be_bytes([packet[0], packet[1]]);
        return vec![(answer(id, Some(&asked.question), host, me, asked.a, asked.other), who)];
    }
    let reply = answer(0, None, host, me, asked.a, asked.other);
    let mut all = vec![(reply.clone(), GROUP_PORT)];
    if asked.direct {
        all.insert(0, (reply, who));
    }
    all
}

#[derive(Debug, PartialEq, Eq)]
struct Asked {
    /// Wants the IPv4 address.
    a: bool,
    /// Wants something about the name that does not exist, such as an IPv6 address.
    other: bool,
    /// Asks for a reply to itself as well.
    direct: bool,
    question: Vec<u8>,
}

fn word(packet: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*packet.get(at)?, *packet.get(at + 1)?]))
}

/// The addresses that an answer packet gives for `host`. Names that are being given up don't count.
fn claims(packet: &[u8], host: &str) -> Vec<Ipv4Addr> {
    let mut found = Vec::new();
    let mut read = || -> Option<()> {
        if packet.get(2)? & 0x80 == 0 {
            return None; // questions from others
        }
        let mut at = 12;
        for _ in 0..word(packet, 4)? {
            at = read_name(packet, at)?.1 + 4;
        }
        for _ in 0..u32::from(word(packet, 6)?) + u32::from(word(packet, 8)?) + u32::from(word(packet, 10)?) {
            let (name, after) = read_name(packet, at)?;
            let (kind, class) = (word(packet, after)?, word(packet, after + 2)?);
            let stays = word(packet, after + 4)? != 0 || word(packet, after + 6)? != 0;
            let data = packet.get(after + 10..after + 10 + usize::from(word(packet, after + 8)?))?;
            at = after + 10 + data.len();
            if let (A, 1, true, Ok(who)) = (kind, class & 0x7FFF, stays && name.eq_ignore_ascii_case(host), <[u8; 4]>::try_from(data)) {
                found.push(Ipv4Addr::from(who));
            }
        }
        Some(())
    };
    let _ = read(); // what came before a broken part still counts
    found
}

/// Reads a DNS question packet. None when it is not about us.
fn asks(packet: &[u8], host: &str) -> Option<Asked> {
    let word = |at| word(packet, at);
    if packet.len() < 12 || packet[2] & 0x80 != 0 {
        return None; // answers from others
    }
    let mut asked = Asked { a: false, other: false, direct: false, question: Vec::new() };
    let mut at = 12;
    for _ in 0..word(4)? {
        let Some((name, after)) = read_name(packet, at) else { break };
        let (Some(kind), Some(class)) = (word(after), word(after + 2)) else { break };
        at = after + 4;
        if !name.eq_ignore_ascii_case(host) || !matches!(class & 0x7FFF, 1 | 255) {
            continue;
        }
        if kind == A || kind == ANY {
            asked.a = true;
        } else {
            asked.other = true;
        }
        asked.direct |= class & 0x8000 != 0;
        if asked.question.is_empty() {
            asked.question = write_name(host);
            asked.question.extend(kind.to_be_bytes());
            asked.question.extend([0, 1]);
        }
    }
    (asked.a || asked.other).then_some(asked)
}

/// A name in a DNS packet, and where the packet goes on after it.
fn read_name(packet: &[u8], start: usize) -> Option<(String, usize)> {
    let (mut at, mut after, mut jumps) = (start, None, 0);
    let mut name = String::new();
    loop {
        let length = usize::from(*packet.get(at)?);
        match length {
            0 => return Some((name, after.unwrap_or(at + 1))),
            // The rest was written before, somewhere else in the packet.
            0xC0.. => {
                jumps += 1;
                if jumps > 10 {
                    return None;
                }
                after = after.or(Some(at + 2));
                at = (length & 0x3F) << 8 | usize::from(*packet.get(at + 1)?);
            }
            64.. => return None,
            _ => {
                if !name.is_empty() {
                    name.push('.');
                }
                name.push_str(&String::from_utf8_lossy(packet.get(at + 1..at + 1 + length)?));
                at += length + 1;
            }
        }
    }
}

fn write_name(name: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for part in name.split('.') {
        out.push(part.len() as u8);
        out.extend(part.as_bytes());
    }
    out.push(0);
    out
}

/// Asks who has this name.
fn question(name: &str) -> Vec<u8> {
    [&[0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0], &write_name(name)[..], &[0, A as u8, 0, 1]].concat()
}

/// Gives up a name: an address that is valid for 0 seconds. It leaves out the mark (0x80) that would also remove
/// the address of the PC that has the name now.
fn goodbye(host: &str, me: Ipv4Addr) -> Vec<u8> {
    let valid = [0, A as u8, 0, 1, 0, 0, 0, 0, 0, 4];
    [&[0, 0, 0x84, 0, 0, 0, 0, 1, 0, 0, 0, 0], &write_name(host)[..], &valid, &me.octets()].concat()
}

/// Our IPv4 address, plus a note (NSEC) that there is no IPv6 one. Without the note, phones wait for it before loading.
fn answer(id: u16, question: Option<&[u8]>, host: &str, me: Ipv4Addr, a: bool, other: bool) -> Vec<u8> {
    let name = write_name(host);
    let legacy = question.is_some();
    let class: u16 = if legacy { 1 } else { 0x8001 };
    let seconds: u32 = if legacy { 10 } else { 120 };
    let mut out = Vec::new();
    for word in [id, 0x8400, legacy as u16, a as u16 + other as u16, 0, (a && !other) as u16] {
        out.extend(word.to_be_bytes());
    }
    out.extend(question.unwrap_or_default());
    let mut record = |kind: u16, data: &[u8]| {
        out.extend(&name);
        out.extend(kind.to_be_bytes());
        out.extend(class.to_be_bytes());
        out.extend(seconds.to_be_bytes());
        out.extend((data.len() as u16).to_be_bytes());
        out.extend(data);
    };
    if a {
        record(A, &me.octets());
    }
    record(NSEC, &[&name[..], &[0, 1, 0x40]].concat()); // only type 1 (A) exists
    out
}

/// This PC's address on the network it reaches the internet through.
pub fn lan_address() -> IpAddr {
    let ask = || -> io::Result<IpAddr> {
        let socket = UdpSocket::bind("0.0.0.0:0")?;
        socket.connect("192.0.2.1:9")?; // sends nothing; only asks Windows which network card it would use
        Ok(socket.local_addr()?.ip())
    };
    ask().unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOST: &str = "panel.local";

    fn asking(name: &str, kind: u16, class: u16) -> Vec<u8> {
        let mut packet = vec![0x12, 0x34, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        packet.extend(write_name(name));
        packet.extend(kind.to_be_bytes());
        packet.extend(class.to_be_bytes());
        packet
    }

    #[test]
    fn understands_questions() {
        let asked = asks(&asking("Panel.LOCAL", A, 1), HOST).unwrap();
        assert_eq!((asked.a, asked.other, asked.direct), (true, false, false));
        let asked = asks(&asking("panel.local", 28, 0x8001), HOST).unwrap();
        assert_eq!((asked.a, asked.other, asked.direct), (false, true, true));
        assert_eq!(asks(&asking("printer.local", A, 1), HOST), None);
        assert_eq!(asks(&asking("panel.local", A, 3), HOST), None);
        let mut reply = asking("panel.local", A, 1);
        reply[2] = 0x84;
        assert_eq!(asks(&reply, HOST), None);
        for end in 0..29 {
            assert_eq!(asks(&asking("panel.local", A, 1)[..end], HOST), None, "cut off after {end}");
        }
    }

    #[test]
    fn follows_shortened_names() {
        // "printer.local", then "panel" + a pointer to the "local" at 20.
        let mut packet = asking("printer.local", A, 1);
        packet[5] = 2;
        packet.extend(b"\x05panel\xC0\x14");
        packet.extend([0, 1, 0, 1]);
        assert!(asks(&packet, HOST).unwrap().a);
        // A pointer to itself must not hang.
        let mut circle = asking("x", A, 1);
        circle.splice(12.., [0xC0, 12, 0, 1, 0, 1]);
        assert_eq!(asks(&circle, HOST), None);
    }

    #[test]
    fn answers_like_the_first_version() {
        let me = Ipv4Addr::new(192, 168, 1, 20);
        let hex = |bytes: Vec<u8>| bytes.iter().map(|b| format!("{b:02X}")).collect::<String>();
        let plain = asking("panel.local", A, 1);
        // Made with LocalName.Answer in the C# version.
        assert_eq!(hex(answer(0, None, HOST, me, true, false)), "0000840000000001000000010570616E656C056C6F63616C0000018001000000780004C0A801140570616E656C056C6F63616C00002F80010000007800100570616E656C056C6F63616C00000140");
        assert_eq!(hex(answer(0, None, HOST, me, false, true)), "0000840000000001000000000570616E656C056C6F63616C00002F80010000007800100570616E656C056C6F63616C00000140");
        assert_eq!(hex(answer(0, None, HOST, me, true, true)), "0000840000000002000000000570616E656C056C6F63616C0000018001000000780004C0A801140570616E656C056C6F63616C00002F80010000007800100570616E656C056C6F63616C00000140");
        assert_eq!(hex(answer(0x1234, Some(&plain[12..]), HOST, me, true, false)), "1234840000010001000000010570616E656C056C6F63616C00000100010570616E656C056C6F63616C00000100010000000A0004C0A801140570616E656C056C6F63616C00002F00010000000A00100570616E656C056C6F63616C00000140");
    }

    #[test]
    fn replies_to_the_right_place() {
        let me = Ipv4Addr::new(192, 168, 1, 20);
        let phone = SocketAddrV4::new(Ipv4Addr::new(192, 168, 1, 30), PORT);
        let group = SocketAddrV4::new(GROUP, PORT);
        let to = |packet: &[u8], who| replies(packet, HOST, who, me).into_iter().map(|r| r.1).collect::<Vec<_>>();
        assert_eq!(to(&asking("panel.local", A, 1), phone), [group]);
        assert_eq!(to(&asking("panel.local", A, 0x8001), phone), [phone, group]);
        let plain = SocketAddrV4::new(*phone.ip(), 50000);
        assert_eq!(to(&asking("panel.local", A, 1), plain), [plain]);
        assert_eq!(to(b"\0\0\0", phone), []);
    }

    /// The whole way round, inside this PC only.
    #[test]
    fn answers_a_real_question() {
        let me = Ipv4Addr::LOCALHOST;
        let socket = join(me, me).unwrap();
        let alive = Arc::new(AtomicBool::new(true));
        let on = alive.clone();
        let listener = thread::spawn(move || listen(&socket, Network { me, prefix: 8 }, &on));
        let phone = UdpSocket::bind("127.0.0.1:0").unwrap();
        phone.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        phone.send_to(b"rubbish", (me, PORT)).unwrap();
        phone.send_to(&asking("panel.local", A, 1), (me, PORT)).unwrap();
        let mut packet = [0u8; 500];
        let (length, _) = phone.recv_from(&mut packet).unwrap();
        let plain = asking("panel.local", A, 1);
        assert_eq!(packet[..length], answer(0x1234, Some(&plain[12..]), HOST, me, true, false));
        alive.store(false, Ordering::Relaxed);
        listener.join().unwrap();
    }

    #[test]
    fn hears_who_has_a_name() {
        let other = Ipv4Addr::new(192, 168, 1, 30);
        let plain = asking(HOST, A, 1);
        for packet in [
            answer(0, None, "Panel.Local", other, true, false),
            answer(0, None, HOST, other, true, true),
            answer(7, Some(&plain[12..]), HOST, other, true, false),
        ] {
            assert_eq!(claims(&packet, HOST), [other]);
            assert!(claims(&packet, "panel2.local").is_empty());
            for end in 0..packet.len() {
                let _ = claims(&packet[..end], HOST); // must not panic
            }
        }
        assert!(claims(&answer(0, None, HOST, other, false, true), HOST).is_empty(), "only says there is no IPv6 address");
        assert!(claims(&goodbye(HOST, other), HOST).is_empty());
        assert!(claims(&plain, HOST).is_empty());
        assert!(claims(b"\0\0\x84", HOST).is_empty());
        assert!(asks(&question(HOST), HOST).unwrap().a);
    }

    #[test]
    fn takes_the_next_free_name() {
        let with = |first, others: &[&str]| numbered(first_free(first, |name| others.contains(&name)));
        assert_eq!(with(1, &[]), "panel.local");
        assert_eq!(with(1, &["panel.local"]), "panel2.local");
        assert_eq!(with(1, &["panel.local", "panel2.local"]), "panel3.local");
        assert_eq!(with(2, &[]), "panel2.local", "the first PC is only off");
        assert_eq!((with(0, &[]), with(900, &[])), ("panel.local".into(), "panel20.local".into()));
        assert_eq!(first_free(1, |_| true), MOST);
    }

    /// Two PCs, both inside this one: the other is 127.0.0.2.
    #[test]
    fn asks_and_hears_another_pc() {
        let (me, other) = (Ipv4Addr::LOCALHOST, Ipv4Addr::new(127, 0, 0, 2));
        let socket = join(other, other).unwrap();
        let alive = Arc::new(AtomicBool::new(true));
        let on = alive.clone();
        let listener = thread::spawn(move || listen(&socket, Network { me: other, prefix: 8 }, &on));
        let to = SocketAddrV4::new(other, PORT);
        assert!(taken("panel.local", me, to));
        assert!(!taken("panel2.local", me, to));
        // It is told that somebody with a lower address has its name.
        let teller = UdpSocket::bind((me, 0)).unwrap();
        teller.send_to(&answer(0, None, HOST, me, true, false), to).unwrap();
        let start = Instant::now();
        while !CLASH.load(Ordering::Relaxed) {
            assert!(start.elapsed() < Duration::from_secs(3), "did not notice");
            thread::sleep(Duration::from_millis(10));
        }
        ours().get_or_insert_default().insert(other);
        assert!(!taken("panel.local", me, to), "that is this PC itself, by its other network card");
        alive.store(false, Ordering::Relaxed);
        listener.join().unwrap();
    }

    #[test]
    fn knows_its_own_network() {
        let home = Network { me: Ipv4Addr::new(192, 168, 1, 20), prefix: 24 };
        assert!(home.contains(Ipv4Addr::new(192, 168, 1, 200)));
        assert!(!home.contains(Ipv4Addr::new(192, 168, 2, 20)));
        assert!(Network { prefix: 0, ..home }.contains(Ipv4Addr::new(8, 8, 8, 8)));
        assert!(!Network { prefix: 32, ..home }.contains(Ipv4Addr::new(192, 168, 1, 21)));
        assert!(networks().iter().all(|n| !n.me.is_loopback()));
    }
}
