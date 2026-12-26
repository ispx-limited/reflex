//! `reflex receive`: the ISP's side of the script. A gateway that can run
//! only the script sends its commands' raw output, a cpecontainers report.
//! This parses it with the packs the agent uses, and posts what comes out
//! to the collector as the agent's own report, so a collector does not
//! need to know which of the two a gateway runs.
//!
//! It keeps no credentials. Each gateway's own goes on to the collector as
//! it came, and the collector's answer goes back, so a report the
//! collector did not take is one the gateway sends again.

use crate::config::AddrFamily;
use crate::pack::runner::{Pack, Runner};
use crate::report::ROOT;
use crate::web;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The most of a request kept, as sent and once decompressed.
const BODY_MAX: usize = 4 * 1024 * 1024;
const REPORT_MAX: usize = 16 * 1024 * 1024;
const HEAD_MAX: u64 = 16 * 1024;
/// Requests answered at once; more are told to come back.
const BUSY: usize = 256;
/// How long a gateway that stopped reporting is remembered.
const FORGET: Duration = Duration::from_secs(86_400);

/// One item of a report: its ID, exit status and output.
#[derive(Debug, PartialEq)]
pub struct Section {
    id: String,
    exit: i32,
    output: String,
}

/// A cpecontainers report, version 1.
#[derive(Debug, Default, PartialEq)]
pub struct Report {
    version: String,
    device: String,
    end: u64,
    /// Every item the gateway collects, whether or not it was due.
    items: Vec<String>,
    sections: Vec<Section>,
}

pub fn parse(mut raw: &[u8]) -> Result<Report, String> {
    let mut r = Report::default();
    let mut first = true;
    while !raw.is_empty() {
        let end = raw
            .iter()
            .position(|b| *b == b'\n')
            .ok_or("an unfinished line")?;
        let line = std::str::from_utf8(&raw[..end]).map_err(|_| "a line that is not UTF-8")?;
        raw = &raw[end + 1..];
        if first {
            if line != "cpecontainers-report 1" {
                return Err("not a version 1 report".into());
            }
            first = false;
            continue;
        }
        let w: Vec<&str> = line.split(' ').collect();
        match w.as_slice() {
            ["app", _, version, ..] => r.version = version.to_string(),
            ["device", id] => r.device = id.to_string(),
            ["time", _, end] => r.end = end.parse().map_err(|_| "a bad time line")?,
            ["items", ids @ ..] => r.items = ids.iter().map(|s| s.to_string()).collect(),
            ["section", id, _, _, exit, bytes] => {
                let n: usize = bytes.parse().map_err(|_| "a bad section line")?;
                if raw.len() <= n || raw[n] != b'\n' {
                    return Err(format!("section {id} is cut short"));
                }
                r.sections.push(Section {
                    id: id.to_string(),
                    exit: exit.parse().map_err(|_| "a bad section line")?,
                    output: String::from_utf8_lossy(&raw[..n]).into_owned(),
                });
                raw = &raw[n + 1..];
            }
            // A later version of the format may add lines.
            _ => {}
        }
    }
    if r.device.is_empty() || r.end == 0 {
        return Err("no device or time line".into());
    }
    Ok(r)
}

/// `report` as the agent would have sent it, `runner` being what is known
/// of that gateway from its earlier ones.
fn bulk_data(runner: &mut Runner, report: &Report) -> String {
    for s in &report.sections {
        runner.received(&s.id, &s.output, s.exit);
    }
    if !report.items.is_empty() {
        runner.keep(&report.items);
    }
    let mut m = Map::new();
    m.insert("CollectionTime".into(), report.end.into());
    let mut put = |k: &str, v: Value| m.insert(format!("{ROOT}{k}"), v);
    put("Version", report.version.clone().into());
    put("Identity.SerialNumber", report.device.clone().into());
    for (k, v) in runner.report(report.end) {
        put(&k, v);
    }
    format!("{{\"Report\":[{}]}}", Value::Object(m))
}

/// The user of an `Authorization: Basic` value.
fn basic_user(auth: &str) -> Option<String> {
    let b = auth.strip_prefix("Basic ")?.trim_end_matches('=');
    let (mut bits, mut n, mut out) = (0u32, 0, Vec::new());
    for c in b.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | u32::from(v);
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    let s = String::from_utf8(out).ok()?;
    s.split_once(':').map(|(u, _)| u.to_string())
}

