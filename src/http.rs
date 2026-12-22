//! The collector push, over the agent's own HTTP client (`web`).
//!
//! The pusher is a cursor into the history ring: each window it sends
//! every window it has not delivered yet, oldest first, several per POST
//! (Bulk Data JSON's `Report` array takes many). After an outage it
//! catches up; windows older than the ring are gone and it says so.

use crate::config::AddrFamily;
use crate::history::History;
use crate::web::{self, Url};
use std::io;
use std::time::Duration;

/// Windows per POST while catching up.
pub const BATCH: usize = 12;

/// The error kind `post` gives a collector that answered with anything but
/// 2xx, so a rejection reads apart from a collector that could not be reached.
const REJECTED: io::ErrorKind = io::ErrorKind::InvalidData;

pub struct Pusher {
    url: Url,
    token: String,
    /// Sequence number of the first window not yet delivered.
    cursor: u64,
    /// `Collector.Status`.
    pub status: &'static str,
    /// Unix seconds of the last accepted post, for `Collector.LastDelivery`.
    pub last_delivery: Option<u64>,
    /// `Collector.DroppedWindows`, since the agent started.
    pub dropped: u64,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Delivery {
    pub sent: usize,
    /// Windows that left the history before they could be delivered.
    pub dropped: u64,
}

impl Pusher {
    pub fn new(url: Url, token: String) -> Pusher {
        Pusher {
            url,
            token,
            cursor: 0,
            status: "Delivering",
            last_delivery: None,
            dropped: 0,
        }
    }

    /// A pusher for a changed collector setting. When only the
    /// credentials changed (the ACS rotated them) it keeps its place;
    /// a different collector is sent the history from the start.
    pub fn replacing(old: Option<Pusher>, url: Url, token: String) -> Pusher {
        match old {
            Some(o)
                if (&o.url.host, o.url.port, &o.url.path) == (&url.host, url.port, &url.path) =>
            {
                Pusher { url, token, ..o }
            }
            _ => Pusher::new(url, token),
        }
    }

    /// Sends every undelivered window in the history, stopping at the
    /// first failure; what was sent before it stays sent.
    /// `history` may be a copy taken under a lock, so nothing is held
    /// while posting; `render` writes one window as a Bulk Data report.
    pub fn deliver<T>(
        &mut self,
        history: &History<T>,
        now: u64,
        render: impl Fn(&T) -> String,
    ) -> (Delivery, io::Result<()>) {
        let mut d = Delivery::default();
        if self.cursor < history.oldest() {
            d.dropped = history.oldest() - self.cursor;
            self.dropped += d.dropped;
            self.cursor = history.oldest();
        }
        while self.cursor < history.next() {
            let batch: Vec<(u64, &T)> = history.from(self.cursor, BATCH).collect();
            let body = format!(
                "{{\"Report\":[{}]}}",
                batch
                    .iter()
                    .map(|(_, w)| render(w))
                    .collect::<Vec<_>>()
                    .join(",")
            );
            if let Err(e) = post(&self.url, &self.token, &body) {
                self.status = if e.kind() == REJECTED {
                    "Error_Rejected"
                } else {
                    "Error_Unreachable"
                };
                return (d, Err(e));
            }
            self.status = "Delivering";
            self.last_delivery = Some(now);
            self.cursor = batch.last().map(|(s, _)| s + 1).unwrap_or(self.cursor);
            d.sent += batch.len();
        }
        (d, Ok(()))
    }

    /// Sends one report that is not a window of the history: the agent
    /// saying it has started.
    pub fn announce(&mut self, now: u64, report: &str) -> io::Result<()> {
        let r = post(
            &self.url,
            &self.token,
            &format!("{{\"Report\":[{report}]}}"),
        );
        match &r {
            Ok(()) => {
                self.status = "Delivering";
                self.last_delivery = Some(now);
            }
            Err(e) if e.kind() == REJECTED => self.status = "Error_Rejected",
            Err(_) => self.status = "Error_Unreachable",
        }
        r
    }

    /// The settings the collector holds for this agent: a GET of the
    /// collector's own URL, with the same credentials. `None` when it
    /// has none, does not serve them, or cannot be reached; the agent
    /// then keeps what it has.
    pub fn settings(&self) -> Option<serde_json::Value> {
        let auth = if self.token.is_empty() {
            String::new()
        } else {
            format!("Authorization: Bearer {}\r\n", self.token)
        };
        let headers = format!("Accept: application/json\r\n{auth}");
        let req = web::Request {
            method: "GET",
            headers: &headers,
            body: &[],
            collector: true,
        };
        match web::fetch_body(&self.url, Duration::from_secs(10), &req) {
            Ok((200, body)) => match serde_json::from_slice(&body) {
                Ok(v @ serde_json::Value::Object(_)) => Some(v),
                _ => {
                    eprintln!("reflex: the collector's settings are not a JSON object");
                    None
                }
            },
            _ => None,
        }
    }

