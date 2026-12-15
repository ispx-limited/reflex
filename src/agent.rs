//! The agent's state, shared by the window loop and the USP Service:
//! configuration, the running probes, the history of closed windows and
//! the collector's standing. Everything a Controller reads or writes goes
//! through here, so a Set and a window close never see half of each other.

use crate::caps::{self, Vantage};
use crate::config::{AddrFamily, Config};
use crate::history::History;
use crate::probe::{self, Running, State};
use crate::report::{datetime, Closed, CollectorState};
use crate::stats::Summary;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;

/// A `Degraded!` or `Recovered!` event for the USP Service to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// The object the event belongs to, `Device.X_ISPX-CO_Reflex.Target.2.`.
    pub obj_path: String,
    pub event: &'static str,
    pub args: Vec<(String, String)>,
    /// For a `Degraded!` on a target with AutoPathTrace: where to trace,
    /// so the event can carry the path in its PathTrace argument.
    pub trace_to: Option<(String, AddrFamily)>,
}

pub struct Agent {
    config_path: String,
    pub config: Arc<Config>,
    running: Vec<Running>,
    /// `Resolver`, resolved; `None` leaves the choice to the vantage check.
    configured_resolver: Option<SocketAddr>,
    pub vantage: Arc<Vantage>,
    pub history: History<Arc<Closed>>,
    pub collector: CollectorState,
    /// Alias of each degraded target, with the end of its first degraded
    /// window.
    degraded_since: HashMap<String, u64>,
}

fn configured_resolver(cfg: &Config) -> Option<SocketAddr> {
    if cfg.resolver.is_empty() {
        None
    } else {
        crate::addr::resolve(&cfg.resolver, 53, AddrFamily::Any)
    }
}

/// The host a target's path runs to: its Host, or for HTTP the URL's.
fn trace_host(t: &crate::config::Target) -> String {
    match t.kind {
        crate::config::Kind::Http => crate::web::parse_url(&t.url)
            .map(|u| u.host)
            .unwrap_or_default(),
        _ => t.host.clone(),
    }
}

/// Names resolve through the vantage's resolver; directly unless it came
/// from resolv.conf, where the C library can use it itself.
fn use_resolver(v: &Vantage) {
    crate::addr::set_resolver(v.resolver, v.resolver_source != Some("ResolvConf"));
    crate::addr::set_has_ipv6(v.address_v6.is_some());
}

impl Agent {
    pub fn new(config_path: String, config: Config) -> Agent {
        let configured = configured_resolver(&config);
        let vantage = caps::discover(configured);
        use_resolver(&vantage);
        let mut a = Agent {
            config_path,
            history: History::new(config.history_windows),
            config: Arc::new(config),
            running: Vec::new(),
            configured_resolver: configured,
            vantage: Arc::new(vantage),
            collector: CollectorState {
                status: "Disabled",
                ..CollectorState::default()
            },
            degraded_since: HashMap::new(),
        };
        a.start_probes(Vec::new());
        a
    }

    /// Starts a probe per target, keeping any of `old` whose target is
    /// unchanged so a Set elsewhere does not cut its window short.
    fn start_probes(&mut self, mut old: Vec<Running>) {
        let enabled = self.config.enable;
        let resolver = self.vantage.resolver;
        self.running = self
            .config
            .target
            .iter()
            .enumerate()
            .map(
                |(i, t)| match old.iter().position(|r| r.target == *t && enabled) {
                    Some(k) => old.swap_remove(k),
                    None => probe::start(i, t.clone(), enabled, resolver),
                },
            )
            .collect();
    }

    /// Replaces the configuration: validated by the caller, saved, and
    /// applied without a restart.
    pub fn apply(&mut self, config: Config) -> Result<(), String> {
        if let Err(e) = config.save(&self.config_path) {
            // The change still applies; it is lost at the next restart.
            eprintln!("reflex: could not save {}: {e}", self.config_path);
        }
        let resolver_changed = config.resolver != self.config.resolver;
        self.history.resize(config.history_windows);
        self.config = Arc::new(config);
        if resolver_changed {
            self.configured_resolver = configured_resolver(&self.config);
            self.vantage = Arc::new(caps::discover(self.configured_resolver));
            use_resolver(&self.vantage);
        }
        let old = std::mem::take(&mut self.running);
        self.start_probes(old);
        Ok(())
    }

    /// Closes the window ending at `end`: takes every target's summary into
    /// the history and returns the events the window raises.
    pub fn close_window(
        &mut self,
        end: u64,
        pack: Option<Arc<Vec<(String, serde_json::Value)>>>,
    ) -> (Arc<Closed>, Vec<Notice>) {
        let v = caps::discover(self.configured_resolver);
        if v != *self.vantage {
            use_resolver(&v);
            self.vantage = Arc::new(v);
        }
        let targets: Vec<(State, Summary)> = self
            .running
            .iter()
            .map(|r| {
                (
                    r.state.lock().unwrap().clone(),
                    r.window.lock().unwrap().take(),
                )
            })
            .collect();
        let notices = self.events(end, &targets);
        let closed = Arc::new(Closed {
            end,
            config: self.config.clone(),
            vantage: self.vantage.clone(),
            targets,
            collector: self.collector.clone(),
            pack,
        });
        let size = closed.approx_bytes();
        self.history.push(closed.clone(), size);
        (closed, notices)
    }

