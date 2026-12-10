//! DNS timing: one A query over UDP to a resolver, measuring the time to
//! an answer with the same id. NOERROR and NXDOMAIN are both answers;
//! SERVFAIL and REFUSED are answers that report a failure, and count as
//! errors in the result, not loss.

use std::io;
use std::net::{SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

use crate::config::{AddrFamily, Record};

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Answer { rtt: Duration, rcode: u8 },
    Lost,
}

pub fn query(
    resolver: SocketAddr,
    name: &str,
    record: Record,
    id: u16,
    dscp: u8,
    timeout: Duration,
) -> io::Result<Outcome> {
    Ok(match exchange(resolver, name, record, id, dscp, timeout)? {
        Some((rtt, reply)) => Outcome::Answer {
            rtt,
            rcode: reply[3] & 0x0f,
        },
        None => Outcome::Lost,
    })
}

/// Resolves `name` to addresses of one record type through `resolver`,
/// for environments with no usable system resolver configuration.
pub fn lookup(
    resolver: SocketAddr,
    name: &str,
    record: Record,
    timeout: Duration,
) -> Vec<std::net::IpAddr> {
    let id = (crate::rand_seed() & 0xffff) as u16;
    match exchange(resolver, name, record, id, 0, timeout) {
        Ok(Some((_, reply))) => answer_addresses(&reply),
        _ => Vec::new(),
    }
}

