//! UDP over TCP for networks that drop UDP (launcher/fh2mp_launcher/tunnel.py). The game talks UDP to 127.0.0.1:<local port>; each datagram
//! goes to the game server's TCP carrier (native/internal/gamenet) as a frame `[length: u16 big endian][datagram]`, and the frames that come
//! back go to the game as datagrams. An empty frame is a keep-alive. One TCP connection per source address the game sends from. Like the
//! network, the proxy drops datagrams for a connection that cannot keep up instead of queueing them: the game's protocol copes with loss,
//! not with delay.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub const MAX_FRAME: usize = 2048;
pub const SEND_BACKLOG: usize = 48 * 1024;
pub const KEEPALIVE: Duration = Duration::from_secs(15);
/// The server accepts three per address.
pub const MAX_CONNECTIONS: usize = 3;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(6);
/// A frame the server does not take for this long ends the link (its datagrams are dropped meanwhile, as when it falls behind).
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
/// After a failed connect, datagrams are dropped for this long before the next attempt.
const RETRY: Duration = Duration::from_secs(3);
pub const PROBE_MAGIC: &[u8; 8] = b"FH2MPPN1";

#[derive(Default)]
pub struct Stats {
    pub sent: AtomicU64,
    pub received: AtomicU64,
    pub dropped: AtomicU64,
    pub connects: AtomicU64,
    pub failed: AtomicU64,
}

struct Link {
    tx: SyncSender<Vec<u8>>,
    backlog: Arc<AtomicUsize>,
    alive: Arc<AtomicBool>,
}

/// A running proxy; `stop` ends it.
pub struct UdpOverTcp {
    pub port: u16,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    pub stats: Arc<Stats>,
}

impl UdpOverTcp {
    /// Listens on 127.0.0.1:`local_port` (0 = any) and carries datagrams to `host`:`tcp_port`.
    pub fn start(host: &str, tcp_port: u16, local_port: u16) -> std::io::Result<UdpOverTcp> {
        let udp = UdpSocket::bind(("127.0.0.1", local_port))?;
        udp.set_read_timeout(Some(Duration::from_millis(20)))?;
        let port = udp.local_addr()?.port();
        let stop = Arc::new(AtomicBool::new(false));
        let stats = Arc::new(Stats::default());
        let (host, s2, st2) = (host.to_string(), stop.clone(), stats.clone());
        let thread = std::thread::Builder::new()
            .name("udp-over-tcp".into())
            .spawn(move || run(udp, host, tcp_port, s2, st2))?;
        Ok(UdpOverTcp {
            port,
            stop,
            thread: Some(thread),
            stats,
        })
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        let s = &self.stats;
        tracing::info!(target: "tunnel", sent = s.sent.load(Ordering::Relaxed), received = s.received.load(Ordering::Relaxed),
            dropped = s.dropped.load(Ordering::Relaxed), connects = s.connects.load(Ordering::Relaxed), failed = s.failed.load(Ordering::Relaxed), "tunnel.stopped");
    }
}

impl Drop for UdpOverTcp {
    fn drop(&mut self) {
        if self.thread.is_some() {
            self.stop();
        }
    }
}

/// A source whose connection is being made (on a thread of its own, up to CONNECT_TIMEOUT, so the linked sources' datagrams keep going):
/// the connect's answer, and the source's first datagrams as frames, carried once it is up.
struct Connecting {
    rx: Receiver<std::io::Result<TcpStream>>,
    held: Vec<Vec<u8>>,
}

/// The datagrams a connecting source may have waiting (the game's first ones: a hello it would otherwise send again).
const HELD: usize = 16;

fn frame_of(d: &[u8]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(d.len() + 2);
    frame.extend_from_slice(&(d.len() as u16).to_be_bytes());
    frame.extend_from_slice(d);
    frame
}

/// `frame` onto `l`'s connection. -> why it was dropped instead.
fn carry(l: &Link, frame: Vec<u8>, stats: &Stats) -> Option<String> {
    let backlog = l.backlog.load(Ordering::Relaxed);
    if backlog > SEND_BACKLOG {
        return Some(format!("send backlog {backlog} bytes"));
    }
    l.backlog.fetch_add(frame.len(), Ordering::Relaxed);
    match l.tx.try_send(frame) {
        Ok(()) => {
            stats.sent.fetch_add(1, Ordering::Relaxed);
            None
        }
        Err(TrySendError::Full(f) | TrySendError::Disconnected(f)) => {
            l.backlog.fetch_sub(f.len(), Ordering::Relaxed);
            Some("the connection is not keeping up".into())
        }
    }
}

fn dropped(stats: &Stats, port: u16, why: &str) {
    let d = stats.dropped.fetch_add(1, Ordering::Relaxed) + 1;
    if crate::logs::every(Duration::from_secs(10), "tunnel.dropped").is_some() {
        tracing::warn!(target: "tunnel", port, why = %why, dropped = d, sent = stats.sent.load(Ordering::Relaxed), "tunnel.dropped");
    }
}

