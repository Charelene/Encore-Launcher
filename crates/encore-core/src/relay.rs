//! A UDP relay on the player's PC, for a game that always dials one fixed port. Forza Horizon 3 sends its game traffic to UDP 5000 of the
//! host its session names; the FH3MP server cannot have that port on its address (the FH2MP game server owns it), so its sessions name a
//! loopback address (127.0.0.2) and the launcher listens there while the game runs. Each datagram goes on to the server's real port from a
//! socket of its own per game source address, and the answers come back to the game from the address it dialled, as if the server were
//! there. Like the network, the relay drops what it cannot pass on instead of queueing it: the game's protocol copes with loss.

use std::collections::HashMap;
use std::io;
use std::net::{SocketAddr, ToSocketAddrs, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Largest datagram passed on (NetV2 sends at most 1264 bytes).
pub const MAX_DATAGRAM: usize = 2048;
/// Game source addresses served at once (one game, or two on a test PC).
pub const MAX_SOURCES: usize = 4;
/// A source that sent nothing for this long gives its upstream socket back.
pub const IDLE: Duration = Duration::from_secs(120);
const TICK: Duration = Duration::from_millis(250);

#[derive(Default)]
pub struct Stats {
    pub to_server: AtomicU64,
    pub to_game: AtomicU64,
    pub dropped: AtomicU64,
}

struct Upstream {
    sock: Arc<UdpSocket>,
    last: Instant,
    stop: Arc<AtomicBool>,
    /// Its thread, joined when the relay stops: then no socket of the relay's is still open (a restart binds the address again).
    thread: JoinHandle<()>,
}

pub struct UdpRelay {
    stop: Arc<AtomicBool>,
    main: Option<JoinHandle<()>>,
    pub stats: Arc<Stats>,
    pub listen: SocketAddr,
    pub server: SocketAddr,
}

/// `listen` must be a loopback address: the relay is for this PC's game only.
pub fn parse_listen(listen: &str) -> io::Result<SocketAddr> {
    let a: SocketAddr = listen
        .parse()
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, format!("{listen} is not an address:port")))?;
    if !a.ip().is_loopback() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("{listen} is not a loopback address")));
    }
    Ok(a)
}

/// The server's address, IPv4 first.
pub fn resolve(server: &str) -> io::Result<SocketAddr> {
    let all: Vec<SocketAddr> = server.to_socket_addrs()?.collect();
    all.iter()
        .find(|a| a.is_ipv4())
        .or(all.first())
        .copied()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("{server} has no address")))
}

impl UdpRelay {
    /// Listens on `listen` (e.g. 127.0.0.2:5000) and passes the game's datagrams on to `server` (host:port). Fails when the address is
    /// taken (another program, or another launcher's relay) or the server name does not resolve.
    pub fn start(listen: &str, server: &str) -> io::Result<UdpRelay> {
        let listen = parse_listen(listen)?;
        let server = resolve(server)?;
        let local = Arc::new(UdpSocket::bind(listen)?);
        local.set_read_timeout(Some(TICK))?;
        let stop = Arc::new(AtomicBool::new(false));
        let stats = Arc::new(Stats::default());
        let (s2, st2, l2) = (stop.clone(), stats.clone(), local.clone());
        let main = std::thread::Builder::new()
            .name("udp-relay".into())
            .spawn(move || run(l2, server, s2, st2))?;
        tracing::info!(target: "relay", listen = %listen, server = %server, "relay.started");
        Ok(UdpRelay {
            stop,
            main: Some(main),
            stats,
            listen,
            server,
        })
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.main.take() {
            let _ = h.join();
            tracing::info!(target: "relay", to_server = self.stats.to_server.load(Ordering::Relaxed),
                to_game = self.stats.to_game.load(Ordering::Relaxed), dropped = self.stats.dropped.load(Ordering::Relaxed), "relay.stopped");
        }
    }
}

