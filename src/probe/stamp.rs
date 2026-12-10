//! UDP round trips with STAMP (RFC 8762) test packets, unauthenticated
//! mode.
//!
//! A STAMP reflector answers each test packet with the sender's sequence
//! number at offset 24 and its own receive and transmit timestamps, so
//! the time the reflector held the packet comes off the round trip. A
//! plain UDP echo returns the packet as sent, sequence number at offset
//! 0, and is accepted too: the round trip then includes whatever the
//! echo took.

use super::net;
use std::io;
use std::net::{SocketAddr, UdpSocket};
use std::os::fd::AsRawFd;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The STAMP port (RFC 8762 section 4.1), used when a target names none.
pub const PORT: u16 = 862;

/// Unauthenticated test packets are 44 bytes; DataBlockSize can pad them.
const MIN_PACKET: usize = 44;

/// Seconds from the NTP epoch (1900) to the Unix epoch.
const NTP_UNIX: u64 = 2_208_988_800;

fn ntp_now() -> u64 {
    let d = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let frac = (u64::from(d.subsec_nanos()) << 32) / 1_000_000_000;
    ((d.as_secs() + NTP_UNIX) << 32) | frac
}

/// An NTP timestamp difference as a duration; None if it runs backwards.
fn ntp_span(from: u64, to: u64) -> Option<Duration> {
    let d = to.checked_sub(from)?;
    Some(Duration::from_nanos(
        ((d >> 32) * 1_000_000_000) + (((d & 0xffff_ffff) * 1_000_000_000) >> 32),
    ))
}

/// A session-sender test packet (RFC 8762 section 4.2.1): sequence
/// number, timestamp, error estimate, then zeros to `size`.
pub fn packet(seq: u32, size: usize) -> Vec<u8> {
    let mut p = vec![0u8; size.max(MIN_PACKET)];
    p[0..4].copy_from_slice(&seq.to_be_bytes());
    p[4..12].copy_from_slice(&ntp_now().to_be_bytes());
    // Error estimate: S=1 (synchronised clock is not claimed), scale 0,
    // multiplier 1, the RFC's minimal honest value.
    p[12..14].copy_from_slice(&0x0001u16.to_be_bytes());
    p
}

/// What a reply says about test packet `seq`: None if it answers some
/// other packet; otherwise the time the reflector held it, when it is a
/// STAMP reply that says.
pub fn reply_for(reply: &[u8], sent: &[u8], seq: u32) -> Option<Option<Duration>> {
    let seq_at = |o: usize| {
        reply
            .get(o..o + 4)
            .map(|b| u32::from_be_bytes(b.try_into().unwrap()))
    };
    // Reflector packet (RFC 8762 section 4.3.1): its transmit timestamp
    // at 4, its receive timestamp at 16, the sender's sequence at 24.
    if reply.len() >= MIN_PACKET && seq_at(24) == Some(seq) {
        let ts = |o: usize| u64::from_be_bytes(reply[o..o + 8].try_into().unwrap());
        return Some(ntp_span(ts(16), ts(4)));
    }
    if reply == sent {
        return Some(None);
    }
    None
}

pub enum Outcome {
    Answered(Duration),
    Lost,
}

