//! Probe runners: one small thread per target, each probing on its own
//! interval with a random phase so a fleet does not probe in step.
//!
//! Every probe works over IPv4 and IPv6. A target's `ProtocolVersion`
//! narrows the addresses its host resolves to; names are resolved again
//! each probe, so a target follows DNS changes, and a family that
//! disappears shows up in `Status` and as errors, not as loss.

pub mod dns;
pub mod icmp;
pub mod net;
pub mod stamp;
pub mod trace;

use crate::addr;
use crate::config::{Kind, Target};
use crate::stats::Window;
use crate::web;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// Stack for a probe thread. Probes keep their buffers small; the default
/// 2 MiB reserves address space the budget has no use for. A TLS
/// handshake needs more than the rest.
pub fn stack_for(kind: Kind) -> usize {
    if kind == Kind::Http {
        256 * 1024
    } else {
        64 * 1024
    }
}

/// What the data model reports about a target between windows.
#[derive(Debug, Clone, Default)]
pub struct State {
    /// `Target.{i}.Status`.
    pub status: &'static str,
    /// `Target.{i}.Method`: `ICMPv4Datagram`, `ICMPv6Raw`, `TCPv6`, `DNSv4`...
    pub method: String,
    /// `Target.{i}.ResolvedAddress`.
    pub resolved: Option<IpAddr>,
    /// The phases of an `HTTP` target's last successful fetch, for
    /// `Result.DNSTime`, `ConnectTime`, `TLSTime` and `StatusCode`.
    pub fetch: Option<web::Phases>,
}

pub struct Running {
    pub target: Target,
    pub window: Arc<Mutex<Window>>,
    pub state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
}

/// Dropping a target, as a reconfiguration does, ends its thread after
/// the probe in flight.
impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Starts probing `target` unless it, or the agent (`agent_enabled`), is
/// disabled; a disabled target reports `Disabled` and takes no thread.
pub fn start(
    index: usize,
    target: Target,
    agent_enabled: bool,
    resolver: Option<SocketAddr>,
) -> Running {
    let active = agent_enabled && target.enable;
    let window = Arc::new(Mutex::new(Window::default()));
    let state = Arc::new(Mutex::new(State {
        status: if active { "Measuring" } else { "Disabled" },
        ..State::default()
    }));
    let stop = Arc::new(AtomicBool::new(false));
    if active {
        let (w, s, t, x) = (window.clone(), state.clone(), target.clone(), stop.clone());
        thread::Builder::new()
            .name(format!("probe-{}", target.alias))
            .stack_size(stack_for(target.kind))
            .spawn(move || run(index, t, resolver, w, s, x))
            .expect("probe thread");
    }
    Running {
        target,
        window,
        state,
        stop,
    }
}

/// ICMP sockets for a target, opened on first use per family.
struct Icmp {
    salt: u16,
    dscp: u8,
    v4: Option<Option<icmp::Socket>>,
    v6: Option<Option<icmp::Socket>>,
}

impl Icmp {
    fn get(&mut self, family: icmp::Family) -> Option<&icmp::Socket> {
        let (salt, dscp) = (self.salt, self.dscp);
        let slot = match family {
            icmp::Family::V4 => &mut self.v4,
            icmp::Family::V6 => &mut self.v6,
        };
        slot.get_or_insert_with(|| {
            let s = icmp::open(family, salt)?;
            // A codepoint the environment refuses leaves the probe unmarked
            // rather than unmeasured.
            let _ = s.set_dscp(dscp);
            Some(s)
        })
        .as_ref()
    }
}