fn run(udp: UdpSocket, host: String, tcp_port: u16, stop: Arc<AtomicBool>, stats: Arc<Stats>) {
    let udp = Arc::new(udp);
    let mut links: HashMap<SocketAddr, Link> = HashMap::new();
    let mut connecting: HashMap<SocketAddr, Connecting> = HashMap::new();
    let mut retry_at = Instant::now();
    let mut buf = vec![0u8; 65535];
    while !stop.load(Ordering::Relaxed) {
        links.retain(|_, l| l.alive.load(Ordering::Relaxed));
        connecting.retain(|addr, c| match c.rx.try_recv() {
            Ok(Ok(tcp)) => {
                stats.connects.fetch_add(1, Ordering::Relaxed);
                tracing::info!(target: "tunnel", server = %format!("{host}:{tcp_port}"), game_port = addr.port(), held = c.held.len(), "tunnel.connected");
                let link = open(tcp, *addr, udp.clone(), stats.clone(), stop.clone());
                for frame in c.held.drain(..) {
                    if let Some(why) = carry(&link, frame, &stats) {
                        dropped(&stats, addr.port(), &why);
                    }
                }
                links.insert(*addr, link);
                false
            }
            Ok(Err(e)) => {
                stats.failed.fetch_add(1, Ordering::Relaxed);
                retry_at = Instant::now() + RETRY;
                tracing::warn!(target: "tunnel", server = %format!("{host}:{tcp_port}"), error = %e, "tunnel.connect_failed");
                for _ in c.held.drain(..) {
                    dropped(&stats, addr.port(), "no connection");
                }
                false
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => true,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => false,
        });
        let (n, addr) = match udp.recv_from(&mut buf) {
            Ok(x) => x,
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
            // e.g. ICMP "port unreachable" echoed back on Windows
            Err(_) => continue,
        };
        let why = if n > MAX_FRAME {
            Some(format!("frame of {n} bytes"))
        } else if let Some(l) = links.get(&addr) {
            carry(l, frame_of(&buf[..n]), &stats)
        } else if let Some(c) = connecting.get_mut(&addr) {
            if c.held.len() < HELD {
                c.held.push(frame_of(&buf[..n]));
                None
            } else {
                Some("connecting".to_string())
            }
        } else if links.len() + connecting.len() < MAX_CONNECTIONS && Instant::now() >= retry_at {
            let (tx, rx) = sync_channel(1);
            let h = host.clone();
            let spawned = std::thread::Builder::new().name("udp-over-tcp-connect".into()).spawn(move || {
                // a proxy stopped meanwhile has no receiver: the connection just closes
                let _ = tx.send(connect(&h, tcp_port));
            });
            match spawned {
                Ok(_) => {
                    connecting.insert(
                        addr,
                        Connecting {
                            rx,
                            held: vec![frame_of(&buf[..n])],
                        },
                    );
                    None
                }
                Err(e) => Some(format!("no thread to connect with: {e}")),
            }
        } else {
            Some("no connection".to_string())
        };
        if let Some(why) = why {
            dropped(&stats, addr.port(), &why);
        }
    }
}

fn connect(host: &str, port: u16) -> std::io::Result<TcpStream> {
    let addr = (host, port)
        .to_socket_addrs()?
        .find(SocketAddr::is_ipv4)
        .ok_or_else(|| std::io::Error::other("no IPv4 address"))?;
    let s = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT)?;
    let _ = s.set_nodelay(true);
    Ok(s)
}

/// The link's writer (frames out, keep-alives when idle) and reader (frames in, as datagrams to the game).
fn open(tcp: TcpStream, game: SocketAddr, udp: Arc<UdpSocket>, stats: Arc<Stats>, stop: Arc<AtomicBool>) -> Link {
    let (tx, rx): (SyncSender<Vec<u8>>, Receiver<Vec<u8>>) = sync_channel(4096);
    let backlog = Arc::new(AtomicUsize::new(0));
    let alive = Arc::new(AtomicBool::new(true));
    let reader = tcp.try_clone();
    let (b2, a2, s2) = (backlog.clone(), alive.clone(), stop.clone());
    // the writer thread owns the stream; a server that stops reading ends the link instead of holding the thread
    let _ = tcp.set_write_timeout(Some(WRITE_TIMEOUT));
    let mut w = tcp;
    std::thread::spawn(move || {
        while a2.load(Ordering::Relaxed) && !s2.load(Ordering::Relaxed) {
            let frame = match rx.recv_timeout(KEEPALIVE) {
                Ok(f) => f,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => vec![0, 0],
                Err(_) => break,
            };
            let len = frame.len();
            let r = w.write_all(&frame);
            if frame != [0, 0] {
                b2.fetch_sub(len.min(b2.load(Ordering::Relaxed)), Ordering::Relaxed);
            }
            if let Err(e) = r {
                tracing::warn!(target: "tunnel", game_port = game.port(), error = %e, "tunnel.send_failed");
                a2.store(false, Ordering::Relaxed);
                break;
            }
        }
        let _ = w.shutdown(std::net::Shutdown::Both);
    });
    let a3 = alive.clone();
    std::thread::spawn(move || {
        let Ok(mut r) = reader else {
            a3.store(false, Ordering::Relaxed);
            return;
        };
        let _ = r.set_read_timeout(Some(Duration::from_millis(500)));
        let mut buf: Vec<u8> = Vec::new();
        let mut chunk = vec![0u8; 65536];
        while a3.load(Ordering::Relaxed) && !stop.load(Ordering::Relaxed) {
            let n = match r.read(&mut chunk) {
                Ok(0) => {
                    tracing::info!(target: "tunnel", game_port = game.port(), "tunnel.server_closed");
                    break;
                }
                Ok(n) => n,
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
                Err(e) => {
                    tracing::warn!(target: "tunnel", game_port = game.port(), error = %e, "tunnel.read_failed");
                    break;
                }
            };
            buf.extend_from_slice(&chunk[..n]);
            // every whole frame of this read, then what was used taken off the front once (not once a frame)
            let mut at = 0;
            while buf.len() - at >= 2 {
                let len = u16::from_be_bytes([buf[at], buf[at + 1]]) as usize;
                if len > MAX_FRAME {
                    tracing::warn!(target: "tunnel", game_port = game.port(), frame = len, "tunnel.out_of_step");
                    a3.store(false, Ordering::Relaxed);
                    return;
                }
                if buf.len() - at < 2 + len {
                    break;
                }
                if len > 0 && udp.send_to(&buf[at + 2..at + 2 + len], game).is_ok() {
                    stats.received.fetch_add(1, Ordering::Relaxed);
                }
                at += 2 + len;
            }
            buf.drain(..at);
        }
        a3.store(false, Ordering::Relaxed);
    });
    Link { tx, backlog, alive }
}

