//! ICMP and ICMPv6 echo, implemented here rather than by running `ping`:
//! the container's root filesystem has no ping, the host's tools are not
//! visible, and a process per probe costs memory the budget does not have.
//!
//! An unprivileged ICMP socket (`SOCK_DGRAM`, allowed when the process's
//! group is inside `net.ipv4.ping_group_range`, which governs ICMPv6 too)
//! is tried first, then a raw socket, which a container holding
//! `CAP_NET_RAW` in its own network namespace can open. With neither, ICMP
//! targets report errors and the TCP and DNS probes still measure.
//!
//! The kernel fills in the ICMPv6 checksum itself (it needs the IPv6
//! pseudo-header), and an ICMPv6 raw socket delivers no IP header, so the
//! two families differ only in type codes and addresses.

use std::io;
use std::mem;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Dgram,
    Raw,
}

impl Method {
    /// The data model's word for the method: `Vantage.ICMPv4Method`.
    pub fn as_str(self) -> &'static str {
        match self {
            Method::Dgram => "Datagram",
            Method::Raw => "Raw",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    V4,
    V6,
}

impl Family {
    fn echo_request(self) -> u8 {
        match self {
            Family::V4 => 8,
            Family::V6 => 128,
        }
    }
    fn echo_reply(self) -> u8 {
        match self {
            Family::V4 => 0,
            Family::V6 => 129,
        }
    }
}

pub struct Socket {
    fd: i32,
    family: Family,
    method: Method,
    /// Identifier for raw sockets; the kernel assigns its own to a
    /// datagram socket and matches replies to it.
    ident: u16,
}

impl Drop for Socket {
    fn drop(&mut self) {
        unsafe { libc::close(self.fd) };
    }
}

/// Opens the best echo socket available for a family, or none. `salt`
/// keeps the identifiers of several raw sockets in one process apart,
/// since each raw socket sees every echo reply.
pub fn open(family: Family, salt: u16) -> Option<Socket> {
    let (domain, proto) = match family {
        Family::V4 => (libc::AF_INET, libc::IPPROTO_ICMP),
        Family::V6 => (libc::AF_INET6, libc::IPPROTO_ICMPV6),
    };
    for (ty, method) in [
        (libc::SOCK_DGRAM, Method::Dgram),
        (libc::SOCK_RAW, Method::Raw),
    ] {
        let fd = unsafe { libc::socket(domain, ty | libc::SOCK_CLOEXEC, proto) };
        if fd >= 0 {
            let ident = (std::process::id() as u16) ^ salt.wrapping_mul(0x9e37);
            return Some(Socket {
                fd,
                family,
                method,
                ident,
            });
        }
    }
    None
}

impl Socket {
    pub fn method(&self) -> Method {
        self.method
    }

    pub fn set_dscp(&self, dscp: u8) -> io::Result<()> {
        super::net::set_dscp(self.fd, self.family == Family::V6, dscp)
    }

    /// Sends one echo request and waits for its reply. Ok(None) is a lost
    /// probe; Err is a probe that could not be sent.
    /// `dst`'s port is ignored; a link-local IPv6 destination needs its
    /// scope (interface) set.
    pub fn echo(
        &self,
        dst: SocketAddr,
        seq: u16,
        payload: usize,
        timeout: Duration,
    ) -> io::Result<Option<Duration>> {
        let body: Vec<u8> = b"reflex".iter().copied().cycle().take(payload).collect();
        let packet = echo_request(self.family, self.ident, seq, &body);
        let (addr, addr_len) = sockaddr(dst);
        let start = Instant::now();
        let n = unsafe {
            libc::sendto(
                self.fd,
                packet.as_ptr().cast(),
                packet.len(),
                0,
                (&addr as *const libc::sockaddr_storage).cast(),
                addr_len,
            )
        };
        if n < 0 {
            return Err(io::Error::last_os_error());
        }
        let mut buf = [0u8; 1500];
        loop {
            let left = match timeout.checked_sub(start.elapsed()) {
                Some(d) if !d.is_zero() => d,
                _ => return Ok(None),
            };
            if !wait_readable(self.fd, left)? {
                return Ok(None);
            }
            let mut from: libc::sockaddr_storage = unsafe { mem::zeroed() };
            let mut len = mem::size_of::<libc::sockaddr_storage>() as u32;
            let r = unsafe {
                libc::recvfrom(
                    self.fd,
                    buf.as_mut_ptr().cast(),
                    buf.len(),
                    0,
                    (&mut from as *mut libc::sockaddr_storage).cast(),
                    &mut len,
                )
            };
            if r < 0 {
                let e = io::Error::last_os_error();
                if e.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(e);
            }
            if sender(&from) != Some(dst.ip()) {
                continue;
            }
            let icmp = match (self.family, self.method) {
                (Family::V4, Method::Raw) => {
                    let ihl = ((buf[0] & 0x0f) as usize) * 4;
                    if (r as usize) < ihl + 8 {
                        continue;
                    }
                    &buf[ihl..r as usize]
                }
                _ => &buf[..r as usize],
            };
            if is_reply(icmp, self.family, self.method, self.ident, seq) {
                return Ok(Some(start.elapsed()));
            }
        }
    }
}

fn is_reply(icmp: &[u8], family: Family, method: Method, ident: u16, seq: u16) -> bool {
    if icmp.len() < 8 || icmp[0] != family.echo_reply() {
        return false;
    }
    let got_seq = u16::from_be_bytes([icmp[6], icmp[7]]);
    let got_id = u16::from_be_bytes([icmp[4], icmp[5]]);
    got_seq == seq && (method == Method::Dgram || got_id == ident)
}

pub(crate) fn wait_readable(fd: i32, timeout: Duration) -> io::Result<bool> {
    let mut pfd = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    let ms = timeout.as_millis().min(i32::MAX as u128) as i32;
    loop {
        let r = unsafe { libc::poll(&mut pfd, 1, ms.max(1)) };
        if r < 0 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e);
        }
        return Ok(r > 0);
    }
}

