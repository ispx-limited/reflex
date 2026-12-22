//! One HTTP/1.1 request over a fresh connection, timed phase by phase:
//! name resolution, TCP connect, TLS handshake, time to first byte and
//! total. It serves the HTTP probe, `HTTPTest()` and the collector push,
//! so the agent carries one client and no HTTP library.
//!
//! HTTPS needs the `tls` feature (rustls with bundled roots); a build
//! without it refuses https:// URLs at configuration.

use crate::addr;
use crate::config::AddrFamily;
use crate::probe::net::{self, Dialled};
use std::io::{self, Read, Write};
use std::net::{IpAddr, TcpStream};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    Http,
    Https,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Url {
    pub scheme: Scheme,
    pub host: String,
    pub port: u16,
    pub path: String,
    /// `user:password` from the URL's userinfo, sent as HTTP Basic
    /// credentials. Never logged or reported.
    pub auth: Option<String>,
}

/// A URL without its userinfo, for anything shown or reported.
pub fn without_userinfo(url: &str) -> String {
    match url.split_once("://") {
        Some((scheme, rest)) => {
            let end = rest.find(['/', '?']).unwrap_or(rest.len());
            match rest[..end].rfind('@') {
                Some(at) => format!("{scheme}://{}", &rest[at + 1..]),
                None => url.to_string(),
            }
        }
        None => url.to_string(),
    }
}

fn base64(input: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for c in input.chunks(3) {
        let n = u32::from(c[0]) << 16
            | u32::from(*c.get(1).unwrap_or(&0)) << 8
            | u32::from(*c.get(2).unwrap_or(&0));
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// Userinfo with its percent-escapes resolved: a password may hold any
/// character, and a URL can only carry it escaped.
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        match (
            b[i],
            b.get(i + 1).copied().and_then(hex),
            b.get(i + 2).copied().and_then(hex),
        ) {
            (b'%', Some(h), Some(l)) => {
                out.push((h * 16 + l) as u8);
                i += 3;
            }
            (c, _, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn parse_url(url: &str) -> Result<Url, String> {
    let (scheme, rest) = if let Some(r) = url.strip_prefix("http://") {
        (Scheme::Http, r)
    } else if let Some(r) = url.strip_prefix("https://") {
        if !cfg!(feature = "tls") {
            return Err("https:// needs a build with TLS".into());
        }
        (Scheme::Https, r)
    } else {
        return Err("URL must start with http:// or https://".into());
    };
    let default = if scheme == Scheme::Http { 80 } else { 443 };
    let (authority, path) = match rest.find(['/', '?']) {
        Some(i) if rest.as_bytes()[i] == b'/' => (&rest[..i], rest[i..].to_string()),
        Some(i) => (&rest[..i], format!("/{}", &rest[i..])),
        None => (rest, "/".to_string()),
    };
    let (auth, authority) = match authority.rsplit_once('@') {
        Some((a, h)) if !a.is_empty() => (Some(percent_decode(a)), h),
        Some(_) => return Err("empty userinfo".into()),
        None => (None, authority),
    };
    // An IPv6 literal is bracketed: [2001:db8::1]:8080.
    let (host, port) = if let Some(v6) = authority.strip_prefix('[') {
        let (h, rest) = v6.split_once(']').ok_or("unclosed [")?;
        match rest.strip_prefix(':') {
            Some(p) => (h, p.parse::<u16>().map_err(|_| "bad port")?),
            None if rest.is_empty() => (h, default),
            None => return Err("bad authority".into()),
        }
    } else {
        match authority.rsplit_once(':') {
            Some((h, p)) => (h, p.parse::<u16>().map_err(|_| "bad port")?),
            None => (authority, default),
        }
    };
    if host.is_empty() {
        return Err("no host".into());
    }
    Ok(Url {
        scheme,
        host: host.into(),
        port,
        path,
        auth,
    })
}

impl Url {
    /// The Host header: bracketed for IPv6, port only when not the default.
    pub fn host_header(&self) -> String {
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        let default = if self.scheme == Scheme::Http { 80 } else { 443 };
        if self.port == default {
            host
        } else {
            format!("{host}:{}", self.port)
        }
    }
}

/// What one request took. Phases not reached are zero.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Phases {
    /// The address the request went to.
    pub addr: Option<IpAddr>,
    pub dns: Duration,
    pub connect: Duration,
    pub tls: Duration,
    pub ttfb: Duration,
    pub total: Duration,
    pub status: u16,
    /// Response bytes, headers included.
    pub bytes: u64,
}

/// Why a request did not complete, in `HTTPTest()`'s Status words, and
/// the phases it got through.
#[derive(Debug)]
pub struct Failed {
    pub status: &'static str,
    pub detail: String,
    pub phases: Phases,
}

fn failed(status: &'static str, detail: impl ToString, phases: Phases) -> Box<Failed> {
    Box::new(Failed {
        status,
        detail: detail.to_string(),
        phases,
    })
}

fn io_status(e: &io::Error) -> &'static str {
    match e.kind() {
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => "Error_Timeout",
        _ => match e.raw_os_error() {
            Some(libc::EHOSTUNREACH) | Some(libc::ENETUNREACH) => "Error_NoRouteToHost",
            _ => "Error_Other",
        },
    }
}

pub struct Request<'a> {
    pub method: &'a str,
    /// Extra header lines, each ending in CRLF.
    pub headers: &'a str,
    pub body: &'a [u8],
    /// A request to the collector: verified against the operator's CA
    /// when the configuration file gives one (`set_collector_ca`).
    #[cfg_attr(not(feature = "tls"), allow(dead_code))]
    pub collector: bool,
}

pub const GET: Request<'static> = Request {
    method: "GET",
    headers: "",
    body: &[],
    collector: false,
};