/// Sends one query and waits for the matching reply.
fn exchange(
    resolver: SocketAddr,
    name: &str,
    record: Record,
    id: u16,
    dscp: u8,
    timeout: Duration,
) -> io::Result<Option<(Duration, Vec<u8>)>> {
    let bind: SocketAddr = if resolver.is_ipv4() {
        "0.0.0.0:0"
    } else {
        "[::]:0"
    }
    .parse()
    .unwrap();
    let sock = UdpSocket::bind(bind)?;
    {
        use std::os::fd::AsRawFd;
        super::net::set_dscp(sock.as_raw_fd(), resolver.is_ipv6(), dscp)?;
    }
    sock.connect(resolver)?;
    let msg = encode_query(id, name, record)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "bad name"))?;
    let start = Instant::now();
    sock.send(&msg)?;
    let mut buf = [0u8; 512];
    loop {
        let left = match timeout.checked_sub(start.elapsed()) {
            Some(d) if !d.is_zero() => d,
            _ => return Ok(None),
        };
        sock.set_read_timeout(Some(left))?;
        match sock.recv(&mut buf) {
            Ok(n) => {
                if answer_rcode(&buf[..n], id).is_some() {
                    return Ok(Some((start.elapsed(), buf[..n].to_vec())));
                }
            }
            Err(e)
                if e.kind() == io::ErrorKind::WouldBlock || e.kind() == io::ErrorKind::TimedOut =>
            {
                return Ok(None)
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
}

/// Skips a possibly compressed name, returning the offset after it.
fn skip_name(msg: &[u8], mut i: usize) -> Option<usize> {
    loop {
        let len = *msg.get(i)? as usize;
        if len == 0 {
            return Some(i + 1);
        }
        if len & 0xc0 == 0xc0 {
            return Some(i + 2);
        }
        i += 1 + len;
    }
}

/// The A and AAAA addresses in a reply's answer section.
fn answer_addresses(msg: &[u8]) -> Vec<std::net::IpAddr> {
    let mut out = Vec::new();
    if msg.len() < 12 {
        return out;
    }
    let qd = u16::from_be_bytes([msg[4], msg[5]]);
    let an = u16::from_be_bytes([msg[6], msg[7]]);
    let mut i = 12;
    for _ in 0..qd {
        match skip_name(msg, i) {
            Some(n) => i = n + 4,
            None => return out,
        }
    }
    for _ in 0..an {
        let Some(n) = skip_name(msg, i) else { break };
        let Some(h) = msg.get(n..n + 10) else { break };
        let ty = u16::from_be_bytes([h[0], h[1]]);
        let len = u16::from_be_bytes([h[8], h[9]]) as usize;
        let Some(data) = msg.get(n + 10..n + 10 + len) else {
            break;
        };
        match (ty, len) {
            (1, 4) => out.push(std::net::IpAddr::from(<[u8; 4]>::try_from(data).unwrap())),
            (28, 16) => out.push(std::net::IpAddr::from(<[u8; 16]>::try_from(data).unwrap())),
            _ => {}
        }
        i = n + 10 + len;
    }
    out
}

/// A standard query for `name`, class IN, recursion desired.
pub fn encode_query(id: u16, name: &str, record: Record) -> Option<Vec<u8>> {
    let mut m = Vec::with_capacity(17 + name.len());
    m.extend_from_slice(&id.to_be_bytes());
    m.extend_from_slice(&[0x01, 0x00, 0, 1, 0, 0, 0, 0, 0, 0]);
    for label in name.trim_end_matches('.').split('.') {
        if label.is_empty() || label.len() > 63 {
            return None;
        }
        m.push(label.len() as u8);
        m.extend_from_slice(label.as_bytes());
    }
    let qtype: u8 = match record {
        Record::A => 1,
        Record::Aaaa => 28,
    };
    m.extend_from_slice(&[0, 0, qtype, 0, 1]);
    if m.len() > 512 {
        return None;
    }
    Some(m)
}

/// The response code of a reply to query `id`, or None if this is not one.
fn answer_rcode(msg: &[u8], id: u16) -> Option<u8> {
    if msg.len() < 12 || u16::from_be_bytes([msg[0], msg[1]]) != id || msg[2] & 0x80 == 0 {
        return None;
    }
    Some(msg[3] & 0x0f)
}

/// The first nameserver in a resolv.conf, IPv4 or IPv6, keeping the
/// interface scope of a link-local one.
pub fn system_resolver(resolv_conf: &str) -> Option<SocketAddr> {
    resolv_conf.lines().find_map(|l| {
        let mut f = l.split_whitespace();
        if f.next()? != "nameserver" {
            return None;
        }
        crate::addr::resolve(f.next()?, 53, AddrFamily::Any)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_a_query() {
        let q = encode_query(0xabcd, "example.com", Record::A).unwrap();
        assert_eq!(&q[..4], &[0xab, 0xcd, 0x01, 0x00]);
        assert_eq!(&q[12..], b"\x07example\x03com\x00\x00\x01\x00\x01");
        assert!(encode_query(1, "a..b", Record::A).is_none());
        let aaaa = encode_query(1, "a.b", Record::Aaaa).unwrap();
        assert_eq!(&aaaa[aaaa.len() - 4..], &[0, 28, 0, 1]);
    }

    #[test]
    fn reads_reply_rcode() {
        let mut r = encode_query(5, "a.b", Record::A).unwrap();
        assert_eq!(answer_rcode(&r, 5), None, "a query is not a reply");
        r[2] |= 0x80;
        r[3] = 0x83;
        assert_eq!(answer_rcode(&r, 5), Some(3));
        assert_eq!(answer_rcode(&r, 6), None);
    }

    #[test]
    fn reads_answer_addresses() {
        // Reply for a.b: a CNAME (skipped) then A 192.0.2.5, names compressed.
        let mut r = encode_query(9, "a.b", Record::A).unwrap();
        r[2] |= 0x80;
        r[7] = 3;
        r.extend_from_slice(&[0xc0, 12, 0, 5, 0, 1, 0, 0, 0, 60, 0, 2, 0xc0, 12]);
        r.extend_from_slice(&[0xc0, 12, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4, 192, 0, 2, 5]);
        r.extend_from_slice(&[0xc0, 12, 0, 28, 0, 1, 0, 0, 0, 60, 0, 16]);
        r.extend_from_slice(
            &"2001:db8::5"
                .parse::<std::net::Ipv6Addr>()
                .unwrap()
                .octets(),
        );
        let got = answer_addresses(&r);
        assert_eq!(
            got,
            vec![
                "192.0.2.5".parse::<std::net::IpAddr>().unwrap(),
                "2001:db8::5".parse().unwrap()
            ]
        );
        assert!(
            answer_addresses(&r[..20]).is_empty(),
            "truncated replies yield nothing"
        );
    }

    #[test]
    fn finds_system_resolver() {
        let conf = "# comment\nsearch lan\nnameserver 192.168.1.1\nnameserver 8.8.8.8\n";
        assert_eq!(
            system_resolver(conf),
            Some("192.168.1.1:53".parse().unwrap())
        );
        assert_eq!(
            system_resolver("nameserver 2001:db8::53\n"),
            Some("[2001:db8::53]:53".parse().unwrap())
        );
        match system_resolver("nameserver fe80::1%lo\n") {
            Some(SocketAddr::V6(a)) => assert!(a.scope_id() > 0),
            other => panic!("{other:?}"),
        }
        assert_eq!(system_resolver(""), None);
    }
}