    fn events(&mut self, end: u64, targets: &[(State, Summary)]) -> Vec<Notice> {
        let mut out = Vec::new();
        let mut seen = Vec::new();
        for (i, (t, (_, s))) in self.config.target.iter().zip(targets).enumerate() {
            seen.push(t.alias.clone());
            let obj_path = format!("{}Target.{}.", crate::report::ROOT, i + 1);
            let crossed = s.crossed(t.latency_threshold, t.loss_threshold);
            match (crossed, self.degraded_since.get(&t.alias).copied()) {
                (Some((metric, value, threshold)), None) => {
                    self.degraded_since.insert(t.alias.clone(), end);
                    let trace_to = t
                        .auto_path_trace
                        .then(|| (trace_host(t), t.protocol_version));
                    out.push(Notice {
                        trace_to,
                        obj_path,
                        event: "Degraded!",
                        args: vec![
                            ("WindowEnd".into(), datetime(end)),
                            ("Metric".into(), metric.into()),
                            ("Value".into(), value.to_string()),
                            ("Threshold".into(), threshold.to_string()),
                            ("PathTrace".into(), String::new()),
                        ],
                    });
                }
                // A window with nothing sent says nothing about recovery.
                (None, Some(since)) if s.sent > 0 => {
                    self.degraded_since.remove(&t.alias);
                    out.push(Notice {
                        trace_to: None,
                        obj_path,
                        event: "Recovered!",
                        args: vec![
                            ("WindowEnd".into(), datetime(end)),
                            (
                                "DegradedSeconds".into(),
                                end.saturating_sub(since).to_string(),
                            ),
                        ],
                    });
                }
                _ => {}
            }
        }
        self.degraded_since.retain(|a, _| seen.contains(a));
        out
    }

    /// The agent as a Controller sees it now: current configuration and
    /// target states, with each target's results from the last closed
    /// window it was in.
    pub fn live(&self) -> Closed {
        let last = self.history.iter().last();
        let targets = self
            .running
            .iter()
            .map(|r| {
                let summary = last
                    .and_then(|w| {
                        let k = w
                            .config
                            .target
                            .iter()
                            .position(|t| t.alias == r.target.alias)?;
                        Some(w.targets[k].1)
                    })
                    .unwrap_or_default();
                (r.state.lock().unwrap().clone(), summary)
            })
            .collect();
        Closed {
            end: last.map(|w| w.end).unwrap_or(0),
            config: self.config.clone(),
            vantage: self.vantage.clone(),
            targets,
            collector: self.collector.clone(),
            pack: last.and_then(|w| w.pack.clone()),
        }
    }

    /// The configured resolver, or the one the vantage check found.
    pub fn resolver(&self) -> Option<SocketAddr> {
        self.vantage.resolver
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(cfg: &str) -> Agent {
        let path = std::env::temp_dir().join(format!("reflex-agent-{}.json", crate::rand_seed()));
        Agent::new(path.to_string_lossy().into(), Config::parse(cfg).unwrap())
    }

    fn summary(sent: u32, lost: u32, p95: u32) -> Summary {
        Summary {
            sent,
            received: sent - lost,
            lost,
            p95: Some(p95),
            ..Summary::default()
        }
    }

    #[test]
    fn degraded_then_recovered_once_each() {
        let mut a = agent(
            r#"{"Enable":false,"Target":[{"Alias":"bng","Type":"ICMP","Host":"192.0.2.1","LossThreshold":5,"LatencyThreshold":20000}]}"#,
        );
        let st = State::default();
        let bad = [(st.clone(), summary(10, 2, 1000))];
        let slow = [(st.clone(), summary(10, 0, 30_000))];
        let good = [(st.clone(), summary(10, 0, 1000))];
        let empty = [(st, Summary::default())];

        let n = a.events(600, &bad);
        assert_eq!(n.len(), 1);
        assert_eq!(n[0].obj_path, "Device.X_ISPX-CO_Reflex.Target.1.");
        assert_eq!(n[0].event, "Degraded!");
        assert_eq!(n[0].args[1], ("Metric".into(), "Loss".into()));
        assert_eq!(n[0].args[2], ("Value".into(), "20".into()));
        assert!(a.events(900, &slow).is_empty(), "still degraded: no repeat");
        assert!(a.events(1200, &empty).is_empty(), "no probes: no verdict");
        let n = a.events(1500, &good);
        assert_eq!(n[0].event, "Recovered!");
        assert_eq!(n[0].args[1], ("DegradedSeconds".into(), "900".into()));
        assert!(a.events(1800, &good).is_empty());
        assert!(n[0].trace_to.is_none());
    }

    #[test]
    fn auto_path_trace_asks_for_a_trace_to_the_target() {
        let mut a = agent(
            r#"{"Enable":false,"Target":[
                {"Alias":"web","Type":"HTTP","URL":"https://www.isp.example/x","LossThreshold":5,"AutoPathTrace":true},
                {"Alias":"bng","Type":"ICMP","Host":"192.0.2.1","LossThreshold":5}]}"#,
        );
        let bad = (State::default(), summary(10, 2, 1000));
        let n = a.events(600, &[bad.clone(), bad]);
        assert_eq!(n.len(), 2);
        assert_eq!(
            n[0].trace_to,
            Some(("www.isp.example".to_string(), AddrFamily::Any))
        );
        assert_eq!(n[1].trace_to, None, "AutoPathTrace off");
    }

    #[test]
    fn apply_saves_and_keeps_unchanged_probes() {
        let mut a = agent(
            r#"{"Enable":false,"Target":[{"Alias":"a","Type":"ICMP","Host":"192.0.2.1"},{"Alias":"b","Type":"ICMP","Host":"192.0.2.2"}]}"#,
        );
        let mut c = (*a.config).clone();
        c.target[1].host = "192.0.2.3".into();
        c.history_windows = 10;
        a.apply(c).unwrap();
        assert_eq!(a.running[1].target.host, "192.0.2.3");
        let saved = Config::load(&a.config_path).unwrap();
        assert_eq!(saved, *a.config);
        std::fs::remove_file(&a.config_path).unwrap();
    }
}