    pub fn pending<T>(&self, history: &History<T>) -> u64 {
        history.next() - self.cursor.max(history.oldest())
    }
}

fn post(url: &Url, token: &str, body: &str) -> io::Result<()> {
    let auth = if token.is_empty() {
        String::new()
    } else {
        format!("Authorization: Bearer {token}\r\n")
    };
    let headers = format!(
        "Content-Type: application/json; charset=UTF-8\r\nBBF-Report-Format: NameValuePair\r\n{auth}"
    );
    let req = web::Request {
        method: "POST",
        headers: &headers,
        body: body.as_bytes(),
        collector: true,
    };
    match web::fetch(url, AddrFamily::Any, 0, Duration::from_secs(10), &req) {
        Ok(p) if (200..300).contains(&p.status) => Ok(()),
        Ok(p) => Err(io::Error::new(
            REJECTED,
            format!("collector answered {}", p.status),
        )),
        Err(f) => Err(io::Error::other(format!("{}: {}", f.status, f.detail))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web::parse_url;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    fn serve(l: TcpListener, n: usize, status: &'static [u8]) -> thread::JoinHandle<Vec<String>> {
        thread::spawn(move || {
            let mut reqs = Vec::new();
            for _ in 0..n {
                let (mut c, _) = l.accept().unwrap();
                let mut buf = vec![0u8; 65536];
                let mut got = 0;
                // Read headers and the whole body.
                loop {
                    let k = c.read(&mut buf[got..]).unwrap();
                    got += k;
                    let req = String::from_utf8_lossy(&buf[..got]).to_string();
                    if let Some(h) = req.find("\r\n\r\n") {
                        let len: usize = req
                            .lines()
                            .find_map(|l| l.strip_prefix("Content-Length: "))
                            .unwrap()
                            .trim()
                            .parse()
                            .unwrap();
                        if got >= h + 4 + len || k == 0 {
                            reqs.push(req);
                            break;
                        }
                    }
                }
                c.write_all(status).unwrap();
            }
            reqs
        })
    }

    #[test]
    fn delivers_and_catches_up_after_an_outage() {
        let mut h: History<String> = History::new(20);
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        // Collector down: nothing listens on the port yet.
        drop(l);
        let mut p = Pusher::new(
            parse_url(&format!("http://127.0.0.1:{port}/in")).unwrap(),
            "t0k".into(),
        );
        for i in 0..15 {
            h.push(format!("{{\"w\":{i}}}"), 1);
            assert!(p.deliver(&h, 1, String::clone).1.is_err());
        }
        assert_eq!(p.pending(&h), 15);
        assert_eq!(p.status, "Error_Unreachable");
        assert_eq!(p.last_delivery, None);

        // Back up: 15 windows go in two POSTs, 12 then 3.
        let l = TcpListener::bind(("127.0.0.1", port)).unwrap();
        let srv = serve(l, 2, b"HTTP/1.1 204 No Content\r\n\r\n");
        let (d, r) = p.deliver(&h, 7, String::clone);
        r.unwrap();
        assert_eq!((p.status, p.last_delivery), ("Delivering", Some(7)));
        assert_eq!(
            d,
            Delivery {
                sent: 15,
                dropped: 0
            }
        );
        let reqs = srv.join().unwrap();
        assert!(reqs[0].starts_with("POST /in HTTP/1.1\r\n"));
        assert!(reqs[0].contains("Authorization: Bearer t0k\r\n"));
        assert!(reqs[0].contains("BBF-Report-Format: NameValuePair\r\n"));
        assert!(reqs[0].contains("{\"Report\":[{\"w\":0},"));
        assert!(reqs[1].ends_with("{\"w\":12},{\"w\":13},{\"w\":14}]}"));
        assert_eq!(p.pending(&h), 0);
    }

    /// Answers one request with `response` and returns the request.
    fn once(response: &'static [u8]) -> (u16, thread::JoinHandle<String>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let h = thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap();
            let mut buf = vec![0u8; 16384];
            let mut got = 0;
            while !buf[..got].windows(4).any(|w| w == b"\r\n\r\n") {
                got += c.read(&mut buf[got..]).unwrap();
            }
            c.write_all(response).unwrap();
            String::from_utf8_lossy(&buf[..got]).to_string()
        });
        (port, h)
    }

    #[test]
    fn reads_its_settings_from_the_collector() {
        let (port, srv) = once(
            b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 21\r\n\r\n{\"WindowSeconds\":120}",
        );
        let p = Pusher::new(
            parse_url(&format!("http://dev1:pw@127.0.0.1:{port}/bulkdata")).unwrap(),
            String::new(),
        );
        let s = p.settings().unwrap();
        assert_eq!(s["WindowSeconds"], 120);
        let req = srv.join().unwrap();
        assert!(req.starts_with("GET /bulkdata HTTP/1.1\r\n"));
        assert!(req.contains("Accept: application/json\r\n"));
        assert!(req.contains("Authorization: Basic ZGV2MTpwdw==\r\n"));

        // A collector with nothing for this agent, or one that only
        // takes reports, leaves it as it is.
        for answer in [
            &b"HTTP/1.1 204 No Content\r\n\r\n"[..],
            &b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\n\r\n"[..],
            &b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n[]"[..],
        ] {
            let (port, srv) = once(answer);
            let p = Pusher::new(
                parse_url(&format!("http://127.0.0.1:{port}/bulkdata")).unwrap(),
                String::new(),
            );
            assert_eq!(p.settings(), None);
            srv.join().unwrap();
        }
    }

    #[test]
    fn announces_itself_outside_the_history() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let srv = serve(l, 1, b"HTTP/1.1 204 No Content\r\n\r\n");
        let mut p = Pusher::new(
            parse_url(&format!("http://127.0.0.1:{port}/in")).unwrap(),
            String::new(),
        );
        p.announce(9, "{\"CollectionTime\":9}").unwrap();
        assert_eq!((p.status, p.last_delivery), ("Delivering", Some(9)));
        let h: History<String> = History::new(4);
        assert_eq!(p.pending(&h), 0, "it takes nothing from the history");
        let reqs = srv.join().unwrap();
        assert!(reqs[0].ends_with("{\"Report\":[{\"CollectionTime\":9}]}"));
    }

    #[test]
    fn rotated_credentials_keep_the_cursor() {
        let mut p = Pusher::new(parse_url("http://u1:a@c.example/r").unwrap(), String::new());
        p.cursor = 7;
        let p = Pusher::replacing(
            Some(p),
            parse_url("http://u1:b@c.example/r").unwrap(),
            String::new(),
        );
        assert_eq!((p.cursor, p.url.auth.as_deref()), (7, Some("u1:b")));
        let p = Pusher::replacing(
            Some(p),
            parse_url("http://u1:b@other.example/r").unwrap(),
            String::new(),
        );
        assert_eq!(
            p.cursor, 0,
            "a different collector gets the history from the start"
        );
    }

    #[test]
    fn reports_windows_lost_to_the_ring() {
        let mut h: History<String> = History::new(3);
        let mut p = Pusher::new(parse_url("http://127.0.0.1:1/").unwrap(), String::new());
        for i in 0..5 {
            h.push(format!("{i}"), 1);
        }
        let (d, r) = p.deliver(&h, 1, String::clone);
        assert!(r.is_err());
        assert_eq!(d.dropped, 2);
        assert_eq!(p.dropped, 2);
        assert_eq!(p.pending(&h), 3);
    }

    #[test]
    fn a_refusal_reads_apart_from_an_outage() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let srv = serve(l, 1, b"HTTP/1.1 401 Unauthorized\r\n\r\n");
        let mut h: History<String> = History::new(2);
        h.push("{}".into(), 1);
        let mut p = Pusher::new(
            parse_url(&format!("http://127.0.0.1:{port}/in")).unwrap(),
            "wrong".into(),
        );
        assert!(p.deliver(&h, 1, String::clone).1.is_err());
        srv.join().unwrap();
        assert_eq!(p.status, "Error_Rejected");
        assert_eq!(p.pending(&h), 1);
    }

    #[test]
    fn posts_over_ipv6() {
        let Ok(l6) = TcpListener::bind("[::1]:0") else {
            return; // host without IPv6 loopback
        };
        let port6 = l6.local_addr().unwrap().port();
        let srv = serve(l6, 1, b"HTTP/1.1 200 OK\r\n\r\n");
        let mut h: History<String> = History::new(2);
        h.push("{}".into(), 1);
        let mut p = Pusher::new(
            parse_url(&format!("http://[::1]:{port6}/in")).unwrap(),
            String::new(),
        );
        p.deliver(&h, 1, String::clone).1.unwrap();
        assert!(srv.join().unwrap()[0].contains(&format!("Host: [::1]:{port6}\r\n")));
    }
}