/// Sends test packet `seq` to `dst` and waits up to `timeout` for its
/// reply. Replies to earlier packets that arrive late are discarded.
pub fn probe(
    dst: SocketAddr,
    seq: u32,
    size: usize,
    dscp: u8,
    timeout: Duration,
) -> io::Result<Outcome> {
    let bind: SocketAddr = if dst.is_ipv4() {
        "0.0.0.0:0".parse().unwrap()
    } else {
        "[::]:0".parse().unwrap()
    };
    let s = UdpSocket::bind(bind)?;
    net::set_dscp(s.as_raw_fd(), dst.is_ipv6(), dscp)?;
    s.connect(dst)?;
    let sent = packet(seq, size);
    let start = Instant::now();
    s.send(&sent)?;
    let mut buf = vec![0u8; sent.len().max(MIN_PACKET) + 64];
    loop {
        let left = match timeout.checked_sub(start.elapsed()) {
            Some(l) if !l.is_zero() => l,
            _ => return Ok(Outcome::Lost),
        };
        s.set_read_timeout(Some(left))?;
        let n = match s.recv(&mut buf) {
            Ok(n) => n,
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                return Ok(Outcome::Lost)
            }
            // A port unreachable from the far end arrives as a refused
            // read on a connected socket: no reflector there.
            Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => return Ok(Outcome::Lost),
            Err(e) => return Err(e),
        };
        let rtt = start.elapsed();
        if let Some(held) = reply_for(&buf[..n], &sent, seq) {
            let net = match held {
                Some(h) if h < rtt => rtt - h,
                _ => rtt,
            };
            return Ok(Outcome::Answered(net));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn packet_layout() {
        let p = packet(7, 0);
        assert_eq!(p.len(), 44, "unauthenticated test packets are 44 bytes");
        assert_eq!(&p[0..4], &[0, 0, 0, 7]);
        assert!(p[14..].iter().all(|b| *b == 0));
        assert_eq!(packet(1, 200).len(), 200);
    }

    fn stamp_reply(sent: &[u8], held_ms: u64) -> Vec<u8> {
        let mut r = vec![0u8; 44];
        let rx = ntp_now();
        let tx = rx + (held_ms << 32) / 1000;
        r[4..12].copy_from_slice(&tx.to_be_bytes());
        r[16..24].copy_from_slice(&rx.to_be_bytes());
        r[24..28].copy_from_slice(&sent[0..4]);
        r
    }

    #[test]
    fn matches_stamp_and_echo_replies() {
        let sent = packet(42, 0);
        let r = stamp_reply(&sent, 5);
        let held = reply_for(&r, &sent, 42).unwrap().unwrap();
        assert!(held >= Duration::from_millis(4) && held <= Duration::from_millis(6));
        assert!(reply_for(&r, &sent, 43).is_none(), "another packet's reply");
        assert_eq!(reply_for(&sent, &sent, 42), Some(None), "an echo");
        assert!(reply_for(&sent[..20], &sent, 42).is_none());
    }

    #[test]
    fn ntp_span_converts_fractions() {
        let a = 5u64 << 32;
        let b = (5u64 << 32) + (1u64 << 31);
        assert_eq!(ntp_span(a, b), Some(Duration::from_millis(500)));
        assert_eq!(ntp_span(b, a), None);
    }

    fn reflector(addr: &str, stamp: bool) -> SocketAddr {
        let s = UdpSocket::bind(addr).unwrap();
        let local = s.local_addr().unwrap();
        thread::spawn(move || {
            let mut buf = [0u8; 2048];
            while let Ok((n, from)) = s.recv_from(&mut buf) {
                let reply = if stamp {
                    let mut r = vec![0u8; 44];
                    let now = ntp_now();
                    r[4..12].copy_from_slice(&now.to_be_bytes());
                    r[16..24].copy_from_slice(&now.to_be_bytes());
                    r[24..28].copy_from_slice(&buf[0..4]);
                    r
                } else {
                    buf[..n].to_vec()
                };
                let _ = s.send_to(&reply, from);
            }
        });
        local
    }

    #[test]
    fn round_trips_over_both_families() {
        for (bind, stamp) in [
            ("127.0.0.1:0", true),
            ("127.0.0.1:0", false),
            ("[::1]:0", true),
        ] {
            let Ok(dst) = std::panic::catch_unwind(|| reflector(bind, stamp)) else {
                continue; // no IPv6 loopback here
            };
            match probe(dst, 9, 64, 0, Duration::from_secs(2)).unwrap() {
                Outcome::Answered(rtt) => assert!(rtt < Duration::from_secs(1)),
                Outcome::Lost => panic!("{bind} stamp={stamp}: lost"),
            }
        }
    }

    #[test]
    fn silence_is_loss() {
        // Bound and never read: nothing answers.
        let quiet = UdpSocket::bind("127.0.0.1:0").unwrap();
        let dst = quiet.local_addr().unwrap();
        assert!(matches!(
            probe(dst, 1, 44, 0, Duration::from_millis(200)).unwrap(),
            Outcome::Lost
        ));
    }
}
