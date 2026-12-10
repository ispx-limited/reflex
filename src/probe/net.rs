//! Socket options and a connect that probes need and std does not offer:
//! DSCP on a socket before it sends, and a timed TCP connect on a socket
//! that already carries it.

use std::io;
use std::mem;
use std::net::{SocketAddr, TcpStream};
use std::os::fd::FromRawFd;
use std::time::{Duration, Instant};

/// Marks a socket's packets with a DSCP codepoint (0 leaves it alone).
pub fn set_dscp(fd: i32, v6: bool, dscp: u8) -> io::Result<()> {
    if dscp == 0 {
        return Ok(());
    }
    let tos: libc::c_int = (dscp as libc::c_int) << 2;
    let (level, opt) = if v6 {
        (libc::IPPROTO_IPV6, libc::IPV6_TCLASS)
    } else {
        (libc::IPPROTO_IP, libc::IP_TOS)
    };
    let r = unsafe {
        libc::setsockopt(
            fd,
            level,
            opt,
            (&tos as *const libc::c_int).cast(),
            mem::size_of::<libc::c_int>() as u32,
        )
    };
    if r < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub fn sockaddr(dst: SocketAddr) -> (libc::sockaddr_storage, u32) {
    let mut s: libc::sockaddr_storage = unsafe { mem::zeroed() };
    match dst {
        SocketAddr::V4(d) => {
            let a = unsafe {
                &mut *(&mut s as *mut libc::sockaddr_storage).cast::<libc::sockaddr_in>()
            };
            a.sin_family = libc::AF_INET as libc::sa_family_t;
            a.sin_port = d.port().to_be();
            a.sin_addr.s_addr = u32::from(*d.ip()).to_be();
            (s, mem::size_of::<libc::sockaddr_in>() as u32)
        }
        SocketAddr::V6(d) => {
            let a = unsafe {
                &mut *(&mut s as *mut libc::sockaddr_storage).cast::<libc::sockaddr_in6>()
            };
            a.sin6_family = libc::AF_INET6 as libc::sa_family_t;
            a.sin6_port = d.port().to_be();
            a.sin6_addr.s6_addr = d.ip().octets();
            a.sin6_scope_id = d.scope_id();
            (s, mem::size_of::<libc::sockaddr_in6>() as u32)
        }
    }
}

pub enum Connect {
    /// Established, or refused: either way the far end answered.
    Answered(Duration),
    TimedOut,
}

/// A TCP connect with DSCP set before the SYN, timed to the far end's
/// answer.
pub fn tcp_connect(dst: SocketAddr, dscp: u8, timeout: Duration) -> io::Result<Connect> {
    Ok(match tcp_stream(dst, dscp, timeout)? {
        Dialled::Connected(rtt, _) | Dialled::Refused(rtt) => Connect::Answered(rtt),
        Dialled::TimedOut => Connect::TimedOut,
    })
}

pub enum Dialled {
    /// Established, with how long the handshake took; the stream is
    /// blocking and keeps the socket's DSCP.
    Connected(Duration, TcpStream),
    Refused(Duration),
    TimedOut,
}

/// A timed TCP connect that keeps the connection, for probes that go on
/// to use it.
pub fn tcp_stream(dst: SocketAddr, dscp: u8, timeout: Duration) -> io::Result<Dialled> {
    let domain = if dst.is_ipv4() {
        libc::AF_INET
    } else {
        libc::AF_INET6
    };
    let fd = unsafe {
        libc::socket(
            domain,
            libc::SOCK_STREAM | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC,
            0,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // Owned from here, so every early return closes it.
    let sock = unsafe { TcpStream::from_raw_fd(fd) };
    set_dscp(fd, dst.is_ipv6(), dscp)?;
    let (addr, len) = sockaddr(dst);
    let start = Instant::now();
    let r = unsafe { libc::connect(fd, (&addr as *const libc::sockaddr_storage).cast(), len) };
    if r < 0 {
        let e = io::Error::last_os_error();
        if e.raw_os_error() != Some(libc::EINPROGRESS) {
            return refused_or(e, start);
        }
    }
    let mut pfd = libc::pollfd {
        fd,
        events: libc::POLLOUT,
        revents: 0,
    };
    loop {
        let left = timeout.saturating_sub(start.elapsed());
        if left.is_zero() {
            return Ok(Dialled::TimedOut);
        }
        let n = unsafe { libc::poll(&mut pfd, 1, left.as_millis().max(1) as i32) };
        if n < 0 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e);
        }
        if n == 0 {
            return Ok(Dialled::TimedOut);
        }
        break;
    }
    let mut err: libc::c_int = 0;
    let mut elen = mem::size_of::<libc::c_int>() as u32;
    unsafe {
        libc::getsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_ERROR,
            (&mut err as *mut libc::c_int).cast(),
            &mut elen,
        )
    };
    if err != 0 {
        return refused_or(io::Error::from_raw_os_error(err), start);
    }
    let rtt = start.elapsed();
    sock.set_nonblocking(false)?;
    Ok(Dialled::Connected(rtt, sock))
}

fn refused_or(e: io::Error, start: Instant) -> io::Result<Dialled> {
    if e.kind() == io::ErrorKind::ConnectionRefused {
        Ok(Dialled::Refused(start.elapsed()))
    } else {
        Err(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn connects_refuses_and_marks() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let open = l.local_addr().unwrap();
        assert!(matches!(
            tcp_connect(open, 46, Duration::from_secs(2)).unwrap(),
            Connect::Answered(_)
        ));
        drop(l);
        assert!(
            matches!(
                tcp_connect(open, 0, Duration::from_secs(2)).unwrap(),
                Connect::Answered(_)
            ),
            "a refusal is an answer"
        );
        if let Ok(l6) = TcpListener::bind("[::1]:0") {
            let a = l6.local_addr().unwrap();
            assert!(matches!(
                tcp_connect(a, 10, Duration::from_secs(2)).unwrap(),
                Connect::Answered(_)
            ));
        }
    }
}
