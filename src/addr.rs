//! Address resolution shared by the probes and the HTTP push: literal
//! addresses (IPv4, IPv6, IPv6 with a `%interface` scope for link-local)
//! or names through the system resolver, narrowed to one family.

use crate::config::AddrFamily;
use crate::config::Record;
use std::ffi::CString;
use std::net::{IpAddr, Ipv6Addr, SocketAddr, SocketAddrV6, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

/// The resolver to ask directly, and whether to skip the system's own
/// resolution. Execution environments often mount no /etc/resolv.conf,
/// and the C library then spends its whole timeout (5 s) failing before
/// a fallback could run, on every name; a configured Resolver is likewise
/// meant to be the one asked. In both cases the agent asks directly.
static RESOLVER: Mutex<Option<(SocketAddr, bool)>> = Mutex::new(None);

/// `direct` skips the system resolver: true when it has no resolv.conf
/// or the configuration names a resolver of its own.
pub fn set_resolver(r: Option<SocketAddr>, direct: bool) {
    *RESOLVER.lock().unwrap() = r.map(|r| (r, direct));
}

/// Whether the agent has a global IPv6 address to send from. Without
/// one, a name asked for in either family resolves to IPv4: the C
/// library will still hand back an AAAA first on a host with only a
/// link-local IPv6 route, and every probe to it then fails.
static HAS_IPV6: AtomicBool = AtomicBool::new(true);

pub fn set_has_ipv6(yes: bool) {
    HAS_IPV6.store(yes, Ordering::Relaxed);
}

/// The address to use out of a name's answers.
fn pick(family: AddrFamily, mut addrs: impl Iterator<Item = SocketAddr>) -> Option<SocketAddr> {
    if family != AddrFamily::Any || HAS_IPV6.load(Ordering::Relaxed) {
        return addrs.find(|a| in_family(family, a));
    }
    let mut first = None;
    for a in addrs {
        if a.is_ipv4() {
            return Some(a);
        }
        first.get_or_insert(a);
    }
    first
}

pub fn resolve(host: &str, port: u16, family: AddrFamily) -> Option<SocketAddr> {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if let Some((ip, scope)) = host.split_once('%') {
        let ip: Ipv6Addr = ip.parse().ok()?;
        let index = interface_index(scope)?;
        return wanted(
            family,
            SocketAddr::V6(SocketAddrV6::new(ip, port, 0, index)),
        );
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        return wanted(family, SocketAddr::new(ip, port));
    }
    resolve_name(host, port, family, *RESOLVER.lock().unwrap())
}

/// A name through the system resolver, the chosen resolver, or both.
fn resolve_name(
    host: &str,
    port: u16,
    family: AddrFamily,
    chosen: Option<(SocketAddr, bool)>,
) -> Option<SocketAddr> {
    let system = || {
        (host, port)
            .to_socket_addrs()
            .ok()
            .and_then(|it| pick(family, it))
    };
    let from_system = match chosen {
        Some((_, true)) => None,
        _ => system(),
    };
    from_system.or_else(|| {
        let (resolver, _) = chosen?;
        let records: &[Record] = match family {
            AddrFamily::Ipv4 => &[Record::A],
            AddrFamily::Ipv6 => &[Record::Aaaa],
            AddrFamily::Any => &[Record::A, Record::Aaaa],
        };
        records.iter().find_map(|r| {
            pick(
                family,
                crate::probe::dns::lookup(resolver, host, *r, Duration::from_secs(2))
                    .into_iter()
                    .map(|ip| SocketAddr::new(ip, port)),
            )
        })
    })
}

pub fn in_family(family: AddrFamily, a: &SocketAddr) -> bool {
    matches!(
        (family, a),
        (AddrFamily::Any, _)
            | (AddrFamily::Ipv4, SocketAddr::V4(_))
            | (AddrFamily::Ipv6, SocketAddr::V6(_))
    )
}

fn wanted(family: AddrFamily, a: SocketAddr) -> Option<SocketAddr> {
    in_family(family, &a).then_some(a)
}

fn interface_index(name: &str) -> Option<u32> {
    if let Ok(n) = name.parse::<u32>() {
        return Some(n);
    }
    let c = CString::new(name).ok()?;
    let i = unsafe { libc::if_nametoindex(c.as_ptr()) };
    (i != 0).then_some(i)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn either_family_is_ipv4_without_an_ipv6_address() {
        let v6: SocketAddr = "[2001:db8::1]:80".parse().unwrap();
        let v4: SocketAddr = "192.0.2.1:80".parse().unwrap();
        set_has_ipv6(false);
        assert_eq!(pick(AddrFamily::Any, [v6, v4].into_iter()), Some(v4));
        assert_eq!(pick(AddrFamily::Any, [v6].into_iter()), Some(v6));
        assert_eq!(pick(AddrFamily::Ipv6, [v6, v4].into_iter()), Some(v6));
        set_has_ipv6(true);
        assert_eq!(pick(AddrFamily::Any, [v6, v4].into_iter()), Some(v6));
    }

    /// A resolver that answers every A query with 192.0.2.7.
    fn fake_resolver() -> SocketAddr {
        let s = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let a = s.local_addr().unwrap();
        std::thread::spawn(move || {
            let mut b = [0u8; 512];
            while let Ok((n, from)) = s.recv_from(&mut b) {
                let mut r = b[..n].to_vec();
                r[2] |= 0x80;
                r[7] = 1;
                r.extend_from_slice(&[0xc0, 12, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4, 192, 0, 2, 7]);
                let _ = s.send_to(&r, from);
            }
        });
        a
    }

    #[test]
    fn a_direct_resolver_answers_without_the_system() {
        let r = fake_resolver();
        // A name the system resolver could never know: only the direct
        // resolver can answer it.
        let name = "reflex-direct.invalid";
        let got = resolve_name(name, 80, AddrFamily::Ipv4, Some((r, true)));
        assert_eq!(got, Some("192.0.2.7:80".parse().unwrap()));
        let started = std::time::Instant::now();
        let _ = resolve_name("localhost", 80, AddrFamily::Ipv4, Some((r, true)));
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "direct mode never waits on the system"
        );
        assert_eq!(resolve_name(name, 80, AddrFamily::Ipv4, None), None);
    }

    #[test]
    fn literals_and_families() {
        assert_eq!(
            resolve("192.0.2.1", 53, AddrFamily::Any),
            Some("192.0.2.1:53".parse().unwrap())
        );
        assert_eq!(
            resolve("2001:db8::1", 53, AddrFamily::Ipv6),
            Some("[2001:db8::1]:53".parse().unwrap())
        );
        assert_eq!(
            resolve("[2001:db8::1]", 80, AddrFamily::Any),
            Some("[2001:db8::1]:80".parse().unwrap())
        );
        assert_eq!(resolve("192.0.2.1", 53, AddrFamily::Ipv6), None);
        assert_eq!(resolve("2001:db8::1", 53, AddrFamily::Ipv4), None);
    }

    #[test]
    fn link_local_scope() {
        match resolve("fe80::1%1", 0, AddrFamily::Any) {
            Some(SocketAddr::V6(a)) => assert_eq!(a.scope_id(), 1),
            other => panic!("{other:?}"),
        }
        match resolve("fe80::1%lo", 0, AddrFamily::Ipv6) {
            Some(SocketAddr::V6(a)) => assert!(a.scope_id() > 0),
            other => panic!("{other:?}"),
        }
        assert_eq!(resolve("fe80::1%no-such-if", 0, AddrFamily::Any), None);
    }
}