enum Conn {
    Plain(TcpStream),
    #[cfg(feature = "tls")]
    Tls(Box<rustls::StreamOwned<rustls::ClientConnection, TcpStream>>),
}

impl Read for Conn {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Conn::Plain(s) => s.read(buf),
            #[cfg(feature = "tls")]
            Conn::Tls(s) => match s.read(buf) {
                // Many servers close without close_notify after a
                // Connection: close response; the response is complete.
                Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Ok(0),
                r => r,
            },
        }
    }
}

impl Write for Conn {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Conn::Plain(s) => s.write(buf),
            #[cfg(feature = "tls")]
            Conn::Tls(s) => s.write(buf),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match self {
            Conn::Plain(s) => s.flush(),
            #[cfg(feature = "tls")]
            Conn::Tls(s) => s.flush(),
        }
    }
}

#[cfg(feature = "tls")]
fn tls_config() -> std::sync::Arc<rustls::ClientConfig> {
    use std::sync::{Arc, OnceLock};
    static CONFIG: OnceLock<Arc<rustls::ClientConfig>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let roots = rustls::RootCertStore {
                roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
            };
            // ring rather than aws-lc: aws-lc needs cmake to cross-build
            // and costs about twice the binary, for post-quantum key
            // exchange a latency probe has no use for. rustls marks ring's
            // provider deprecated for that reason alone.
            #[allow(deprecated)]
            let provider = rustls::crypto::ring::default_provider();
            Arc::new(
                rustls::ClientConfig::builder_with_provider(Arc::new(provider))
                    .with_safe_default_protocol_versions()
                    .expect("ring supports the default versions")
                    .with_root_certificates(roots)
                    .with_no_client_auth(),
            )
        })
        .clone()
}

#[cfg(feature = "tls")]
static COLLECTOR_CONFIG: std::sync::OnceLock<std::sync::Arc<rustls::ClientConfig>> =
    std::sync::OnceLock::new();

/// Trusts the PEM certificates in `pem`, and nothing else, for requests
/// marked `collector`. Called once at start, from the configuration file.
#[cfg(feature = "tls")]
pub fn set_collector_ca(pem: &str) -> Result<(), String> {
    use rustls::pki_types::pem::PemObject;
    let mut roots = rustls::RootCertStore::empty();
    for cert in rustls::pki_types::CertificateDer::pem_slice_iter(pem.as_bytes()) {
        let cert = cert.map_err(|e| format!("CollectorCA: {e}"))?;
        roots.add(cert).map_err(|e| format!("CollectorCA: {e}"))?;
    }
    if roots.is_empty() {
        return Err("CollectorCA holds no certificate".into());
    }
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let config = rustls::ClientConfig::builder_with_provider(std::sync::Arc::new(provider))
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("CollectorCA: {e}"))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    COLLECTOR_CONFIG
        .set(std::sync::Arc::new(config))
        .map_err(|_| "CollectorCA is set once".to_string())
}

