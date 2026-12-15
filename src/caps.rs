//! What the agent can see and do where it runs, found at start. Every
//! report carries it: a latency measured from the gateway's WAN and one
//! measured from a container behind the gateway's NAT are both useful,
//! but a reader has to know which one it has.

use serde::Serialize;
use std::fs;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Vantage {
    /// Interface of the IPv4 default route.
    pub interface: Option<String>,
    /// That interface's MAC address, lowercase. On an environment that
    /// shares the gateway's network it is the gateway's WAN MAC, which
    /// names the gateway to a collector that has no ACS to ask.
    pub mac: Option<String>,
    /// Its IPv4 address.
    pub address: Option<Ipv4Addr>,
    /// `Public`, or `Private` when it is RFC 1918
    /// or shared (RFC 6598) space, meaning the agent is behind NAT or the
    /// gateway's WAN itself is CGNAT.
    pub address_scope: Option<&'static str>,
    pub resolver: Option<SocketAddr>,
    /// Where the resolver came from: `config`, `resolv.conf`, or `gateway` when the
    /// execution environment mounts no resolv.conf and the default
    /// gateway (which runs the LAN's DNS forwarder) stands in.
    pub resolver_source: Option<&'static str>,
    /// Next hop of the IPv4 default route.
    pub gateway: Option<Ipv4Addr>,
    /// Next hop of the IPv6 default route, usually link-local.
    pub gateway_v6: Option<SocketAddr>,
    /// `dgram`, `raw` or `none`.
    pub icmp: &'static str,
    /// Interface of the IPv6 default route.
    pub interface_v6: Option<String>,
    /// Its first global (or unique local) IPv6 address.
    pub address_v6: Option<Ipv6Addr>,
    /// `global` or `ula`. A ULA-only interface reaches no IPv6 internet
    /// without NPTv6 or a proxy.
    pub address_v6_scope: Option<&'static str>,
    /// ICMPv6 echo: `dgram`, `raw` or `none`.
    pub icmpv6: &'static str,
    /// How `PathTrace()` probes: `ErrorQueue` or `None`.
    pub path_trace: &'static str,
    /// Whether the USP Broker's Controller socket is reachable.
    pub usp_broker: bool,
}

/// The MAC address of `name` from sysfs, lowercase; none for an
/// interface without one (all zeros, as a tunnel or loopback reports).
fn interface_mac(name: &str) -> Option<String> {
    if name.contains('/') || name.starts_with('.') {
        return None;
    }
    let raw = fs::read_to_string(format!("/sys/class/net/{name}/address")).ok()?;
    let mac = raw.trim().to_ascii_lowercase();
    (mac.len() == 17 && mac != "00:00:00:00:00:00").then_some(mac)
}

pub const BROKER_SOCKETS: [&str; 2] = [
    "/var/run/usp/broker_controller_path",
    "/run/usp/broker_controller_path",
];

/// A DNS server listening on this host, from the kernel's UDP tables: a
/// socket bound to port 53 on loopback or on every address.
fn local_dns() -> Option<SocketAddr> {
    let v4 = fs::read_to_string("/proc/net/udp").unwrap_or_default();
    if listens_on_53(&v4, &["0100007F", "00000000"]) {
        return Some("127.0.0.1:53".parse().unwrap());
    }
    let v6 = fs::read_to_string("/proc/net/udp6").unwrap_or_default();
    if listens_on_53(
        &v6,
        &[
            "00000000000000000000000001000000",
            "00000000000000000000000000000000",
        ],
    ) {
        return Some("[::1]:53".parse().unwrap());
    }
    None
}

/// Whether a /proc/net/udp table has a socket on one of `addrs` port 53.
fn listens_on_53(table: &str, addrs: &[&str]) -> bool {
    table.lines().skip(1).any(|l| {
        l.split_whitespace()
            .nth(1)
            .and_then(|local| local.split_once(':'))
            .is_some_and(|(a, port)| port == "0035" && addrs.contains(&a))
    })
}