impl Drop for UdpRelay {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run(local: Arc<UdpSocket>, server: SocketAddr, stop: Arc<AtomicBool>, stats: Arc<Stats>) {
    // this thread's alone: the upstream threads hold their own socket and the local one
    let mut ups: HashMap<SocketAddr, Upstream> = HashMap::new();
    // the threads of sources gone idle, joined at the end
    let mut ended: Vec<JoinHandle<()>> = Vec::new();
    let mut buf = [0u8; MAX_DATAGRAM];
    let mut last_sweep = Instant::now();
    while !stop.load(Ordering::SeqCst) {
        match local.recv_from(&mut buf) {
            Ok((n, src)) => {
                let sock = {
                    let m = &mut ups;
                    if let Some(u) = m.get_mut(&src) {
                        u.last = Instant::now();
                        Some(u.sock.clone())
                    } else if m.len() < MAX_SOURCES {
                        match open_upstream(server, src, local.clone(), stats.clone()) {
                            Ok(u) => {
                                let s = u.sock.clone();
                                tracing::info!(target: "relay", game = %src, via = ?s.local_addr().ok(), "relay.source");
                                m.insert(src, u);
                                Some(s)
                            }
                            Err(e) => {
                                tracing::warn!(target: "relay", game = %src, error = %e, "relay.source_failed");
                                None
                            }
                        }
                    } else {
                        None
                    }
                };
                match sock.map(|s| s.send(&buf[..n])) {
                    Some(Ok(_)) => stats.to_server.fetch_add(1, Ordering::Relaxed),
                    _ => stats.dropped.fetch_add(1, Ordering::Relaxed),
                };
            }
            Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {}
            // Windows reports an ICMP "port unreachable" for an earlier send as an error on the next receive: not fatal
            Err(e) if e.kind() == io::ErrorKind::ConnectionReset => {}
            Err(e) => {
                tracing::warn!(target: "relay", error = %e, "relay.receive_failed");
                std::thread::sleep(TICK);
            }
        }
        if last_sweep.elapsed() > Duration::from_secs(5) {
            last_sweep = Instant::now();
            let idle: Vec<SocketAddr> = ups.iter().filter(|(_, u)| u.last.elapsed() >= IDLE).map(|(s, _)| *s).collect();
            for src in idle {
                if let Some(u) = ups.remove(&src) {
                    u.stop.store(true, Ordering::SeqCst);
                    tracing::info!(target: "relay", game = %src, "relay.source_idle");
                    ended.push(u.thread);
                }
            }
            ended.retain(|t| !t.is_finished());
        }
    }
    for u in ups.values() {
        u.stop.store(true, Ordering::SeqCst);
    }
    // each ends within a TICK (its receive timeout); stop() returns once they have
    for t in ups.into_values().map(|u| u.thread).chain(ended) {
        let _ = t.join();
    }
}

/// A socket of its own towards the server for one game source address, and the thread that brings the server's answers back to it.
fn open_upstream(server: SocketAddr, game: SocketAddr, local: Arc<UdpSocket>, stats: Arc<Stats>) -> io::Result<Upstream> {
    let any: SocketAddr = if server.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" }.parse().expect("address");
    let sock = Arc::new(UdpSocket::bind(any)?);
    sock.connect(server)?;
    sock.set_read_timeout(Some(TICK))?;
    let stop = Arc::new(AtomicBool::new(false));
    let (s2, st2) = (sock.clone(), stop.clone());
    let thread = std::thread::Builder::new().name("udp-relay-up".into()).spawn(move || {
        let mut buf = [0u8; MAX_DATAGRAM];
        while !st2.load(Ordering::SeqCst) {
            match s2.recv(&mut buf) {
                Ok(n) => {
                    let c = if local.send_to(&buf[..n], game).is_ok() {
                        &stats.to_game
                    } else {
                        &stats.dropped
                    };
                    c.fetch_add(1, Ordering::Relaxed);
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::ConnectionReset
                    ) => {}
                Err(_) => std::thread::sleep(TICK),
            }
        }
    })?;
    Ok(Upstream {
        sock,
        last: Instant::now(),
        stop,
        thread,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg_attr(target_os = "macos", ignore = "macOS's loopback has 127.0.0.1 only")]
    fn datagrams_go_to_the_server_and_answers_come_back_from_the_dialled_address() {
        // the "server": echoes with a prefix
        let server = UdpSocket::bind("127.0.0.1:0").unwrap();
        let saddr = server.local_addr().unwrap();
        std::thread::spawn(move || {
            let mut b = [0u8; 64];
            for _ in 0..4 {
                if let Ok((n, from)) = server.recv_from(&mut b) {
                    let mut out = b"re:".to_vec();
                    out.extend_from_slice(&b[..n]);
                    server.send_to(&out, from).unwrap();
                }
            }
        });
        let probe = UdpSocket::bind("127.0.0.3:0").unwrap();
        let listen = probe.local_addr().unwrap();
        drop(probe);
        let mut relay = UdpRelay::start(&listen.to_string(), &saddr.to_string()).unwrap();
        assert!(
            UdpRelay::start(&listen.to_string(), &saddr.to_string()).is_err(),
            "the same address twice"
        );

        for name in ["a", "b"] {
            let game = UdpSocket::bind("127.0.0.1:0").unwrap();
            game.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            game.send_to(name.as_bytes(), listen).unwrap();
            let mut b = [0u8; 64];
            let (n, from) = game.recv_from(&mut b).unwrap();
            assert_eq!(&b[..n], format!("re:{name}").as_bytes());
            assert_eq!(from, listen, "the answer must come from the address the game dialled");
        }
        // the relay counts a datagram once its send returns, which can be after the server's answer has reached the game
        let deadline = Instant::now() + Duration::from_secs(2);
        while relay.stats.to_server.load(Ordering::Relaxed) < 2 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(relay.stats.to_server.load(Ordering::Relaxed), 2);
        relay.stop();
        // stopped is stopped: no thread of it still holds the address (a Play right after binds it again)
        let again = UdpRelay::start(&listen.to_string(), &saddr.to_string());
        assert!(again.is_ok(), "{:?}", again.err());
    }

    #[test]
    fn only_loopback_listens() {
        assert!(parse_listen("0.0.0.0:5000").is_err());
        assert!(parse_listen("192.168.1.2:5000").is_err());
        assert!(parse_listen("127.0.0.2:5000").is_ok());
        assert!(parse_listen("localhost:5000").is_err());
    }
}