/// The body of a gzip member, whose header may name a file.
fn gunzip(b: &[u8]) -> Result<Vec<u8>, String> {
    let bad = || "a body that is not gzip".to_string();
    let flags = *b.get(3).ok_or_else(bad)?;
    let mut at = 10;
    if flags & 4 != 0 {
        let n = b.get(at..at + 2).ok_or_else(bad)?;
        at += 2 + usize::from(n[0]) + 256 * usize::from(n[1]);
    }
    for flag in [8, 16] {
        if flags & flag != 0 {
            let rest = b.get(at..).ok_or_else(bad)?;
            at += 1 + rest.iter().position(|c| *c == 0).ok_or_else(bad)?;
        }
    }
    if flags & 2 != 0 {
        at += 2;
    }
    let body = b.get(at..).ok_or_else(bad)?;
    miniz_oxide::inflate::decompress_to_vec_with_limit(body, REPORT_MAX)
        .map_err(|e| format!("a body that does not decompress: {e}"))
}

struct Request {
    method: String,
    path: String,
    auth: String,
    body: Vec<u8>,
}

/// Reads one request, its body whole or chunked: `uclient-fetch` sends a
/// file chunked.
fn read_request(c: &TcpStream) -> Result<Request, (u16, String)> {
    let bad = |e: io::Error| (400, e.to_string());
    let mut r = BufReader::new(c);
    let mut head = (&mut r).take(HEAD_MAX);
    let mut line = String::new();
    head.read_line(&mut line).map_err(bad)?;
    let mut w = line.split_whitespace();
    let mut q = Request {
        method: w.next().unwrap_or_default().into(),
        path: w.next().unwrap_or_default().into(),
        auth: String::new(),
        body: Vec::new(),
    };
    let (mut length, mut chunked, mut expect) = (0usize, false, false);
    loop {
        line.clear();
        if head.read_line(&mut line).map_err(bad)? == 0 {
            return Err((431, "an unfinished or oversized head".into()));
        }
        let l = line.trim_end();
        if l.is_empty() {
            break;
        }
        let (name, v) = l.split_once(':').unwrap_or((l, ""));
        let v = v.trim();
        match name.to_ascii_lowercase().as_str() {
            "content-length" => length = v.parse().map_err(|_| (400, "bad length".into()))?,
            "transfer-encoding" => chunked = v.eq_ignore_ascii_case("chunked"),
            "expect" => expect = true,
            "authorization" => q.auth = v.to_string(),
            _ => {}
        }
    }
    let large = || (413, "a report over the limit".to_string());
    if !chunked && length > BODY_MAX {
        return Err(large());
    }
    if expect {
        let mut w = c;
        w.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").map_err(bad)?;
    }
    if !chunked {
        q.body = vec![0; length];
        r.read_exact(&mut q.body).map_err(bad)?;
        return Ok(q);
    }
    loop {
        line.clear();
        (&mut r).take(64).read_line(&mut line).map_err(bad)?;
        let size = line.trim().split(';').next().unwrap_or_default();
        let n = usize::from_str_radix(size, 16).map_err(|_| (400, "a bad chunk".to_string()))?;
        if n == 0 {
            return Ok(q);
        }
        let at = q.body.len();
        if n > BODY_MAX - at {
            return Err(large());
        }
        q.body.resize(at + n, 0);
        r.read_exact(&mut q.body[at..]).map_err(bad)?;
        let mut crlf = [0; 2];
        r.read_exact(&mut crlf).map_err(bad)?;
    }
}

struct Gateway {
    runner: Runner,
    seen: Instant,
}

/// What the receiver knows: where to send, how to read, and per gateway
/// what a report has to be read against. Gateways are told apart by their
/// whole credential, and one is remembered only once the collector has
/// taken a report with it, so nobody can disturb or fill this by guessing.
pub struct Receiver {
    collector: web::Url,
    pack: Arc<Pack>,
    gateways: Mutex<HashMap<String, Arc<Mutex<Gateway>>>>,
}

impl Receiver {
    pub fn new(collector: web::Url, pack: Pack) -> Receiver {
        Receiver {
            collector,
            pack: Arc::new(pack),
            gateways: Mutex::default(),
        }
    }