fn sockaddr(dst: SocketAddr) -> (libc::sockaddr_storage, u32) {
    let mut s: libc::sockaddr_storage = unsafe { mem::zeroed() };
    match dst {
        SocketAddr::V4(d) => {
            let v4 = *d.ip();
            let a = unsafe {
                &mut *(&mut s as *mut libc::sockaddr_storage).cast::<libc::sockaddr_in>()
            };
            a.sin_family = libc::AF_INET as libc::sa_family_t;
            a.sin_addr.s_addr = u32::from(v4).to_be();
            (s, mem::size_of::<libc::sockaddr_in>() as u32)
        }
        SocketAddr::V6(d) => {
            let a = unsafe {
                &mut *(&mut s as *mut libc::sockaddr_storage).cast::<libc::sockaddr_in6>()
            };
            a.sin6_family = libc::AF_INET6 as libc::sa_family_t;
            a.sin6_addr.s6_addr = d.ip().octets();
            a.sin6_scope_id = d.scope_id();
            (s, mem::size_of::<libc::sockaddr_in6>() as u32)
        }
    }
}

fn sender(s: &libc::sockaddr_storage) -> Option<IpAddr> {
    match s.ss_family as i32 {
        libc::AF_INET => {
            let a = unsafe { &*(s as *const libc::sockaddr_storage).cast::<libc::sockaddr_in>() };
            Some(IpAddr::V4(Ipv4Addr::from(u32::from_be(a.sin_addr.s_addr))))
        }
        libc::AF_INET6 => {
            let a = unsafe { &*(s as *const libc::sockaddr_storage).cast::<libc::sockaddr_in6>() };
            Some(IpAddr::V6(Ipv6Addr::from(a.sin6_addr.s6_addr)))
        }
        _ => None,
    }
}

pub fn echo_request(family: Family, ident: u16, seq: u16, payload: &[u8]) -> Vec<u8> {
    let mut p = Vec::with_capacity(8 + payload.len());
    p.extend_from_slice(&[family.echo_request(), 0, 0, 0]);
    p.extend_from_slice(&ident.to_be_bytes());
    p.extend_from_slice(&seq.to_be_bytes());
    p.extend_from_slice(payload);
    if family == Family::V4 {
        let sum = checksum(&p);
        p[2..4].copy_from_slice(&sum.to_be_bytes());
    }
    p
}

pub fn checksum(data: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    for chunk in data.chunks(2) {
        let word = if chunk.len() == 2 {
            u16::from_be_bytes([chunk[0], chunk[1]])
        } else {
            (chunk[0] as u16) << 8
        };
        sum += word as u32;
    }
    while sum >> 16 != 0 {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    !(sum as u16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v4_request_checksums_to_zero() {
        let p = echo_request(Family::V4, 0x1234, 7, b"reflex!");
        assert_eq!(p[0], 8);
        assert_eq!(checksum(&p), 0);
    }

    #[test]
    fn v6_request_leaves_checksum_to_kernel() {
        let p = echo_request(Family::V6, 0x1234, 7, b"x");
        assert_eq!(p[0], 128);
        assert_eq!(&p[2..4], &[0, 0]);
    }

    #[test]
    fn matches_reply_by_family_sequence_and_ident() {
        let mut reply = echo_request(Family::V4, 0x1234, 7, b"x");
        reply[0] = 0;
        assert!(is_reply(&reply, Family::V4, Method::Raw, 0x1234, 7));
        assert!(!is_reply(&reply, Family::V4, Method::Raw, 0x1235, 7));
        assert!(!is_reply(&reply, Family::V4, Method::Raw, 0x1234, 8));
        assert!(!is_reply(&reply, Family::V6, Method::Raw, 0x1234, 7));
        // A datagram socket's identifier is the kernel's, so only the
        // sequence decides.
        assert!(is_reply(&reply, Family::V4, Method::Dgram, 0x9999, 7));
        let mut v6 = echo_request(Family::V6, 0x1234, 9, b"x");
        assert!(
            !is_reply(&v6, Family::V6, Method::Raw, 0x1234, 9),
            "a request is not a reply"
        );
        v6[0] = 129;
        assert!(is_reply(&v6, Family::V6, Method::Raw, 0x1234, 9));
    }

    #[test]
    fn sockaddr_round_trips() {
        for a in ["192.0.2.7:0", "[2001:db8::7]:0"] {
            let a: SocketAddr = a.parse().unwrap();
            assert_eq!(sender(&sockaddr(a).0), Some(a.ip()));
        }
    }
}