/// `resolver` is the configured resolver, if any; it wins over
/// resolv.conf and the gateway.
pub fn discover(resolver: Option<SocketAddr>) -> Vantage {
    let interface = fs::read_to_string("/proc/net/route")
        .ok()
        .and_then(|r| default_route_interface(&r));
    let address = interface
        .as_deref()
        .and_then(|i| match interface_addr(i, libc::AF_INET) {
            Some(IpAddr::V4(a)) => Some(a),
            _ => None,
        });
    let interface_v6 = fs::read_to_string("/proc/net/ipv6_route")
        .ok()
        .and_then(|r| default_route_interface_v6(&r));
    let address_v6 =
        interface_v6
            .as_deref()
            .and_then(|i| match interface_addr(i, libc::AF_INET6) {
                Some(IpAddr::V6(a)) => Some(a),
                _ => None,
            });
    let gateway = fs::read_to_string("/proc/net/route")
        .ok()
        .and_then(|r| default_gateway(&r));
    let gateway_v6 = fs::read_to_string("/proc/net/ipv6_route")
        .ok()
        .and_then(|r| default_gateway_v6(&r));
    let (resolver, resolver_source) = match resolver.map(|r| (Some(r), Some("Config"))) {
        Some(c) => c,
        None => match fs::read_to_string("/etc/resolv.conf")
            .ok()
            .and_then(|c| crate::probe::dns::system_resolver(&c))
        {
            Some(r) => (Some(r), Some("ResolvConf")),
            // An environment sharing the gateway's own network (a
            // container on the host's network) has the gateway's DNS
            // forwarder on this host, while its
            // default gateway is the ISP's next hop, which answers no DNS.
            None => match local_dns() {
                Some(r) => (Some(r), Some("Local")),
                None => match gateway
                    .map(|g| SocketAddr::new(IpAddr::V4(g), 53))
                    .or_else(|| {
                        gateway_v6.map(|mut g| {
                            g.set_port(53);
                            g
                        })
                    }) {
                    Some(r) => (Some(r), Some("Gateway")),
                    None => (None, Some("None")),
                },
            },
        },
    };
    let icmp_method = |f| match crate::probe::icmp::open(f, 0) {
        Some(s) => s.method().as_str(),
        None => "None",
    };
    let icmp = icmp_method(crate::probe::icmp::Family::V4);
    let icmpv6 = icmp_method(crate::probe::icmp::Family::V6);
    let mac = interface.as_deref().and_then(interface_mac);
    Vantage {
        interface,
        mac,
        address,
        address_scope: address.map(scope),
        resolver,
        resolver_source,
        gateway,
        gateway_v6,
        icmp,
        interface_v6,
        address_v6,
        address_v6_scope: address_v6.map(scope_v6),
        icmpv6,
        path_trace: crate::probe::trace::method(),
        usp_broker: BROKER_SOCKETS.iter().any(|p| Path::new(p).exists()),
    }
}

/// The interface of the default route in /proc/net/route.
pub fn default_route_interface(route: &str) -> Option<String> {
    route.lines().skip(1).find_map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        (f.len() > 2 && f[1] == "00000000").then(|| f[0].to_string())
    })
}

/// The next hop of the IPv4 default route in /proc/net/route, whose
/// addresses are hex in host (little-endian) byte order.
pub fn default_gateway(route: &str) -> Option<Ipv4Addr> {
    route.lines().skip(1).find_map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.len() < 3 || f[1] != "00000000" {
            return None;
        }
        let g = u32::from_str_radix(f[2], 16).ok()?;
        (g != 0).then(|| Ipv4Addr::from(g.to_le_bytes()))
    })
}

/// The next hop of the IPv6 default route, with the interface scope a
/// link-local next hop needs.
pub fn default_gateway_v6(route: &str) -> Option<SocketAddr> {
    route.lines().find_map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.len() != 10 || f[1] != "00" || !f[0].chars().all(|c| c == '0') || f[9] == "lo" {
            return None;
        }
        let hop = u128::from_str_radix(f[4], 16).ok()?;
        if hop == 0 {
            return None;
        }
        let ip = Ipv6Addr::from(hop);
        crate::addr::resolve(
            &format!("{ip}%{}", f[9]),
            0,
            crate::config::AddrFamily::Ipv6,
        )
        .or(Some(SocketAddr::new(IpAddr::V6(ip), 0)))
    })
}

/// The interface of the IPv6 default route (`::/0`) in /proc/net/ipv6_route.
pub fn default_route_interface_v6(route: &str) -> Option<String> {
    route.lines().find_map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        let default = f.len() == 10 && f[0].chars().all(|c| c == '0') && f[1] == "00";
        // Skip the unreachable default the kernel keeps on lo.
        (default && f[9] != "lo").then(|| f[9].to_string())
    })
}