    /// Answers one report with a status, and why when it is refused. One
    /// taken is a 200 and not a 204: OpenWrt's uclient-fetch calls an
    /// answer with no Content-Length a broken connection, and the script
    /// would send the report again.
    fn take(&self, auth: &str, body: &[u8]) -> Result<u16, (u16, String)> {
        let user = basic_user(auth).ok_or((401, "no Basic credential".to_string()))?;
        let plain;
        let raw = if body.starts_with(&[0x1f, 0x8b]) {
            plain = gunzip(body).map_err(|e| (400, e))?;
            &plain
        } else {
            body
        };
        let report = parse(raw).map_err(|e| (400, e))?;
        if report.device != user {
            return Err((403, "the report names another gateway".into()));
        }
        let known = self.gateways.lock().unwrap().get(auth).cloned();
        // Held to the end, so one gateway's reports are read in turn.
        let mut held = known.as_ref().map(|g| g.lock().unwrap());
        let mut runner = match &held {
            Some(g) => g.runner.clone(),
            None => Runner::receiving(self.pack.clone()),
        };
        let out = bulk_data(&mut runner, &report);
        let headers = format!(
            "Content-Type: application/json; charset=UTF-8\r\nBBF-Report-Format: NameValuePair\r\nAuthorization: {auth}\r\n"
        );
        let req = web::Request {
            method: "POST",
            headers: &headers,
            body: out.as_bytes(),
            collector: true,
        };
        let status = web::fetch(
            &self.collector,
            AddrFamily::Any,
            0,
            Duration::from_secs(20),
            &req,
        )
        .map_err(|f| (502, format!("collector: {}: {}", f.status, f.detail)))?
        .status;
        if !(200..300).contains(&status) {
            return Err((status, format!("collector answered {status}")));
        }
        let seen = Instant::now();
        if let Some(g) = &mut held {
            g.runner = runner;
            g.seen = seen;
            return Ok(200);
        }
        let mut all = self.gateways.lock().unwrap();
        all.retain(|_, g| g.try_lock().map_or(true, |g| g.seen.elapsed() < FORGET));
        all.insert(
            auth.to_string(),
            Arc::new(Mutex::new(Gateway { runner, seen })),
        );
        Ok(200)
    }

    fn answer(&self, c: TcpStream) {
        let _ = c.set_read_timeout(Some(Duration::from_secs(30)));
        let _ = c.set_write_timeout(Some(Duration::from_secs(30)));
        let r = read_request(&c).and_then(|q| match (q.method.as_str(), q.path.as_str()) {
            ("GET", "/healthz") => Ok(200),
            ("POST", _) => self.take(&q.auth, &q.body),
            _ => Err((405, "only POST".into())),
        });
        let (status, why) = match r {
            Ok(s) => (s, String::new()),
            Err((s, why)) => {
                let from = c.peer_addr().map(|a| a.ip().to_string());
                eprintln!("reflex: {s} to {}: {why}", from.unwrap_or_default());
                (s, format!("{why}\n"))
            }
        };
        let auth = if status == 401 {
            "WWW-Authenticate: Basic realm=\"reflex\"\r\n"
        } else {
            ""
        };
        let mut c = c;
        let _ = write!(
            c,
            "HTTP/1.1 {status} {}\r\n{auth}Content-Length: {}\r\nConnection: close\r\n\r\n{why}",
            if status < 300 { "OK" } else { "Refused" },
            why.len()
        );
    }

    pub fn serve(self: Arc<Self>, l: TcpListener) -> io::Result<()> {
        let busy = Arc::new(AtomicUsize::new(0));
        loop {
            // One connection that failed is not a reason to stop.
            let Ok((mut c, _)) = l.accept() else {
                std::thread::sleep(Duration::from_millis(50));
                continue;
            };
            if busy.load(Ordering::Relaxed) >= BUSY {
                let _ = c.write_all(
                    b"HTTP/1.1 503 Busy\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
                continue;
            }
            busy.fetch_add(1, Ordering::Relaxed);
            let (me, b) = (self.clone(), busy.clone());
            // Built with unwinding panics (Dockerfile), unlike the agent: one
            // gateway's report must not stop the rest.
            std::thread::spawn(move || {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| me.answer(c)));
                b.fetch_sub(1, Ordering::Relaxed);
            });
        }
    }
}