#[cfg(not(feature = "tls"))]
pub fn set_collector_ca(_pem: &str) -> Result<(), String> {
    Err("CollectorCA needs a build with TLS".into())
}

/// Sends `req` to `url` over `family` and reads the whole response,
/// within `timeout` overall. The response body is counted and dropped.
pub fn fetch(
    url: &Url,
    family: AddrFamily,
    dscp: u8,
    timeout: Duration,
    req: &Request,
) -> Result<Phases, Box<Failed>> {
    exchange(url, family, dscp, timeout, req, None)
}

/// The most of a response body `fetch_body` keeps.
const KEEP_MAX: usize = 256 * 1024;

/// `fetch`, returning the status and the response body, for the few
/// requests whose answer the agent reads.
pub fn fetch_body(
    url: &Url,
    timeout: Duration,
    req: &Request,
) -> Result<(u16, Vec<u8>), Box<Failed>> {
    let mut body = Vec::new();
    let p = exchange(url, AddrFamily::Any, 0, timeout, req, Some(&mut body))?;
    Ok((p.status, body))
}

fn exchange(
    url: &Url,
    family: AddrFamily,
    dscp: u8,
    timeout: Duration,
    req: &Request,
    mut keep: Option<&mut Vec<u8>>,
) -> Result<Phases, Box<Failed>> {
    let start = Instant::now();
    let mut p = Phases::default();
    // What remains of the overall budget, never zero: a zero timeout on
    // a socket means none at all.
    let left = || {
        timeout
            .saturating_sub(start.elapsed())
            .max(Duration::from_millis(1))
    };

    let literal = url.host.parse::<IpAddr>().is_ok();
    let Some(dst) = addr::resolve(&url.host, url.port, family) else {
        return Err(failed("Error_CannotResolveHostName", &url.host, p));
    };
    if !literal {
        p.dns = start.elapsed();
    }
    let ip = Some(dst.ip());
    p.addr = ip;

    let sock = match net::tcp_stream(dst, dscp, left()) {
        Ok(Dialled::Connected(rtt, s)) => {
            p.connect = rtt;
            s
        }
        Ok(Dialled::Refused(_)) => return Err(failed("Error_Other", "connection refused", p)),
        Ok(Dialled::TimedOut) => return Err(failed("Error_Timeout", "connect timed out", p)),
        Err(e) => return Err(failed(io_status(&e), e, p)),
    };
    let set_deadline = |s: &TcpStream| {
        let l = left();
        let _ = s.set_read_timeout(Some(l));
        let _ = s.set_write_timeout(Some(l));
    };
    set_deadline(&sock);

    let mut conn = match url.scheme {
        Scheme::Http => Conn::Plain(sock),
        #[cfg(feature = "tls")]
        Scheme::Https => {
            let name = match rustls::pki_types::ServerName::try_from(url.host.clone()) {
                Ok(n) => n,
                Err(e) => return Err(failed("Error_TLS", e, p)),
            };
            let config = match COLLECTOR_CONFIG.get() {
                Some(c) if req.collector => c.clone(),
                _ => tls_config(),
            };
            let mut c = match rustls::ClientConnection::new(config, name) {
                Ok(c) => c,
                Err(e) => return Err(failed("Error_TLS", e, p)),
            };
            let mut s = sock;
            let t = Instant::now();
            while c.is_handshaking() {
                if let Err(e) = c.complete_io(&mut s) {
                    let status = if e.kind() == io::ErrorKind::InvalidData {
                        "Error_TLS"
                    } else {
                        io_status(&e)
                    };
                    return Err(failed(status, e, p));
                }
            }
            p.tls = t.elapsed();
            set_deadline(&s);
            Conn::Tls(Box::new(rustls::StreamOwned::new(c, s)))
        }
        #[cfg(not(feature = "tls"))]
        Scheme::Https => return Err(failed("Error_TLS", "no TLS in this build", p)),
    };

    // The URL's own credentials, unless the request brings its own.
    let basic = match &url.auth {
        Some(a) if !req.headers.contains("Authorization:") => {
            format!("Authorization: Basic {}\r\n", base64(a.as_bytes()))
        }
        _ => String::new(),
    };
    let head = format!(
        "{} {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: reflex/{}\r\nAccept: */*\r\n{}{}{}Connection: close\r\n\r\n",
        req.method,
        url.path,
        url.host_header(),
        env!("CARGO_PKG_VERSION"),
        req.headers,
        basic,
        if req.body.is_empty() && req.method == "GET" {
            String::new()
        } else {
            format!("Content-Length: {}\r\n", req.body.len())
        },
    );
    let sent = (|| {
        conn.write_all(head.as_bytes())?;
        conn.write_all(req.body)?;
        conn.flush()
    })();
    if let Err(e) = sent {
        return Err(failed(io_status(&e), e, p));
    }
    let asked = Instant::now();

    // Read the head, then the body by Content-Length or to the close.
    let mut buf = [0u8; 4096];
    let mut head_bytes: Vec<u8> = Vec::new();
    let mut body_left: Option<u64> = None;
    let mut in_head = true;
    loop {
        let n = match conn.read(&mut buf) {
            Ok(n) => n,
            Err(e) => return Err(failed(io_status(&e), e, p)),
        };
        if n == 0 {
            break;
        }
        if p.bytes == 0 {
            p.ttfb = asked.elapsed();
        }
        p.bytes += n as u64;
        if in_head {
            head_bytes.extend_from_slice(&buf[..n]);
            if let Some(end) = find(&head_bytes, b"\r\n\r\n") {
                in_head = false;
                let text = String::from_utf8_lossy(&head_bytes[..end]).into_owned();
                p.status = text
                    .split_whitespace()
                    .nth(1)
                    .and_then(|c| c.parse().ok())
                    .unwrap_or(0);
                body_left = text.lines().find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    k.eq_ignore_ascii_case("content-length")
                        .then(|| v.trim().parse::<u64>().ok())
                        .flatten()
                });
                if req.method == "HEAD" || p.status == 204 || p.status == 304 {
                    body_left = Some(0);
                }
                if let Some(k) = keep.as_deref_mut() {
                    k.extend_from_slice(&head_bytes[end + 4..]);
                }
                let already = (head_bytes.len() - end - 4) as u64;
                if let Some(l) = body_left.as_mut() {
                    *l = l.saturating_sub(already);
                }
                head_bytes = Vec::new();
            } else if head_bytes.len() > 64 * 1024 {
                return Err(failed("Error_Other", "response head too large", p));
            }
        } else {
            if let Some(k) = keep.as_deref_mut() {
                if k.len() < KEEP_MAX {
                    k.extend_from_slice(&buf[..n]);
                }
            }
            if let Some(l) = body_left.as_mut() {
                *l = l.saturating_sub(n as u64);
            }
        }
        if !in_head && body_left == Some(0) {
            break;
        }
    }
    p.total = start.elapsed();
    if in_head {
        return Err(failed("Error_Other", "no response", p));
    }
    Ok(p)
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{SocketAddr, TcpListener};
    use std::thread;

    #[test]
    fn parses_urls() {
        let u = parse_url("http://c.example:8080/r/x?y=1").unwrap();
        assert_eq!(
            (u.scheme, u.host.as_str(), u.port, u.path.as_str()),
            (Scheme::Http, "c.example", 8080, "/r/x?y=1")
        );
        assert_eq!(parse_url("http://c").unwrap().path, "/");
        assert_eq!(parse_url("http://c?q").unwrap().path, "/?q");
        let v6 = parse_url("http://[2001:db8::1]:8080/in").unwrap();
        assert_eq!(v6.host_header(), "[2001:db8::1]:8080");
        assert_eq!(parse_url("http://[::1]/").unwrap().host_header(), "[::1]");
        assert!(parse_url("ftp://c/").is_err());
        assert!(parse_url("http://[::1/").is_err());
        assert!(parse_url("http://:80/").is_err());
        let a = parse_url("http://dev1:s3:cr@h:81/r").unwrap();
        assert_eq!(
            (a.auth.as_deref(), a.host.as_str(), a.port),
            (Some("dev1:s3:cr"), "h", 81)
        );
        assert!(parse_url("http://@h/").is_err());
        assert_eq!(
            parse_url("http://d:p%40ss%2Fw@h/").unwrap().auth.as_deref(),
            Some("d:p@ss/w")
        );
        assert_eq!(without_userinfo("https://u:p@h:81/r?x"), "https://h:81/r?x");
        assert_eq!(without_userinfo("http://h/a@b"), "http://h/a@b");
        assert_eq!(base64(b"dev1:s3cr"), "ZGV2MTpzM2Ny");
        assert_eq!(base64(b"a"), "YQ==");
        assert_eq!(base64(b"ab"), "YWI=");
        if cfg!(feature = "tls") {
            let s = parse_url("https://c.example/").unwrap();
            assert_eq!((s.scheme, s.port), (Scheme::Https, 443));
            assert_eq!(s.host_header(), "c.example");
        }
    }

    fn serve(addr: &str, response: &'static [u8], delay: Duration) -> SocketAddr {
        let l = TcpListener::bind(addr).unwrap();
        let a = l.local_addr().unwrap();
        thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap();
            let mut b = [0u8; 1024];
            let _ = c.read(&mut b);
            thread::sleep(delay);
            let _ = c.write_all(response);
        });
        a
    }

    #[test]
    fn sends_url_credentials_as_basic_unless_the_request_has_its_own() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let a = l.local_addr().unwrap();
        let seen = thread::spawn(move || {
            let mut got = Vec::new();
            for _ in 0..2 {
                let (mut c, _) = l.accept().unwrap();
                let mut b = [0u8; 2048];
                let n = c.read(&mut b).unwrap();
                got.push(String::from_utf8_lossy(&b[..n]).into_owned());
                let _ = c.write_all(b"HTTP/1.1 204 No Content\r\n\r\n");
            }
            got
        });
        let url = parse_url(&format!("http://dev1:s3cr@{a}/r")).unwrap();
        fetch(&url, AddrFamily::Any, 0, Duration::from_secs(3), &GET).unwrap();
        let own = Request {
            method: "GET",
            headers: "Authorization: Bearer t\r\n",
            body: &[],
            collector: false,
        };
        fetch(&url, AddrFamily::Any, 0, Duration::from_secs(3), &own).unwrap();
        let got = seen.join().unwrap();
        assert!(got[0].contains("Authorization: Basic ZGV2MTpzM2Ny\r\n"));
        assert!(
            !got[0].contains("s3cr"),
            "the password is never sent in clear or in the path"
        );
        assert!(got[1].contains("Authorization: Bearer t\r\n") && !got[1].contains("Basic"));
    }

    #[test]
    fn times_a_plain_fetch_over_both_families() {
        for addr in ["127.0.0.1:0", "[::1]:0"] {
            let Ok(a) = std::panic::catch_unwind(|| {
                serve(
                    addr,
                    b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello",
                    Duration::from_millis(30),
                )
            }) else {
                continue;
            };
            let url = parse_url(&format!("http://{a}/")).unwrap();
            let p = fetch(&url, AddrFamily::Any, 0, Duration::from_secs(3), &GET).unwrap();
            assert_eq!(p.status, 200);
            assert_eq!(p.bytes, 43);
            assert_eq!(p.dns, Duration::ZERO, "a literal needs no resolution");
            assert!(p.ttfb >= Duration::from_millis(30));
            assert!(p.total >= p.ttfb);
        }
    }

    #[test]
    fn reads_to_the_close_without_a_length_and_reports_errors() {
        let a = serve(
            "127.0.0.1:0",
            b"HTTP/1.1 503 Busy\r\n\r\nlater",
            Duration::ZERO,
        );
        let p = fetch(
            &parse_url(&format!("http://{a}/")).unwrap(),
            AddrFamily::Any,
            0,
            Duration::from_secs(3),
            &GET,
        )
        .unwrap();
        assert_eq!((p.status, p.bytes), (503, 26));

        let quiet = TcpListener::bind("127.0.0.1:0").unwrap();
        let q = quiet.local_addr().unwrap();
        let f = fetch(
            &parse_url(&format!("http://{q}/")).unwrap(),
            AddrFamily::Any,
            0,
            Duration::from_millis(300),
            &GET,
        )
        .unwrap_err();
        assert_eq!(f.status, "Error_Timeout");

        drop(quiet);
        let f = fetch(
            &parse_url(&format!("http://{q}/")).unwrap(),
            AddrFamily::Any,
            0,
            Duration::from_secs(1),
            &GET,
        )
        .unwrap_err();
        assert_eq!(f.status, "Error_Other");
    }
}

#[cfg(all(test, feature = "tls"))]
mod collector_ca_tests {
    #[test]
    fn a_ca_that_is_not_one_is_refused() {
        assert!(super::set_collector_ca("")
            .unwrap_err()
            .contains("no certificate"));
        assert!(super::set_collector_ca("not pem at all")
            .unwrap_err()
            .contains("no certificate"));
        let broken = "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n";
        assert!(super::set_collector_ca(broken).is_err());
    }
}