/// The interface's first address of a family; for IPv6 the first global
/// or unique local one, never link-local.
fn interface_addr(name: &str, family: i32) -> Option<IpAddr> {
    let mut ifap: *mut libc::ifaddrs = std::ptr::null_mut();
    if unsafe { libc::getifaddrs(&mut ifap) } != 0 {
        return None;
    }
    let mut found = None;
    let mut cur = ifap;
    while !cur.is_null() {
        let ifa = unsafe { &*cur };
        cur = ifa.ifa_next;
        if ifa.ifa_addr.is_null() || unsafe { (*ifa.ifa_addr).sa_family } as i32 != family {
            continue;
        }
        if unsafe { std::ffi::CStr::from_ptr(ifa.ifa_name) }.to_string_lossy() != name {
            continue;
        }
        let ip = if family == libc::AF_INET {
            let sin = unsafe { &*(ifa.ifa_addr as *const libc::sockaddr_in) };
            IpAddr::V4(Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr)))
        } else {
            let sin6 = unsafe { &*(ifa.ifa_addr as *const libc::sockaddr_in6) };
            let v6 = Ipv6Addr::from(sin6.sin6_addr.s6_addr);
            if (v6.segments()[0] & 0xffc0) == 0xfe80 {
                continue;
            }
            IpAddr::V6(v6)
        };
        found = Some(ip);
        break;
    }
    unsafe { libc::freeifaddrs(ifap) };
    found
}

pub fn scope_v6(ip: Ipv6Addr) -> &'static str {
    if (ip.segments()[0] & 0xfe00) == 0xfc00 {
        "ULA"
    } else {
        "Global"
    }
}

pub fn scope(ip: Ipv4Addr) -> &'static str {
    let o = ip.octets();
    let shared = o[0] == 100 && (64..128).contains(&o[1]);
    if ip.is_private() || shared || ip.is_link_local() || ip.is_loopback() {
        "Private"
    } else {
        "Public"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_local_dns_listener() {
        let udp = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode ref pointer drops\n\
   12: 0100007F:0035 00000000:0000 07 00000000:00000000 00:00000000 00000000     0        0 1 2 0 0\n";
        assert!(listens_on_53(udp, &["0100007F", "00000000"]));
        let elsewhere = udp.replace("0100007F:0035", "0101A8C0:0035");
        assert!(
            !listens_on_53(&elsewhere, &["0100007F", "00000000"]),
            "a LAN address is not this host's loopback"
        );
        let other_port = udp.replace(":0035", ":0044");
        assert!(!listens_on_53(&other_port, &["0100007F", "00000000"]));
    }

    #[test]
    fn reads_default_route() {
        let route = "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\n\
                     eth0\t0001A8C0\t00000000\t0001\t0\t0\t0\t00FFFFFF\n\
                     eth1\t00000000\t0101A8C0\t0003\t0\t0\t0\t00000000\n";
        assert_eq!(default_route_interface(route).as_deref(), Some("eth1"));
        assert_eq!(default_gateway(route), Some("192.168.1.1".parse().unwrap()));
        assert_eq!(default_route_interface("Iface\tDestination\n"), None);
    }

    #[test]
    fn reads_default_route_v6() {
        let route = "00000000000000000000000000000000 00 00000000000000000000000000000000 00 00000000000000000000000000000000 ffffffff 00000001 00000000 00200200       lo\n\
                     20010db8000000000000000000000000 40 00000000000000000000000000000000 00 00000000000000000000000000000000 00000100 00000001 00000000 00000001     eth0\n\
                     00000000000000000000000000000000 00 00000000000000000000000000000000 00 fe800000000000000000000000000001 00000400 00000001 00000000 00000003     eth1\n";
        assert_eq!(default_route_interface_v6(route).as_deref(), Some("eth1"));
        let gw = default_gateway_v6(route).unwrap();
        assert_eq!(gw.ip(), "fe80::1".parse::<IpAddr>().unwrap());
        assert_eq!(default_route_interface_v6(""), None);
        assert_eq!(scope_v6("2001:db8::1".parse().unwrap()), "Global");
        assert_eq!(scope_v6("fd00::1".parse().unwrap()), "ULA");
    }

    #[test]
    fn scopes_addresses() {
        assert_eq!(scope("192.168.1.10".parse().unwrap()), "Private");
        assert_eq!(scope("100.70.1.1".parse().unwrap()), "Private");
        assert_eq!(scope("81.2.3.4".parse().unwrap()), "Public");
    }
}

#[cfg(test)]
mod identity_tests {
    use super::interface_mac;

    #[test]
    fn interface_mac_refuses_a_path_for_a_name() {
        assert_eq!(interface_mac("../../etc"), None);
        assert_eq!(interface_mac("lo/x"), None);
    }

    #[test]
    fn loopback_has_no_mac() {
        // Linux reports 00:00:00:00:00:00 for lo.
        assert_eq!(interface_mac("lo"), None);
    }
}