fn run(
    index: usize,
    target: Target,
    resolver: Option<SocketAddr>,
    window: Arc<Mutex<Window>>,
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
) {
    let interval = Duration::from_secs(target.interval);
    let timeout = Duration::from_millis(target.timeout);
    thread::sleep(phase(interval, index));
    let mut sockets = Icmp {
        salt: index as u16 + 1,
        dscp: target.dscp,
        v4: None,
        v6: None,
    };
    let mut seq: u16 = 0;
    let mut next = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        seq = seq.wrapping_add(1);
        let p = probe(&target, &mut sockets, seq, timeout, resolver);
        {
            let mut s = state.lock().unwrap();
            s.status = p.status;
            s.method = p.method;
            if p.resolved.is_some() {
                s.resolved = p.resolved;
            }
            if p.fetch.is_some() {
                s.fetch = p.fetch;
            }
        }
        {
            let mut w = window.lock().unwrap();
            match p.outcome {
                Outcome::Answered(rtt) => {
                    w.record_rtt(rtt.as_micros().min(u32::MAX as u128) as u32)
                }
                Outcome::Lost => w.record_loss(),
                Outcome::Error => w.record_error(),
            }
        }
        next += interval;
        let now = Instant::now();
        if next > now {
            thread::sleep(next - now);
        } else {
            next = now;
        }
    }
}

/// One probe of `target` outside its schedule, for `ProbeNow()`: the
/// command's Status and, when answered, the round trip.
pub fn once(target: &Target, resolver: Option<SocketAddr>) -> (&'static str, Option<Duration>) {
    let mut sockets = Icmp {
        // Apart from every scheduled target's identifier (index + 1).
        salt: u16::MAX,
        dscp: target.dscp,
        v4: None,
        v6: None,
    };
    let timeout = Duration::from_millis(target.timeout);
    let p = probe(target, &mut sockets, 1, timeout, resolver);
    match p.outcome {
        Outcome::Answered(rtt) => ("Complete", Some(rtt)),
        Outcome::Lost => ("Lost", None),
        Outcome::Error => (p.status, None),
    }
}

enum Outcome {
    Answered(Duration),
    Lost,
    /// Could not be sent: counted apart from loss.
    Error,
}

struct Probe {
    outcome: Outcome,
    status: &'static str,
    method: String,
    resolved: Option<IpAddr>,
    fetch: Option<web::Phases>,
}

impl Probe {
    fn unresolved(method: String) -> Probe {
        Probe {
            outcome: Outcome::Error,
            status: "Error_CannotResolveHostName",
            method,
            resolved: None,
            fetch: None,
        }
    }
}

fn v(a: &SocketAddr) -> &'static str {
    if a.is_ipv4() {
        "v4"
    } else {
        "v6"
    }
}

fn ip_v(a: Option<IpAddr>) -> &'static str {
    match a {
        Some(IpAddr::V4(_)) => "v4",
        Some(IpAddr::V6(_)) => "v6",
        None => "",
    }
}

/// The data model's status for a probe that could not be sent.
fn error_status(e: &io::Error) -> &'static str {
    match e.raw_os_error() {
        Some(libc::EHOSTUNREACH) | Some(libc::ENETUNREACH) | Some(libc::EADDRNOTAVAIL) => {
            "Error_NoRouteToHost"
        }
        Some(libc::EPERM) | Some(libc::EACCES) => "Error_NotPermitted",
        _ => "Error_Other",
    }
}