const USAGE: &str = "usage: reflex receive --collector URL [--listen ADDR:PORT] [--collector-ca FILE] [--pack NAME,DIR]

Takes the script's reports, turns each into the agent's own and posts it to
the collector with the gateway's credential. Listens on 0.0.0.0:8081 with
plain HTTP: put a TLS proxy in front of it.";

/// `reflex receive ...`. Returns the exit code.
pub fn cli(args: Vec<String>, load: impl Fn(&str) -> Result<Pack, String>) -> i32 {
    match start(args, load) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("reflex: {e}");
            1
        }
    }
}

fn start(args: Vec<String>, load: impl Fn(&str) -> Result<Pack, String>) -> Result<(), String> {
    let (mut listen, mut collector, mut packs) =
        ("0.0.0.0:8081".to_string(), String::new(), String::new());
    let mut args = args.into_iter();
    while let Some(a) = args.next() {
        let mut value = || args.next().ok_or(USAGE.to_string());
        match a.as_str() {
            "--listen" => listen = value()?,
            "--collector" => collector = value()?,
            "--pack" => packs = value()?,
            "--collector-ca" => {
                let f = value()?;
                let pem = std::fs::read_to_string(&f).map_err(|e| format!("{f}: {e}"))?;
                web::set_collector_ca(&pem)?;
            }
            _ => return Err(USAGE.into()),
        }
    }
    if collector.is_empty() {
        return Err(USAGE.into());
    }
    let url = web::parse_url(&collector).map_err(|e| format!("--collector: {e}"))?;
    let pack = load(&packs)?;
    let l = TcpListener::bind(&listen).map_err(|e| format!("{listen}: {e}"))?;
    eprintln!(
        "reflex: receiving on {listen} for {}, pack {}",
        web::without_userinfo(&collector),
        pack.recipe.name
    );
    Arc::new(Receiver::new(url, pack))
        .serve(l)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOADAVG: &str = "0.10 0.20 0.30 1/100 4242\n";

    fn report(device: &str, sections: &[(&str, i32, &str)]) -> Vec<u8> {
        let mut r = format!(
            "cpecontainers-report 1\napp reflex 1.2.3 script\nrecipe linux 00\ndevice {device}\nlater line\ntime 100 400\n"
        );
        for (id, exit, out) in sections {
            r += &format!("section {id} 390 0 {exit} {}\n{out}\n", out.len());
        }
        r.into_bytes()
    }

    #[test]
    fn a_report_is_read_by_its_lengths() {
        let r = parse(&report(
            "SN1",
            &[("a.b", 0, "x\nsection y\n"), ("c", 127, "")],
        ))
        .unwrap();
        assert_eq!((r.device.as_str(), r.end), ("SN1", 400));
        assert_eq!(r.version, "1.2.3");
        assert_eq!(r.sections[0].output, "x\nsection y\n");
        assert_eq!((r.sections[1].id.as_str(), r.sections[1].exit), ("c", 127));
    }

    #[test]
    fn a_broken_report_is_refused() {
        let whole = report("SN1", &[("a", 0, "hello\n")]);
        assert!(parse(&whole[..whole.len() - 3]).is_err());
        assert!(parse(b"something else\n").is_err());
        assert!(parse(b"cpecontainers-report 1\ntime 1 2\n").is_err());
        let long = b"cpecontainers-report 1\ndevice a\ntime 1 2\nsection a 1 0 0 99999999999\nx\n";
        assert!(parse(long).is_err());
    }

    #[test]
    fn a_credential_names_its_gateway() {
        // SN1:secret
        assert_eq!(basic_user("Basic U04xOnNlY3JldA=="), Some("SN1".into()));
        assert_eq!(basic_user("Bearer x"), None);
        assert_eq!(basic_user("Basic !!"), None);
    }

    /// A collector that answers `status` to each request and hands over
    /// what it was sent.
    fn collector(statuses: Vec<u16>) -> (web::Url, std::sync::mpsc::Receiver<Request>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/ingest", l.local_addr().unwrap());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for s in statuses {
                let (mut c, _) = l.accept().unwrap();
                tx.send(read_request(&c).unwrap()).unwrap();
                write!(c, "HTTP/1.1 {s} x\r\nContent-Length: 0\r\n\r\n").unwrap();
            }
        });
        (web::parse_url(&url).unwrap(), rx)
    }

    fn values(q: &Request) -> Map<String, Value> {
        let v: Value = serde_json::from_slice(&q.body).unwrap();
        v["Report"][0].as_object().unwrap().clone()
    }

    fn linux() -> Pack {
        crate::pack::embedded::named("linux").unwrap().unwrap()
    }

    const AUTH: &str = "Basic U04xOnNlY3JldA==";

    #[test]
    fn a_report_reaches_the_collector_as_the_agents_own() {
        let (url, rx) = collector(vec![204]);
        let r = Receiver::new(url, linux());
        let body = report("SN1", &[("loadavg", 0, LOADAVG), ("link.eth0", 0, "up\n")]);
        assert_eq!(r.take(AUTH, &body), Ok(200));
        let q = rx.recv().unwrap();
        assert_eq!(q.auth, AUTH, "the gateway's own credential");
        let v = values(&q);
        assert_eq!(v["CollectionTime"], 400);
        let at = |k: &str| v[&format!("{ROOT}{k}")].clone();
        assert_eq!(at("Identity.SerialNumber"), "SN1");
        assert_eq!(at("Version"), "1.2.3");
        assert_eq!(at("System.LoadAverage5"), 0.2);
        assert_eq!(at("Interface.1.Link"), "up");
        assert_eq!(at("Pack.Status"), "Collecting");
    }

    #[test]
    fn an_answer_always_has_a_length() {
        let (url, _rx) = collector(vec![204]);
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = l.local_addr().unwrap();
        let r = Arc::new(Receiver::new(url, linux()));
        std::thread::spawn(move || r.serve(l));
        let body = report("SN1", &[("loadavg", 0, LOADAVG)]);
        let mut c = TcpStream::connect(at).unwrap();
        write!(
            c,
            "POST / HTTP/1.1\r\nAuthorization: {AUTH}\r\nContent-Length: {}\r\n\r\n",
            body.len()
        )
        .unwrap();
        c.write_all(&body).unwrap();
        let mut answer = String::new();
        c.read_to_string(&mut answer).unwrap();
        assert!(answer.starts_with("HTTP/1.1 200 OK\r\n"), "{answer}");
        assert!(answer.contains("\r\nContent-Length: 0\r\n"), "{answer}");
    }

    #[test]
    fn a_missing_tool_is_reported_as_the_agent_would() {
        let (url, rx) = collector(vec![204]);
        let r = Receiver::new(url, linux());
        let body = report("SN1", &[("loadavg", 127, ""), ("fdb.br-lan", 127, "")]);
        assert_eq!(r.take(AUTH, &body), Ok(200));
        let v = values(&rx.recv().unwrap());
        // brctl is optional in the recipe, so only the file counts.
        assert_eq!(v[&format!("{ROOT}Pack.FailedItems")], "loadavg:Unreadable");
    }

    #[test]
    fn a_report_the_collector_refused_changes_nothing() {
        let (url, rx) = collector(vec![401, 204]);
        let r = Receiver::new(url, linux());
        let body = report("SN1", &[("loadavg", 0, LOADAVG)]);
        assert_eq!(r.take(AUTH, &body).unwrap_err().0, 401);
        assert!(r.gateways.lock().unwrap().is_empty());
        rx.recv().unwrap();
        assert_eq!(r.take(AUTH, &body), Ok(200));
        assert_eq!(r.gateways.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_gateway_speaks_only_for_itself() {
        let (url, _rx) = collector(vec![]);
        let r = Receiver::new(url, linux());
        assert_eq!(r.take(AUTH, &report("SN2", &[])).unwrap_err().0, 403);
        assert_eq!(r.take("", &report("SN1", &[])).unwrap_err().0, 401);
    }

    #[test]
    fn gzip_is_read_and_junk_is_not() {
        // echo -n hello | gzip -n
        let z = [
            0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3, 0xcb, 0x48, 0xcd, 0xc9, 0xc9, 0x07, 0, 0x86, 0xa6,
            0x10, 0x36, 5, 0, 0, 0,
        ];
        assert_eq!(gunzip(&z).unwrap(), b"hello");
        assert!(gunzip(&[0x1f, 0x8b]).is_err());
        assert!(gunzip(&[0x1f, 0x8b, 8, 8, 0, 0, 0, 0, 0, 0, b'a']).is_err());
    }
}
