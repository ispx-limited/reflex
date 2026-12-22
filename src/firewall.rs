//! Telling the gateway's firewall where the agent talks to.
//!
//! Some gateways put an app behind the gateway's own firewall and lend it
//! a tool to ask for openings. Asking for "all outbound TCP" opens the
//! gateway for every process on it; the agent knows exactly where it
//! talks to, so it says so. `Bootstrap.FirewallCommand` names a command
//! (the gateway's package supplies it, the agent knows no vendor's tool)
//! that is run with the destinations on its standard input, one a line,
//! at start and whenever they change:
//!
//! ```text
//! tcp 192.0.2.10 7557
//! udp 192.0.2.20 862
//! icmp 192.0.2.30
//! trace 192.0.2.30
//! ```
//!
//! The list is the whole truth each time: the command replaces what it
//! opened before. Addresses are what the names resolve to now, and what
//! each probe last used, so a name that moves is followed at the next
//! window.

use crate::addr;
use crate::config::{AddrFamily, Collector, Config, Kind};
use crate::probe::State;
use crate::web;
use std::io::Write;
use std::net::IpAddr;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How long the command may take. It runs on the window loop.
const TIMEOUT: Duration = Duration::from_secs(10);

pub struct Hook {
    argv: Vec<String>,
    applied: Option<Vec<String>>,
}

impl Hook {
    /// `None` without a command: a gateway with no firewall to ask.
    pub fn new(argv: &[String]) -> Option<Hook> {
        (!argv.is_empty()).then(|| Hook {
            argv: argv.to_vec(),
            applied: None,
        })
    }

    /// Runs the command when `wanted` differs from what it last opened.
    /// A failed run is tried again at the next window.
    pub fn sync(&mut self, mut wanted: Vec<String>) {
        wanted.sort();
        wanted.dedup();
        if self.applied.as_ref() == Some(&wanted) {
            return;
        }
        if run(&self.argv, &wanted) {
            self.applied = Some(wanted);
        }
    }
}

/// Every destination the agent sends to: the collector, and each enabled
/// target by what it resolves to now and what its probe last used.
pub fn destinations(cfg: &Config, collector: &Collector, states: &[Option<IpAddr>]) -> Vec<String> {
    let mut out = Vec::new();
    if collector.enable {
        if let Ok(url) = web::parse_url(&collector.url) {
            if let Some(a) = addr::resolve(&url.host, url.port, AddrFamily::Any) {
                out.push(format!("tcp {} {}", a.ip(), url.port));
            }
        }
    }
    if !cfg.enable {
        return out;
    }
    for (i, t) in cfg.target.iter().enumerate() {
        if !t.enable {
            continue;
        }
        let (host, port, proto) = match t.kind {
            Kind::Icmp => (t.host.clone(), 0, "icmp"),
            Kind::Tcp => (t.host.clone(), t.port, "tcp"),
            Kind::Udp => (
                t.host.clone(),
                if t.port == 0 {
                    crate::probe::stamp::PORT
                } else {
                    t.port
                },
                "udp",
            ),
            Kind::Dns => (t.host.clone(), 53, "udp"),
            Kind::Http => match web::parse_url(&t.url) {
                Ok(u) => (u.host, u.port, "tcp"),
                Err(_) => continue,
            },
        };
        let mut ips: Vec<IpAddr> = Vec::new();
        if let Some(a) = addr::resolve(&host, port, t.protocol_version) {
            ips.push(a.ip());
        }
        if let Some(Some(ip)) = states.get(i) {
            ips.push(*ip);
        }
        for ip in ips {
            out.push(match proto {
                "icmp" => format!("icmp {ip}"),
                p => format!("{p} {ip} {port}"),
            });
            if t.auto_path_trace {
                out.push(format!("trace {ip}"));
            }
        }
    }
    out
}

/// The addresses a window's probes used, in target order.
pub fn used(states: &[(State, crate::stats::Summary)]) -> Vec<Option<IpAddr>> {
    states.iter().map(|(s, _)| s.resolved).collect()
}

fn run(argv: &[String], lines: &[String]) -> bool {
    let Some((program, args)) = argv.split_first() else {
        return false;
    };
    let child = Command::new(program)
        .args(args)
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => {
            eprintln!("reflex: firewall: {program}: {e}");
            return false;
        }
    };
    if let Some(mut stdin) = child.stdin.take() {
        let mut text = lines.join("\n");
        text.push('\n');
        let _ = stdin.write_all(text.as_bytes());
    }
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    eprintln!("reflex: firewall: {program} failed");
                }
                return status.success();
            }
            Ok(None) if start.elapsed() < TIMEOUT => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                eprintln!("reflex: firewall: {program} did not finish");
                return false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(json: &str) -> Config {
        Config::from_value(serde_json::from_str(json).unwrap()).unwrap()
    }

    #[test]
    fn lists_the_collector_and_each_enabled_target_by_address() {
        let cfg = config(
            r#"{"Target":[
              {"Alias":"ping","Type":"ICMP","Host":"192.0.2.30","AutoPathTrace":true},
              {"Alias":"tcp","Type":"TCP","Host":"192.0.2.31","Port":8443},
              {"Alias":"web","Type":"HTTP","URL":"https://192.0.2.32/health"},
              {"Alias":"stamp","Type":"UDP","Host":"192.0.2.33"},
              {"Alias":"off","Enable":false,"Type":"TCP","Host":"192.0.2.99","Port":1}
            ]}"#,
        );
        let collector = Collector {
            enable: true,
            url: "http://dev:pw@192.0.2.10:7557/bulkdata/reflex".into(),
            token: String::new(),
        };
        // The second target's probe last used another address of its name.
        let used = [None, Some("192.0.2.131".parse().unwrap())];
        let mut got = destinations(&cfg, &collector, &used);
        got.sort();
        assert_eq!(
            got,
            [
                "icmp 192.0.2.30",
                "tcp 192.0.2.10 7557",
                "tcp 192.0.2.131 8443",
                "tcp 192.0.2.31 8443",
                "tcp 192.0.2.32 443",
                "trace 192.0.2.30",
                "udp 192.0.2.33 862",
            ]
        );
    }

    #[test]
    fn runs_the_command_only_when_the_destinations_change() {
        let dir = std::env::temp_dir().join(format!("reflex-fw-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("log");
        let script = format!("cat >> {}; echo -- >> {}", log.display(), log.display());
        let mut hook = Hook::new(&["/bin/sh".into(), "-c".into(), script]).unwrap();
        hook.sync(vec!["tcp 192.0.2.10 7557".into(), "icmp 192.0.2.30".into()]);
        hook.sync(vec!["icmp 192.0.2.30".into(), "tcp 192.0.2.10 7557".into()]);
        hook.sync(vec!["tcp 192.0.2.10 7557".into()]);
        let text = std::fs::read_to_string(&log).unwrap();
        assert_eq!(
            text,
            "icmp 192.0.2.30\ntcp 192.0.2.10 7557\n--\ntcp 192.0.2.10 7557\n--\n"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_failed_run_is_tried_again() {
        let mut hook = Hook::new(&["/bin/false".into()]).unwrap();
        hook.sync(vec!["icmp 192.0.2.30".into()]);
        assert!(hook.applied.is_none());
    }
}