fn probe(
    t: &Target,
    sockets: &mut Icmp,
    seq: u16,
    timeout: Duration,
    resolver: Option<SocketAddr>,
) -> Probe {
    match t.kind {
        Kind::Icmp => {
            let Some(dst) = addr::resolve(&t.host, 0, t.protocol_version) else {
                return Probe::unresolved("ICMP".into());
            };
            let family = if dst.is_ipv4() {
                icmp::Family::V4
            } else {
                icmp::Family::V6
            };
            let Some(s) = sockets.get(family) else {
                return Probe {
                    outcome: Outcome::Error,
                    status: "Error_NotPermitted",
                    method: format!("ICMP{}", v(&dst)),
                    resolved: Some(dst.ip()),
                    fetch: None,
                };
            };
            let method = format!("ICMP{}{}", v(&dst), s.method().as_str());
            let (outcome, status) = match s.echo(dst, seq, t.data_block_size, timeout) {
                Ok(Some(rtt)) => (Outcome::Answered(rtt), "Measuring"),
                Ok(None) => (Outcome::Lost, "Measuring"),
                Err(e) => (Outcome::Error, error_status(&e)),
            };
            Probe {
                outcome,
                status,
                method,
                resolved: Some(dst.ip()),
                fetch: None,
            }
        }
        Kind::Tcp => {
            let Some(dst) = addr::resolve(&t.host, t.port, t.protocol_version) else {
                return Probe::unresolved("TCP".into());
            };
            let (outcome, status) = match net::tcp_connect(dst, t.dscp, timeout) {
                Ok(net::Connect::Answered(rtt)) => (Outcome::Answered(rtt), "Measuring"),
                Ok(net::Connect::TimedOut) => (Outcome::Lost, "Measuring"),
                Err(e) => (Outcome::Error, error_status(&e)),
            };
            Probe {
                outcome,
                status,
                method: format!("TCP{}", v(&dst)),
                resolved: Some(dst.ip()),
                fetch: None,
            }
        }
        Kind::Dns => {
            let server = if t.host.is_empty() {
                resolver.filter(|r| addr::in_family(t.protocol_version, r))
            } else {
                addr::resolve(&t.host, 53, t.protocol_version)
            };
            let Some(server) = server else {
                return Probe::unresolved("DNS".into());
            };
            let (outcome, status) = match dns::query(
                server,
                &t.query_name,
                t.record_type,
                seq ^ 0x5a5a,
                t.dscp,
                timeout,
            ) {
                // NXDOMAIN is an answer; SERVFAIL and REFUSED are not.
                Ok(dns::Outcome::Answer { rtt, rcode }) if rcode == 0 || rcode == 3 => {
                    (Outcome::Answered(rtt), "Measuring")
                }
                Ok(dns::Outcome::Answer { .. }) => (Outcome::Error, "Error_Other"),
                Ok(dns::Outcome::Lost) => (Outcome::Lost, "Measuring"),
                Err(e) => (Outcome::Error, error_status(&e)),
            };
            Probe {
                outcome,
                status,
                method: format!("DNS{}", v(&server)),
                resolved: Some(server.ip()),
                fetch: None,
            }
        }
        Kind::Udp => {
            let port = if t.port == 0 { stamp::PORT } else { t.port };
            let Some(dst) = addr::resolve(&t.host, port, t.protocol_version) else {
                return Probe::unresolved("UDP".into());
            };
            let (outcome, status) =
                match stamp::probe(dst, seq.into(), t.data_block_size, t.dscp, timeout) {
                    Ok(stamp::Outcome::Answered(rtt)) => (Outcome::Answered(rtt), "Measuring"),
                    Ok(stamp::Outcome::Lost) => (Outcome::Lost, "Measuring"),
                    Err(e) => (Outcome::Error, error_status(&e)),
                };
            Probe {
                outcome,
                status,
                method: format!("UDP{}", v(&dst)),
                resolved: Some(dst.ip()),
                fetch: None,
            }
        }
        Kind::Http => {
            let Ok(url) = web::parse_url(&t.url) else {
                // Configuration validation refuses a URL that does not parse.
                return Probe::unresolved("HTTP".into());
            };
            let method = if url.scheme == web::Scheme::Https {
                "HTTPS"
            } else {
                "HTTP"
            };
            match web::fetch(&url, t.protocol_version, t.dscp, timeout, &web::GET) {
                // Any response is an answer: the status is reported, and a
                // server error is still a round trip.
                Ok(p) => Probe {
                    outcome: Outcome::Answered(p.ttfb),
                    status: "Measuring",
                    method: format!("{method}{}", ip_v(p.addr)),
                    resolved: p.addr,
                    fetch: Some(p),
                },
                Err(f) => {
                    let (outcome, status) = match f.status {
                        "Error_Timeout" => (Outcome::Lost, "Measuring"),
                        "Error_CannotResolveHostName" | "Error_NoRouteToHost" => {
                            (Outcome::Error, f.status)
                        }
                        _ => (Outcome::Error, "Error_Other"),
                    };
                    Probe {
                        outcome,
                        status,
                        method: format!("{method}{}", ip_v(f.phases.addr)),
                        resolved: f.phases.addr,
                        fetch: None,
                    }
                }
            }
        }
    }
}

/// A start offset within the interval, different per device and target.
fn phase(interval: Duration, index: usize) -> Duration {
    let seed = crate::rand_seed() ^ (index as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let ms = interval.as_millis().max(1) as u64;
    Duration::from_millis(seed % ms)
}
