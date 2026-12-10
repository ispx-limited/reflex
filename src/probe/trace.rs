//! `PathTrace()`: an MTR-style trace with no privilege.
//!
//! Each probe is a UDP datagram on its own socket, connected to the
//! destination on a high port, with the hop limit set and IP_RECVERR (or
//! IPV6_RECVERR) on. A router that drops it for its hop limit, and the
//! destination that has no listener on the port, answer with ICMP
//! errors, which the kernel queues on the socket that sent the probe
//! together with the address that sent them. So no raw socket is needed
//! and every answer belongs to exactly one probe.
//!
//! All the probes of one hop limit go out together and are waited for
//! together, so a silent hop costs one timeout rather than one per probe.

use super::net;
use std::io;
use std::mem;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::time::{Duration, Instant};

/// The first destination port, as traceroute uses: high and unassigned,
/// so the destination answers port unreachable.
const BASE_PORT: u16 = 33434;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Hop {
    /// The first address that answered at this hop limit.
    pub address: Option<IpAddr>,
    pub sent: u32,
    pub lost: u32,
    pub rtts: Vec<Duration>,
}

impl Hop {
    pub fn min(&self) -> Option<Duration> {
        self.rtts.iter().min().copied()
    }
    pub fn max(&self) -> Option<Duration> {
        self.rtts.iter().max().copied()
    }
    pub fn avg(&self) -> Option<Duration> {
        let n = self.rtts.len() as u32;
        (n > 0).then(|| self.rtts.iter().sum::<Duration>() / n)
    }
    pub fn loss_percent(&self) -> u32 {
        if self.sent == 0 {
            0
        } else {
            self.lost * 100 / self.sent
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Trace {
    /// `Complete`, `Error_MaxHopCountExceeded`, `Error_NoRouteToHost`,
    /// `Error_NotPermitted` or `Error_Other`.
    pub status: &'static str,
    pub hops: Vec<Hop>,
}

/// What answered one probe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    /// A router: the hop limit ran out there.
    Transit(IpAddr),
    /// The destination itself (port unreachable, or a reply).
    Reached(IpAddr),
    /// Some router said the destination cannot be reached.
    Unreachable(IpAddr),
}

/// Whether this environment can trace: a UDP socket accepts RECVERR.
pub fn method() -> &'static str {
    match probe_socket(false) {
        Ok(_) => "ErrorQueue",
        Err(_) => "None",
    }
}

fn setopt(fd: i32, level: i32, opt: i32, v: libc::c_int) -> io::Result<()> {
    let r = unsafe {
        libc::setsockopt(
            fd,
            level,
            opt,
            (&v as *const libc::c_int).cast(),
            mem::size_of::<libc::c_int>() as u32,
        )
    };
    if r < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn probe_socket(v6: bool) -> io::Result<OwnedFd> {
    let domain = if v6 { libc::AF_INET6 } else { libc::AF_INET };
    let fd = unsafe {
        libc::socket(
            domain,
            libc::SOCK_DGRAM | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC,
            0,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let owned = unsafe { OwnedFd::from_raw_fd(fd) };
    if v6 {
        setopt(fd, libc::IPPROTO_IPV6, libc::IPV6_RECVERR, 1)?;
    } else {
        setopt(fd, libc::IPPROTO_IP, libc::IP_RECVERR, 1)?;
    }
    Ok(owned)
}

fn send_probe(dst: SocketAddr, hop: u8, port: u16) -> io::Result<OwnedFd> {
    let v6 = dst.is_ipv6();
    let s = probe_socket(v6)?;
    let fd = s.as_raw_fd();
    if v6 {
        setopt(fd, libc::IPPROTO_IPV6, libc::IPV6_UNICAST_HOPS, hop.into())?;
    } else {
        setopt(fd, libc::IPPROTO_IP, libc::IP_TTL, hop.into())?;
    }
    let mut to = dst;
    to.set_port(port);
    let (addr, len) = net::sockaddr(to);
    if unsafe { libc::connect(fd, (&addr as *const libc::sockaddr_storage).cast(), len) } < 0 {
        return Err(io::Error::last_os_error());
    }
    let payload = *b"reflex-trace";
    if unsafe { libc::send(fd, payload.as_ptr().cast(), payload.len(), 0) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(s)
}

/// The address carried after a `sock_extended_err` (SO_EE_OFFENDER).
fn offender(buf: &[u8]) -> Option<IpAddr> {
    let family = u16::from_ne_bytes(buf.get(0..2)?.try_into().ok()?);
    match family as i32 {
        libc::AF_INET => {
            let b: [u8; 4] = buf.get(4..8)?.try_into().ok()?;
            Some(IpAddr::V4(Ipv4Addr::from(b)))
        }
        libc::AF_INET6 => {
            let b: [u8; 16] = buf.get(8..24)?.try_into().ok()?;
            Some(IpAddr::V6(Ipv6Addr::from(b)))
        }
        _ => None,
    }
}

/// What an ICMP error says, by family: (time exceeded, port unreachable,
/// any other unreachable).
fn classify(v6: bool, ee_type: u8, ee_code: u8, from: IpAddr, dst: IpAddr) -> Option<Answer> {
    let (exceeded, unreach, port) = if v6 { (3, 1, 4) } else { (11, 3, 3) };
    if ee_type == exceeded {
        Some(Answer::Transit(from))
    } else if ee_type == unreach && (ee_code == port || from == dst) {
        Some(Answer::Reached(from))
    } else if ee_type == unreach {
        Some(Answer::Unreachable(from))
    } else {
        None
    }
}

/// Reads one queued ICMP error off a probe socket.
fn read_error(fd: i32, v6: bool, dst: IpAddr) -> Option<Answer> {
    let mut data = [0u8; 64];
    let mut iov = libc::iovec {
        iov_base: data.as_mut_ptr().cast(),
        iov_len: data.len(),
    };
    let mut control = [0u8; 256];
    let mut msg: libc::msghdr = unsafe { mem::zeroed() };
    msg.msg_iov = &mut iov;
    msg.msg_iovlen = 1;
    msg.msg_control = control.as_mut_ptr().cast();
    msg.msg_controllen = control.len() as _;
    if unsafe { libc::recvmsg(fd, &mut msg, libc::MSG_ERRQUEUE) } < 0 {
        return None;
    }
    let mut c = unsafe { libc::CMSG_FIRSTHDR(&msg) };
    while !c.is_null() {
        let h = unsafe { &*c };
        let ours = (h.cmsg_level == libc::IPPROTO_IP && h.cmsg_type == libc::IP_RECVERR)
            || (h.cmsg_level == libc::IPPROTO_IPV6 && h.cmsg_type == libc::IPV6_RECVERR);
        if ours {
            let p = unsafe { libc::CMSG_DATA(c) };
            let len = h.cmsg_len as usize - (p as usize - c as usize);
            let bytes = unsafe { std::slice::from_raw_parts(p, len) };
            let n = mem::size_of::<libc::sock_extended_err>();
            if bytes.len() >= n {
                let e: libc::sock_extended_err =
                    unsafe { std::ptr::read_unaligned(bytes.as_ptr().cast()) };
                let icmp = e.ee_origin == libc::SO_EE_ORIGIN_ICMP
                    || e.ee_origin == libc::SO_EE_ORIGIN_ICMP6;
                if icmp {
                    let from = offender(&bytes[n..]).unwrap_or(dst);
                    return classify(v6, e.ee_type, e.ee_code, from, dst);
                }
            }
        }
        c = unsafe { libc::CMSG_NXTHDR(&msg, c) };
    }
    None
}

/// Probes one hop limit `probes` times at once and waits up to `timeout`.
fn probe_hop(
    dst: SocketAddr,
    hop: u8,
    probes: u32,
    timeout: Duration,
) -> io::Result<Vec<Option<(Answer, Duration)>>> {
    let v6 = dst.is_ipv6();
    let start = Instant::now();
    let mut socks = Vec::with_capacity(probes as usize);
    for k in 0..probes {
        let port = BASE_PORT.wrapping_add(u16::from(hop) * 16 + k as u16);
        socks.push(send_probe(dst, hop, port)?);
    }
    let mut answers: Vec<Option<(Answer, Duration)>> = vec![None; socks.len()];
    loop {
        let waiting: Vec<usize> = (0..socks.len()).filter(|i| answers[*i].is_none()).collect();
        let left = timeout.saturating_sub(start.elapsed());
        if waiting.is_empty() || left.is_zero() {
            return Ok(answers);
        }
        let mut pfds: Vec<libc::pollfd> = waiting
            .iter()
            .map(|i| libc::pollfd {
                fd: socks[*i].as_raw_fd(),
                events: libc::POLLIN | libc::POLLERR,
                revents: 0,
            })
            .collect();
        let n = unsafe {
            libc::poll(
                pfds.as_mut_ptr(),
                pfds.len() as libc::nfds_t,
                left.as_millis().max(1) as i32,
            )
        };
        if n < 0 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e);
        }
        let now = start.elapsed();
        for (pfd, i) in pfds.iter().zip(&waiting) {
            if pfd.revents & libc::POLLERR != 0 {
                answers[*i] = read_error(pfd.fd, v6, dst.ip()).map(|a| (a, now));
            } else if pfd.revents & libc::POLLIN != 0 {
                // A datagram back from the destination: it is reached.
                let mut b = [0u8; 64];
                unsafe { libc::recv(pfd.fd, b.as_mut_ptr().cast(), b.len(), 0) };
                answers[*i] = Some((Answer::Reached(dst.ip()), now));
            }
        }
    }
}

/// Traces to `dst` up to `max_hops`, `probes` per hop.
pub fn trace(dst: SocketAddr, max_hops: u8, probes: u32, timeout: Duration) -> Trace {
    let mut hops = Vec::new();
    for hop in 1..=max_hops {
        let answers = match probe_hop(dst, hop, probes, timeout) {
            Ok(a) => a,
            Err(e) => {
                let status = match e.raw_os_error() {
                    Some(libc::EPERM) | Some(libc::EACCES) | Some(libc::ENOPROTOOPT) => {
                        "Error_NotPermitted"
                    }
                    Some(libc::EHOSTUNREACH) | Some(libc::ENETUNREACH) => "Error_NoRouteToHost",
                    _ => "Error_Other",
                };
                return Trace { status, hops };
            }
        };
        let mut h = Hop {
            sent: answers.len() as u32,
            ..Hop::default()
        };
        let mut reached = false;
        let mut unreachable = false;
        for a in &answers {
            match a {
                None => h.lost += 1,
                Some((ans, rtt)) => {
                    let from = match *ans {
                        Answer::Transit(f) => f,
                        Answer::Reached(f) => {
                            reached = true;
                            f
                        }
                        Answer::Unreachable(f) => {
                            unreachable = true;
                            f
                        }
                    };
                    h.address.get_or_insert(from);
                    h.rtts.push(*rtt);
                }
            }
        }
        hops.push(h);
        if reached {
            return Trace {
                status: "Complete",
                hops,
            };
        }
        if unreachable {
            return Trace {
                status: "Error_NoRouteToHost",
                hops,
            };
        }
    }
    Trace {
        status: "Error_MaxHopCountExceeded",
        hops,
    }
}

/// A trace as the `Degraded!` event's PathTrace argument: the hops as
/// comma-separated address/loss percent/average round trip triples, up
/// to the last hop that answered. A destination that drops UDP leaves a
/// run of silent hops to MaxHops after it, which say nothing more.
pub fn summary(t: &Trace) -> String {
    let answered = t
        .hops
        .iter()
        .rposition(|h| h.address.is_some())
        .map_or(0, |i| i + 1);
    t.hops[..answered]
        .iter()
        .map(|h| {
            format!(
                "{}/{}/{}",
                h.address.map(|a| a.to_string()).unwrap_or_default(),
                h.loss_percent(),
                h.avg().map(|d| d.as_micros()).unwrap_or(0)
            )
        })
        .collect::<Vec<_>>()
        .join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traces_to_loopback_in_one_hop() {
        for dst in ["127.0.0.1:0", "[::1]:0"] {
            let dst: SocketAddr = dst.parse().unwrap();
            if std::net::UdpSocket::bind(SocketAddr::new(dst.ip(), 0)).is_err() {
                continue; // no IPv6 loopback here
            }
            let t = trace(dst, 5, 3, Duration::from_secs(1));
            assert_eq!(t.status, "Complete", "{dst}: {t:?}");
            assert_eq!(t.hops.len(), 1);
            assert_eq!(t.hops[0].address, Some(dst.ip()));
            assert_eq!((t.hops[0].sent, t.hops[0].lost), (3, 0));
        }
    }

    #[test]
    fn classifies_icmp_by_family() {
        let dst: IpAddr = "192.0.2.9".parse().unwrap();
        let r: IpAddr = "198.51.100.1".parse().unwrap();
        assert_eq!(classify(false, 11, 0, r, dst), Some(Answer::Transit(r)));
        assert_eq!(classify(false, 3, 3, dst, dst), Some(Answer::Reached(dst)));
        assert_eq!(classify(false, 3, 1, r, dst), Some(Answer::Unreachable(r)));
        assert_eq!(classify(true, 3, 0, r, dst), Some(Answer::Transit(r)));
        assert_eq!(classify(true, 1, 4, dst, dst), Some(Answer::Reached(dst)));
        assert_eq!(classify(false, 0, 0, r, dst), None);
    }

    #[test]
    fn summarises_hops() {
        let t = Trace {
            status: "Complete",
            hops: vec![
                Hop {
                    address: Some("192.0.2.1".parse().unwrap()),
                    sent: 3,
                    lost: 1,
                    rtts: vec![Duration::from_micros(900), Duration::from_micros(1100)],
                },
                Hop {
                    sent: 3,
                    lost: 3,
                    ..Hop::default()
                },
                Hop {
                    address: Some("192.0.2.2".parse().unwrap()),
                    sent: 3,
                    lost: 0,
                    rtts: vec![Duration::from_micros(2000); 3],
                },
                Hop {
                    sent: 3,
                    lost: 3,
                    ..Hop::default()
                },
            ],
        };
        assert_eq!(
            summary(&t),
            "192.0.2.1/33/1000,/100/0,192.0.2.2/0/2000",
            "a silent hop between answers stays; the silent tail goes"
        );
    }

    #[test]
    fn this_environment_can_trace() {
        assert_eq!(method(), "ErrorQueue");
    }
}