/// A free 4-digit local UDP port (the shim's FH2MP_SERVER_PORT takes exactly four digits), 0 when none.
pub fn free_udp_port() -> u16 {
    (5200..5300).find(|p| UdpSocket::bind(("127.0.0.1", *p)).is_ok()).unwrap_or(0)
}

/// Whether the game server's UDP port answers: the game's 11-byte header, the probe magic and 8 random bytes, which the server sends back
/// unchanged (native/internal/game/side.go). False after `tries` unanswered tries. Never fails.
pub fn probe_udp(host: &str, port: u16, tries: u32, wait: Duration) -> bool {
    let Some(addr) = (host, port).to_socket_addrs().ok().and_then(|mut a| a.find(SocketAddr::is_ipv4)) else {
        return false;
    };
    for _ in 0..tries {
        let mut nonce = [0u8; 8];
        let _ = getrandom::fill(&mut nonce);
        let data: Vec<u8> = [&[0u8; 11][..], PROBE_MAGIC, &nonce].concat();
        let Ok(s) = UdpSocket::bind(("0.0.0.0", 0)) else { continue };
        let _ = s.set_read_timeout(Some(wait));
        if s.send_to(&data, addr).is_err() {
            continue;
        }
        let mut buf = [0u8; 256];
        if let Ok((n, _)) = s.recv_from(&mut buf)
            && buf[..n] == data[..]
        {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn datagrams_go_round_trip_through_frames() {
        // a carrier that answers every frame with the same datagram reversed
        let carrier = TcpListener::bind("127.0.0.1:0").unwrap();
        let cport = carrier.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut s, _) = carrier.accept().unwrap();
            let mut head = [0u8; 2];
            while s.read_exact(&mut head).is_ok() {
                let n = u16::from_be_bytes(head) as usize;
                let mut d = vec![0u8; n];
                s.read_exact(&mut d).unwrap();
                d.reverse();
                s.write_all(&[&(n as u16).to_be_bytes()[..], &d].concat()).unwrap();
            }
        });
        let mut t = UdpOverTcp::start("127.0.0.1", cport, 0).unwrap();
        let game = UdpSocket::bind("127.0.0.1:0").unwrap();
        game.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let mut buf = [0u8; 64];
        for msg in [&b"hello"[..], b"race start"] {
            game.send_to(msg, ("127.0.0.1", t.port)).unwrap();
            let (n, _) = game.recv_from(&mut buf).unwrap();
            let mut want = msg.to_vec();
            want.reverse();
            assert_eq!(&buf[..n], &want[..]);
        }
        // an oversized datagram is dropped, not carried
        game.send_to(&[1u8; MAX_FRAME + 1], ("127.0.0.1", t.port)).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(t.stats.dropped.load(Ordering::Relaxed), 1);
        t.stop();
    }

    #[test]
    fn the_probe_wants_its_own_bytes_back() {
        let echo = UdpSocket::bind("127.0.0.1:0").unwrap();
        let port = echo.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let mut b = [0u8; 256];
            if let Ok((n, a)) = echo.recv_from(&mut b) {
                echo.send_to(&b[..n], a).unwrap();
            }
        });
        assert!(probe_udp("127.0.0.1", port, 1, Duration::from_secs(2)));
        let silent = UdpSocket::bind("127.0.0.1:0").unwrap();
        assert!(!probe_udp(
            "127.0.0.1",
            silent.local_addr().unwrap().port(),
            1,
            Duration::from_millis(200)
        ));
        let p = free_udp_port();
        assert!((5200..5300).contains(&p));
    }
}
